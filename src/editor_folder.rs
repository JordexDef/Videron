//! Imported runs are untrusted. Parsing a link (or picking a folder) never
//! probes the network. Only a click on the folder text or Enter with the
//! caret in the link can start the worker.
use super::{Context, Editor, Value};
use crate::session;
use std::{
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

type Outcome<T> = Result<T, &'static str>;
const INVALID: &str = "Некорректный путь к папке";
const MISSING: &str = "Папка не найдена";
const DENIED: &str = "Нет доступа к папке";
const FILE: &str = "Ссылка указывает на файл вместо папки";
const NETWORK: &str = "Сетевая папка недоступна";
const CHECK: &str = "Не удалось проверить папку";
const OPEN: &str = "Не удалось открыть папку в файловом менеджере";
const OPENING: &str = "Открываю папку…";

pub(super) fn target(run: &Value) -> Option<Outcome<PathBuf>> {
    // An invalid folder must not fall through to a second, unrelated href.
    run.get("folderPath").map(|value| path(value.as_str()))
}

pub(super) fn path(raw: Option<&str>) -> Outcome<PathBuf> {
    let raw = raw
        .filter(|s| !s.is_empty() && !s.contains(char::is_control))
        .ok_or(INVALID)?;
    #[cfg(windows)]
    {
        windows_path(raw)
    }
    #[cfg(not(windows))]
    {
        let path = PathBuf::from(raw);
        (path.is_absolute()
            && !path
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir)))
        .then_some(path)
        .ok_or(INVALID)
    }
}

#[cfg(any(windows, test))]
fn windows_path(raw: &str) -> Outcome<PathBuf> {
    fn component(name: &str) -> bool {
        if name.is_empty()
            || name.ends_with(['.', ' '])
            || name.contains(['<', '>', ':', '"', '|', '?', '*'])
            || name.contains(char::is_control)
        {
            return false;
        }
        let stem = name
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
        ) {
            return false;
        }
        !stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
    }

    let normalized = raw.replace('/', "\\");
    let bytes = normalized.as_bytes();
    if let Some(unc) = normalized.strip_prefix(r"\\") {
        let mut parts = unc.strip_suffix('\\').unwrap_or(unc).split('\\');
        let (Some(host), Some(share)) = (parts.next(), parts.next()) else {
            return Err(INVALID);
        };
        if !component(host)
            || host.contains(char::is_whitespace)
            || !component(share)
            || matches!(
                share.to_ascii_uppercase().as_str(),
                "PIPE" | "MAILSLOT" | "IPC$"
            )
            || !parts.all(component)
        {
            return Err(INVALID);
        }
    } else if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && &bytes[1..3] == b":\\" {
        let tail = &normalized[3..];
        if !tail.is_empty()
            && !tail
                .strip_suffix('\\')
                .unwrap_or(tail)
                .split('\\')
                .all(component)
        {
            return Err(INVALID);
        }
    } else {
        return Err(INVALID);
    }
    Ok(PathBuf::from(normalized))
}

fn explain(error: io::Error, fallback: &'static str) -> &'static str {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{
            ERROR_BAD_NET_NAME, ERROR_BAD_NETPATH, ERROR_LOGON_FAILURE,
            ERROR_NETWORK_ACCESS_DENIED, ERROR_NETWORK_UNREACHABLE,
        };
        match error.raw_os_error().map(|n| n as u32) {
            Some(ERROR_BAD_NETPATH | ERROR_BAD_NET_NAME | ERROR_NETWORK_UNREACHABLE) => {
                return NETWORK;
            }
            Some(ERROR_NETWORK_ACCESS_DENIED | ERROR_LOGON_FAILURE) => return DENIED,
            _ => {}
        }
    }
    match error.kind() {
        io::ErrorKind::NotFound => MISSING,
        io::ErrorKind::PermissionDenied => DENIED,
        io::ErrorKind::NotADirectory => FILE,
        io::ErrorKind::NetworkUnreachable | io::ErrorKind::HostUnreachable => NETWORK,
        _ => fallback,
    }
}

