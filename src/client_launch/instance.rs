//! The named auto-reset event is both the single-instance claim and a
//! payload-free wake-up. A launch racing the first frame leaves it signalled.
use super::note_pipe;
use gpui::{AnyWindowHandle, AsyncApp, Window, WindowHandle};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sha2::{Digest, Sha256};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null,
    sync::Arc,
    thread::{self, JoinHandle},
};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, SetLastError, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
    UI::WindowsAndMessaging::{
        IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow,
    },
};

pub(crate) struct Instance {
    event: Arc<OwnedHandle>,
    requests: async_channel::Receiver<()>,
    worker: Option<JoinHandle<()>>,
    inbox: Option<note_pipe::Inbox>,
}

impl Instance {
    pub(crate) fn claim(note: Option<&str>) -> io::Result<Option<Self>> {
        // Local\ scopes the event to this Windows session. Match the root
        // used by Profile::local. Keep the existing AppData key for upgrades.
        use std::fmt::Write as _;
        let root = match videron_map::profile::Profile::portable_dir() {
            Ok(None) => {
                let base =
                    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default());
                base.canonicalize().unwrap_or(base)
            }
            Ok(Some(dir)) => {
                // The data directory might not exist at first launch.
                dir.parent().unwrap().canonicalize()?.join("Videron-Data")
            }
            // Still open a window to report an inaccessible portable profile.
            Err(_) => std::env::current_exe()?,
        };
        let key = root.to_string_lossy().replace('/', "\\").to_lowercase();
        let id = Sha256::digest(key.trim_end_matches('\\').as_bytes());
        let mut name = String::from(r"Local\Videron-Rust-");
        for byte in id {
            write!(&mut name, "{byte:02x}").unwrap();
        }
        Self::acquire(&name, note)
    }

    fn acquire(name: &str, note: Option<&str>) -> io::Result<Option<Self>> {
        let pipe = note_pipe::name(name);
        let name: Vec<_> = name.encode_utf16().chain([0]).collect();
        // SAFETY: name is NUL-terminated. No inheritable handles or pointers
        // are shared with other processes. Read the status before doing any IO.
        let (raw, status) = unsafe {
            SetLastError(0);
            let handle = CreateEventW(null(), 0, 0, name.as_ptr());
            (handle, GetLastError())
        };
        if raw.is_null() {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        // SAFETY: CreateEventW returned a fresh, owned handle in either case.
        let event = Arc::new(unsafe { OwnedHandle::from_raw_handle(raw) });
        if status == ERROR_ALREADY_EXISTS {
            if let (Some(name), Some(id)) = (&pipe, note) {
                note_pipe::send(name, id);
            }
            if unsafe { SetEvent(event.as_raw_handle()) } == 0 {
                return Err(io::Error::last_os_error());
            }
            return Ok(None);
        }
        let (tx, requests) = async_channel::bounded(1);
        let wait = event.clone();
        let worker = thread::Builder::new()
            .name("window-activation".into())
            .spawn(move || {
                // One sleeping wait, no idle polling. The owner wakes us on drop.
                while unsafe { WaitForSingleObject(wait.as_raw_handle(), INFINITE) }
                    == WAIT_OBJECT_0
                {
                    if tx.is_closed() {
                        break;
                    }
                    let _ = tx.try_send(());
                }
            })?;
        Ok(Some(Self {
            inbox: pipe.as_deref().and_then(note_pipe::Inbox::bind),
            event,
            requests,
            worker: Some(worker),
        }))
    }

    pub(crate) async fn listen(mut self, main: WindowHandle<crate::MapView>, cx: &mut AsyncApp) {
        while self.requests.recv().await.is_ok() {
            if let Some(id) = self.inbox.as_mut().and_then(note_pipe::Inbox::receive) {
                let _ = main.update(cx, |v, w, cx| v.open_note_uri(&id, w, cx));
            }
            let ready = cx.update(|cx| {
                // A revision window may outlive the main one.
                let primary = AnyWindowHandle::from(main);
                let target = cx
                    .windows()
                    .into_iter()
                    .filter(|window| window.downcast::<crate::MapView>().is_some())
                    .max_by_key(|window| *window == primary);
                let window = target?;
                let hwnd = window.update(cx, |_, w, cx| prepare(w, cx)).ok()??;
                Some((window, hwnd))
            });
            let Some((window, hwnd)) = ready else {
                continue;
            };
            // SAFETY: GPUI has released the window borrow. No await or other
            // thread intervenes. Win32 can now deliver activation callbacks.
            let focused = unsafe {
                bring_forward(
                    IsIconic(hwnd) != 0,
                    |command| {
                        ShowWindow(hwnd, command);
                    },
                    || SetForegroundWindow(hwnd) != 0,
                )
            };
            if !focused {
                let _ = window.update(cx, |_, w, _| w.request_attention());
            }
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.requests.close();
        // SAFETY: the owner and worker both keep the event alive until join.
        unsafe {
            SetEvent(self.event.as_raw_handle());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

// Never reset an already visible maximized window to its normal bounds.
// Windows may refuse foreground focus. Respect that instead of sending keys.
fn bring_forward(
    minimized: bool,
    show: impl FnOnce(i32),
    foreground: impl FnOnce() -> bool,
) -> bool {
    if minimized {
        show(SW_RESTORE);
    }
    foreground()
}

fn prepare(w: &mut Window, cx: &mut gpui::App) -> Option<HWND> {
    let handle = HasWindowHandle::window_handle(w).ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    let hwnd = handle.hwnd.get() as HWND;
    // SAFETY: this is the current GPUI window on its owning thread. Startup
    // owns the initial reveal, including error and password screens.
    if unsafe { IsWindowVisible(hwnd) } == 0 {
        return None;
    }
    // Rendering rechecks the idle deadline and draws a blank or shielded
    // frame during a lock. A wake is never input, login or a change of file.
    w.draw(cx).clear(cx);
    Some(hwnd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn restore_only_minimized_windows_before_requesting_focus() {
        let restored = std::cell::Cell::new(false);
        assert!(bring_forward(
            true,
            |command| {
                assert_eq!(command, SW_RESTORE);
                restored.set(true);
            },
            || restored.get()
        ));
        assert!(!bring_forward(
            false,
            |_| panic!("changed window bounds"),
            || false
        ));
    }

    #[test]
    fn second_process_only_signals_then_exit_releases_the_claim() {
        const CHILD: &str = "VD_TEST_ACTIVATION_PARENT";
        let parent = std::env::var(CHILD)
            .ok()
            .and_then(|id| id.parse::<u32>().ok());
        let name = format!(
            r"Local\Videron-Test-Activation-{}",
            parent.unwrap_or_else(std::process::id)
        );
        let instance = Instance::acquire(&name, parent.map(|_| "test-42")).unwrap();
        if parent.is_some() {
            assert!(instance.is_none());
            return;
        }
        let mut owner = instance.unwrap();
        // Launch only the test binary in an isolated namespace. This never
        // starts an application, opens a profile or activates a desktop HWND.
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "client_launch::instance::tests::second_process_only_signals_then_exit_releases_the_claim"])
            .env(CHILD, std::process::id().to_string())
            .status().unwrap();
        assert!(status.success());
        for attempt in 0..2 {
            if attempt != 0 {
                assert!(Instance::acquire(&name, None).unwrap().is_none());
            }
            let deadline = Instant::now() + Duration::from_secs(3);
            while owner.requests.try_recv().is_err() {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(
                owner.inbox.as_mut().unwrap().receive().as_deref(),
                (attempt == 0).then_some("test-42")
            );
        }
        drop(owner);
        assert!(Instance::acquire(&name, None).unwrap().is_some());
    }
}
