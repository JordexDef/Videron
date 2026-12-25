//! Windows shell filters are unavailable via GPUI's PathPromptOptions.
//! Capture the initiating GPUI window synchronously, then keep every COM
//! interface on a dedicated STA. Only owned filesystem paths return to GPUI.
use super::{
    Answer, Context, MapView, Mode, OPEN_ERROR, PathBuf, SAVE_ERROR, Task, Window, with_extension,
};
use futures_channel::oneshot;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{ffi::OsString, os::windows::ffi::OsStringExt};
use windows::{
    Win32::{
        Foundation::{E_POINTER, ERROR_CANCELLED, HWND},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize,
            },
            Threading::GetCurrentThreadId,
        },
        UI::{
            Shell::{
                Common::COMDLG_FILTERSPEC, FOS_ALLOWMULTISELECT, FOS_DONTADDTORECENT,
                FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_NOTESTFILECREATE,
                FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FOS_STRICTFILETYPES, FileOpenDialog,
                FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, IShellItem,
                SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::{
                GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
            },
        },
    },
    core::{HRESULT, HSTRING, PWSTR, Result, w},
};

const DOCUMENTS: COMDLG_FILTERSPEC = COMDLG_FILTERSPEC {
    pszName: w!("Markdown / CSV / TSV / Excalidraw / ZIP"),
    pszSpec: w!("*.md;*.markdown;*.csv;*.tsv;*.excalidraw;*.zip"),
};
const ARCHIVE: COMDLG_FILTERSPEC = COMDLG_FILTERSPEC {
    pszName: w!("ZIP"),
    pszSpec: w!("*.zip"),
};

#[derive(Clone, Copy)]
struct Owner {
    raw: isize,
    thread: u32,
}

impl Owner {
    fn capture(w: &Window, cx: &Context<MapView>) -> Option<Self> {
        if crate::session::smoke(cx)
            || !w.is_window_active()
            || cx.active_window()?.window_id() != w.window_handle().window_id()
        {
            return None;
        }
        let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(w).ok()?.as_raw()
        else {
            return None;
        };
        let owner = Self {
            raw: handle.hwnd.get(),
            // SAFETY: this reads the ID of the calling GPUI thread.
            thread: unsafe { GetCurrentThreadId() },
        };
        owner.current()?;
        Some(owner)
    }

    fn current(self) -> Option<HWND> {
        let handle = HWND(self.raw as _);
        let mut process = 0;
        // SAFETY: window queries also accept stale handles. Do not substitute
        // a different foreground owner if focus changed while starting COM.
        unsafe {
            (self.raw != 0
                && GetForegroundWindow() == handle
                && GetWindowThreadProcessId(handle, Some(&mut process)) == self.thread
                && process == std::process::id()
                && IsWindowVisible(handle).as_bool()
                && !IsIconic(handle).as_bool())
            .then_some(handle)
        }
    }
}

fn in_sta<T>(action: impl FnOnce() -> Result<T>) -> Result<T> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: this guard is local to the initialized thread.
            unsafe { CoUninitialize() };
        }
    }
    // SAFETY: the dialog and all its interfaces are created, used and
    // dropped within action. Balance successful S_OK and S_FALSE alike.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let _apartment = Apartment;
    action()
}

fn prompt<T: Send + 'static>(
    w: &Window,
    cx: &mut Context<MapView>,
    error: &'static str,
    action: impl FnOnce(Owner) -> Result<Option<T>> + Send + 'static,
) -> Task<Answer<T>> {
    let Some(owner) = Owner::capture(w, cx) else {
        return Task::ready(Ok(None));
    };
    let (sender, receiver) = oneshot::channel();
    let worker = std::thread::Builder::new()
        .name("videron-file-picker".into())
        .spawn(move || {
            let result = in_sta(|| action(owner));
            let _ = sender.send(result.map_err(|_| error));
        });
    if worker.is_err() {
        return Task::ready(Err(error));
    }
    cx.spawn(async move |_, _| receiver.await.unwrap_or(Err(error)))
}

fn accepted(result: Result<()>) -> Result<bool> {
    match result {
        Ok(()) => Ok(true),
        Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => Ok(false),
        Err(e) => Err(e),
    }
}

fn show(dialog: &IFileDialog, owner: Owner) -> Result<bool> {
    let Some(window) = owner.current() else {
        return Ok(false);
    };
    // SAFETY: this is the initiating process, thread and foreground window.
    // Show handles its own modal loop on the STA, never on GPUI's thread.
    accepted(unsafe { dialog.Show(Some(window)) })
}

fn configure(dialog: &IFileDialog, filter: COMDLG_FILTERSPEC, title: &str) -> Result<()> {
    // SAFETY: static, NUL-terminated mask and label. SetTitle copies the string.
    unsafe {
        let flags = dialog.GetOptions()?
            | FOS_FORCEFILESYSTEM
            | FOS_PATHMUSTEXIST
            | FOS_NOCHANGEDIR
            | FOS_DONTADDTORECENT;
        dialog.SetOptions(flags)?;
        dialog.SetFileTypes(&[filter])?;
        dialog.SetFileTypeIndex(1)?;
        dialog.SetTitle(&HSTRING::from(title))
    }
}