fn check(path: PathBuf) -> Outcome<PathBuf> {
    let metadata = std::fs::metadata(&path).map_err(|error| explain(error, CHECK))?;
    metadata.is_dir().then_some(path).ok_or(FILE)
}

fn launch_current(
    path: &Path,
    clock: &AtomicU64,
    ticket: u64,
    open: impl FnOnce(&Path) -> Outcome<()>,
) -> Outcome<()> {
    if clock.load(Ordering::SeqCst) != ticket {
        return Ok(());
    }
    open(path)
}

// A slow network share must not occupy a GPUI executor thread. Windows shell
// extensions also need their own COM apartment.
async fn worker<T: Send + 'static>(
    job: impl FnOnce() -> Outcome<T> + Send + 'static,
) -> Outcome<T> {
    let (send, receive) = async_channel::bounded(1);
    std::thread::Builder::new()
        .name("folder-link".into())
        .spawn(move || {
            let _ = send.try_send(job());
        })
        .map_err(|_| OPEN)?;
    receive.recv().await.map_err(|_| OPEN)?
}

impl Editor {
    #[cfg(feature = "screenshots")]
    pub(crate) fn check_folder_link(&self) -> (bool, Option<&'static str>) {
        (self.link_invalid, self.message)
    }

    pub(super) fn open_folder(&mut self, target: Outcome<PathBuf>, cx: &mut Context<Self>) {
        if session::pending(cx) || self.message == Some(OPENING) {
            return;
        }
        let path = match target {
            Ok(path) => path,
            Err(error) => {
                self.message = Some(error);
                cx.notify();
                return;
            }
        };
        self.message = Some(OPENING);
        cx.notify();
        let ticket = session::epoch(cx);
        let clock = session::clock(cx);
        let generation = self.widgets.generation;
        // Replacing the task cancels a previous lookup before it can launch.
        self.folder_task = Some(cx.spawn(async move |weak, cx| {
            let checked = worker(move || check(path)).await;
            // A network lookup can finish after the editor was closed,
            // detached or locked. Revalidate on the UI thread before launch.
            let Ok(Some(path)) = weak.update(cx, |v, cx| {
                if v.message != Some(OPENING) {
                    return None;
                }
                if !session::valid(ticket, cx) || generation != v.widgets.generation {
                    v.message = None;
                    cx.notify();
                    return None;
                }
                match checked {
                    Ok(path) => Some(path),
                    Err(error) => {
                        v.message = Some(error);
                        cx.notify();
                        None
                    }
                }
            }) else {
                return;
            };
            let result = worker(move || launch_current(&path, &clock, ticket, launch)).await;
            let _ = weak.update(cx, |v, cx| {
                if v.message == Some(OPENING) {
                    v.message = result.err().filter(|_| {
                        session::valid(ticket, cx) && generation == v.widgets.generation
                    });
                    cx.notify();
                }
            });
        }));
    }
}

#[cfg(windows)]
fn launch(path: &Path) -> Outcome<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows_sys::{
        Win32::UI::{
            Shell::{
                SEE_MASK_CLASSNAME, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_UNICODE,
                SHELLEXECUTEINFOW, ShellExecuteExW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
        w,
    };

    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // Force the Folder class even if a file replaces the checked directory.
    // No shell command line, parameters or environment expansion.
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_CLASSNAME | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC | SEE_MASK_UNICODE,
        lpClass: w!("Folder"),
        lpVerb: w!("open"),
        lpFile: wide.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: this is a fresh worker thread. Every string is NUL-terminated
    // and lives through the synchronous call. Capture errors before cleanup.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|_| OPEN)?;
        let result = if ShellExecuteExW(&mut info) == 0 {
            Err(explain(io::Error::last_os_error(), OPEN))
        } else {
            Ok(())
        };
        CoUninitialize();
        result
    }
}

#[cfg(not(windows))]
fn launch(path: &Path) -> Outcome<()> {
    use std::process::{Command, Stdio};
    let program = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };
    let status = Command::new(program)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| OPEN)?;
    status.success().then_some(()).ok_or(OPEN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn windows_drive_and_share_require_an_absolute_safe_folder_path() {
        for path in [
            r"C:\",
            r"D:\Проекты\Две папки\",
            r"\\server\share",
            r"\\сервер\общая папка\Отчёты",
            r"\\host\C$\A & B\COM10",
        ] {
            assert_eq!(windows_path(path).unwrap(), Path::new(path));
        }
        assert_eq!(
            windows_path("//host/share/sub").unwrap(),
            Path::new(r"\\host\share\sub")
        );
        for path in [
            "",
            "relative",
            r"C:relative",
            r"\root",
            r"\\host",
            r"\\host\",
            r"\\host\\sub",
            r"\\?\C:\work",
            r"\\?\UNC\host\share",
            r"\\.\C:\work",
            r"\??\C:\work",
            r"//./pipe/control",
            r"\\host\PIPE\control",
            r"\\host\mailslot\control",
            r"\\host\IPC$",
            r"C:\dir:name",
            r"\\host\share:stream",
            r"C:\folder\..\Windows",
            r"C:\folder\.",
            r"C:\space ",
            r"C:\aux.txt",
            r"C:\dir\Com1 .log",
            r"C:\lpt¹",
            r"\\host\share\nUL.txt",
            r"C:\CONOUT$",
            r"C:\a?b",
            r#"C:\a"b"#,
            r"C:\a|b",
            "C:\\a\0b",
            "https://example.test",
        ] {
            assert_eq!(windows_path(path), Err(INVALID), "{path:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a pre-existing, accessible loopback SMB share for the project drive"]
    fn loopback_unc_directory_is_verified_before_dispatch() {
        let local = std::env::current_dir().unwrap();
        let base = local.to_str().unwrap();
        assert!(base.as_bytes()[0].is_ascii_alphabetic() && base[1..].starts_with(":\\"));
        let test = tempfile::Builder::new()
            .prefix("Проверка ссылки ")
            .tempdir_in(&local)
            .unwrap();
        let suffix = test.path().to_str().unwrap();
        let unc = format!(r"\\localhost\{}${}", &base[..1], &suffix[2..]);
        let verified = check(path(Some(&unc)).unwrap()).unwrap();
        std::fs::write(test.path().join("example.md"), b"sample").unwrap();
        assert_eq!(check(verified.join("example.md")), Err(FILE));
        assert_eq!(
            std::fs::read(verified.join("example.md")).unwrap(),
            b"sample"
        );
        let mut invoked = false;
        launch_current(&verified, &AtomicU64::new(1), 1, |arg| {
            assert_eq!(arg, Path::new(&unc));
            invoked = true;
            Ok(())
        })
        .unwrap();
        assert!(invoked);
    }

    #[test]
    fn invalid_folder_does_not_activate_a_second_url() {
        let url = "https://example.test";
        assert!(target(&json!({"href":url})).is_none());
        for folder in [json!("relative"), json!(42), json!(""), json!("/a\0b")] {
            assert_eq!(
                target(&json!({"folderPath":folder,"href":url})),
                Some(Err(INVALID))
            );
        }
    }

    #[test]
    fn folder_probe_distinguishes_files_missing_access_and_launcher_failure() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("Имя с пробелами & $");
        assert_eq!(check(dir.clone()), Err(MISSING));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("note.txt");
        std::fs::write(&file, "").unwrap();
        assert_eq!(check(file), Err(FILE));
        assert_eq!(check(dir.clone()).unwrap(), dir);
        assert_eq!(
            explain(io::ErrorKind::PermissionDenied.into(), CHECK),
            DENIED
        );
        assert_eq!(
            explain(io::ErrorKind::HostUnreachable.into(), CHECK),
            NETWORK
        );
        assert_eq!(explain(io::ErrorKind::Other.into(), OPEN), OPEN);
    }

    #[test]
    fn late_network_answer_cannot_launch_after_a_lock() {
        let path = windows_path(r"\\server\share\A & B").unwrap();
        let clock = AtomicU64::new(1);
        let result = launch_current(&path, &clock, 1, |raw| {
            assert_eq!(raw, Path::new(r"\\server\share\A & B"));
            Err(OPEN)
        });
        assert_eq!(result, Err(OPEN));
        clock.store(2, Ordering::SeqCst);
        launch_current(&path, &clock, 1, |_| panic!("late launch")).unwrap();
    }
}