fn open_dialog(mode: Mode, title: &str) -> Result<IFileOpenDialog> {
    // SAFETY: created and used exclusively in the worker's STA.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        configure(
            &dialog,
            if mode == Mode::Zip {
                ARCHIVE
            } else {
                DOCUMENTS
            },
            title,
        )?;
        let mut flags = dialog.GetOptions()? | FOS_FILEMUSTEXIST;
        if mode == Mode::Files {
            flags |= FOS_ALLOWMULTISELECT;
        }
        dialog.SetOptions(flags)?;
        Ok(dialog)
    }
}

fn save_dialog(name: &str, title: &str) -> Result<IFileSaveDialog> {
    // SAFETY: the sanitized default filename comes from Source::zip_name.
    // Export publishes a new file only. Never invite the user to approve an
    // overwrite that the export layer will deliberately refuse.
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        configure(&dialog, ARCHIVE, title)?;
        let flags = (dialog.GetOptions()? | FOS_STRICTFILETYPES | FOS_NOTESTFILECREATE)
            & !FOS_OVERWRITEPROMPT;
        dialog.SetOptions(flags)?;
        dialog.SetDefaultExtension(w!("zip"))?;
        dialog.SetFileName(&HSTRING::from(name))?;
        Ok(dialog)
    }
}

fn path(item: &IShellItem) -> Result<PathBuf> {
    struct Name(PWSTR);
    impl Drop for Name {
        fn drop(&mut self) {
            // SAFETY: IShellItem::GetDisplayName allocated this via COM.
            unsafe { CoTaskMemFree(Some(self.0.0.cast())) }
        }
    }
    // SAFETY: the string is NUL-terminated and remains owned until copied.
    unsafe {
        let name = Name(item.GetDisplayName(SIGDN_FILESYSPATH)?);
        if name.0.is_null() {
            return Err(E_POINTER.into());
        }
        Ok(PathBuf::from(OsString::from_wide(name.0.as_wide())))
    }
}

pub(super) fn open(
    mode: Mode,
    w: &Window,
    cx: &mut Context<MapView>,
) -> Task<Answer<Vec<PathBuf>>> {
    let title = crate::tr_owned(if mode == Mode::Zip {
        "ZIP-архив"
    } else {
        "Выбрать документы"
    });
    prompt(w, cx, OPEN_ERROR, move |owner| {
        let dialog = open_dialog(mode, &title)?;
        if !show(&dialog, owner)? {
            return Ok(None);
        }
        // SAFETY: GetResults is valid only after successful Show.
        unsafe {
            let items = dialog.GetResults()?;
            (0..items.GetCount()?)
                .map(|i| path(&items.GetItemAt(i)?))
                .collect::<Result<Vec<_>>>()
                .map(Some)
        }
    })
}

pub(super) fn save(name: String, w: &Window, cx: &mut Context<MapView>) -> Task<Answer<PathBuf>> {
    let title = crate::tr_owned("Сохранить ZIP-архив");
    prompt(w, cx, SAVE_ERROR, move |owner| {
        let dialog = save_dialog(&name, &title)?;
        if !show(&dialog, owner)? {
            return Ok(None);
        }
        // SAFETY: successful Show guarantees a single selection.
        let item = unsafe { dialog.GetResult()? };
        Ok(Some(with_extension(path(&item)?)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::E_FAIL;

    #[test]
    fn file_picker_requires_owner_and_distinguishes_cancel_from_error() {
        let missing = Owner { raw: 0, thread: 0 };
        assert!(missing.current().is_none());
        assert!(!accepted(Err(HRESULT::from_win32(ERROR_CANCELLED.0).into())).unwrap());
        assert_eq!(accepted(Err(E_FAIL.into())).unwrap_err().code(), E_FAIL);
        assert!(accepted(Ok(())).unwrap());
    }

    #[test]
    fn file_picker_configures_windows_filters_and_default_name_without_showing_ui() {
        // Only configure the shell objects on a dedicated STA. Do not call
        // Show, access a user's files, or drive a native modal loop in CI.
        std::thread::spawn(|| {
            in_sta(|| {
                // SAFETY: static NUL-terminated masks. All COM interfaces
                // remain on this thread until dropped before CoUninitialize.
                unsafe {
                    assert_eq!(
                        DOCUMENTS.pszSpec.to_string().unwrap(),
                        "*.md;*.markdown;*.csv;*.tsv;*.excalidraw;*.zip"
                    );
                    assert_eq!(ARCHIVE.pszSpec.to_string().unwrap(), "*.zip");
                    for mode in [Mode::Files, Mode::File, Mode::Zip] {
                        let dialog = open_dialog(mode, "Import")?;
                        let options = dialog.GetOptions()?;
                        assert_eq!(options.contains(FOS_ALLOWMULTISELECT), mode == Mode::Files);
                        assert!(options.contains(
                            FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT
                        ));
                        assert_eq!(dialog.GetFileTypeIndex()?, 1);
                    }
                    let dialog = save_dialog("Мой проект.zip", "Export")?;
                    let options = dialog.GetOptions()?;
                    assert!(options.contains(FOS_STRICTFILETYPES | FOS_NOTESTFILECREATE));
                    assert!(!options.contains(FOS_OVERWRITEPROMPT));
                    assert_eq!(dialog.GetFileTypeIndex()?, 1);
                    let name = dialog.GetFileName()?;
                    let text = name.to_string();
                    CoTaskMemFree(Some(name.0.cast()));
                    assert_eq!(text.unwrap(), "Мой проект.zip");
                }
                Ok(())
            })
        })
        .join()
        .unwrap()
        .unwrap();
    }
}
