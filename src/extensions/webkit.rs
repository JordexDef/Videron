//! One WebKit helper per permission grant. Rust owns both ends of a private
//! stdin/stdout channel. The helper does not initialize GPUI, profiles or sync.
use super::webkit_protocol::{self as wire, HOST, TO_APP, TO_VIEW};
use std::{
    ffi::{CStr, CString, c_char, c_int},
    io::{BufReader, Write},
    process::{Child, Command, Stdio},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

pub const ARG: &str = "--videron-extension-host";
const FAILED: &str = "extension unavailable";

pub struct Host {
    child: Child,
    replies: mpsc::SyncSender<String>,
    _temp: tempfile::TempDir,
}

impl Host {
    pub fn open(
        html: String,
        on_event: impl Fn(String) + Send + 'static,
    ) -> Result<Self, &'static str> {
        if html != HOST {
            return Err(FAILED);
        }
        let mut cmd = Command::new(std::env::current_exe().map_err(|_| FAILED)?);
        cmd.arg(ARG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Keep only OS integration hints required to reach the user's display.
        // Never forward project data, server secrets or renderer overrides.
        cmd.env_clear();
        for key in [
            "DISPLAY",
            "WAYLAND_DISPLAY",
            "XAUTHORITY",
            "XDG_RUNTIME_DIR",
            "XDG_CURRENT_DESKTOP",
            "DBUS_SESSION_BUS_ADDRESS",
            "LANG",
            "LC_ALL",
            "HOME",
            "TMPDIR",
            "PATH",
            "USER",
            "LOGNAME",
            "__CF_USER_TEXT_ENCODING",
        ] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        // The parent also owns cleanup when lock/revocation kills the child.
        let temp = tempfile::Builder::new()
            .prefix("videron-html-")
            .tempdir()
            .map_err(|_| FAILED)?;
        cmd.env("TMPDIR", temp.path());
        let (replies, rx) = mpsc::sync_channel::<String>(4);
        let child = cmd.spawn().map_err(|_| FAILED)?;
        let mut host = Self {
            child,
            replies,
            _temp: temp,
        };
        let mut input = host.child.stdin.take().ok_or(FAILED)?;
        let mut output = BufReader::new(host.child.stdout.take().ok_or(FAILED)?);
        thread::Builder::new()
            .name("extension-writer".into())
            .spawn(move || {
                for message in rx {
                    if input.write_all(message.as_bytes()).is_err()
                        || input.write_all(b"\n").is_err()
                    {
                        break;
                    }
                }
            })
            .map_err(|_| FAILED)?;
        thread::Builder::new()
            .name("extension-reader".into())
            .spawn(move || {
                while let Some(payload) = wire::read(&mut output, TO_APP) {
                    on_event(payload);
                }
                // Drop this sender so a terminated renderer cannot retain a grant.
            })
            .map_err(|_| FAILED)?;
        Ok(host)
    }
    pub fn send(&self, payload: &str) -> Result<(), &'static str> {
        self.send_owned(payload.to_owned())
    }
    pub fn send_owned(&self, payload: String) -> Result<(), &'static str> {
        if payload.len() > TO_VIEW || payload.contains(['\n', '\r', '\0']) {
            return Err(FAILED);
        }
        self.replies.try_send(payload).map_err(|_| FAILED)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // Revoke immediately even if an extension has blocked its own event loop.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

static READY: AtomicBool = AtomicBool::new(false);
static TOKEN: OnceLock<String> = OnceLock::new();
static INPUT: OnceLock<Mutex<mpsc::Receiver<CString>>> = OnceLock::new();

unsafe extern "C" {
    fn vd_ext_signal();
    fn vd_ext_run(
        html: *const c_char,
        rules: *const c_char,
        directory: *const c_char,
        next: extern "C" fn() -> *mut c_char,
        release: unsafe extern "C" fn(*mut c_char),
        event: unsafe extern "C" fn(*const c_char) -> c_int,
    ) -> c_int;
}

extern "C" fn next() -> *mut c_char {
    INPUT
        .get()
        .and_then(|queue| queue.lock().ok()?.try_recv().ok())
        .map_or(std::ptr::null_mut(), CString::into_raw)
}

// SAFETY: Native callers free only strings returned by next(), exactly once.
unsafe extern "C" fn release(value: *mut c_char) {
    if !value.is_null() {
        drop(unsafe { CString::from_raw(value) });
    }
}

// SAFETY: Each bridge supplies a NUL-terminated UTF-8 string for this call.
unsafe extern "C" fn event(raw: *const c_char) -> c_int {
    if raw.is_null() {
        return 0;
    }
    let Some(token) = TOKEN.get() else { return 0 };
    let Some(payload) = unsafe { CStr::from_ptr(raw) }
        .to_str()
        .ok()
        .and_then(|s| wire::event(s, token))
    else {
        return 0;
    };
    // The first valid event is sent only after the native queue exists.
    READY.store(true, Ordering::Release);
    let mut pipe = std::io::stdout().lock();
    i32::from(writeln!(pipe, "{payload}").is_ok() && pipe.flush().is_ok())
}

fn start() -> Option<c_int> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).ok()?;
    TOKEN
        .set(bytes.iter().map(|b| format!("{b:02x}")).collect())
        .ok()?;
    let html = CString::new(wire::document(TOKEN.get()?)).ok()?;
    let rules = CString::new(wire::RULES).ok()?;
    let temp = tempfile::Builder::new()
        .prefix("videron-html-")
        .tempdir()
        .ok()?;
    let path = CString::new(temp.path().as_os_str().as_encoded_bytes()).ok()?;
    let (tx, rx) = mpsc::sync_channel(4);
    INPUT.set(Mutex::new(rx)).ok()?;
    thread::Builder::new()
        .name("extension-receiver".into())
        .spawn(move || {
            let mut reader = std::io::stdin().lock();
            while let Some(payload) = wire::read(&mut reader, TO_VIEW) {
                let Ok(command) = CString::new(wire::script(&payload)) else {
                    break;
                };
                if !READY.load(Ordering::Acquire) || tx.try_send(command).is_err() {
                    break;
                }
                // SAFETY: schedule work on the already initialized platform loop.
                unsafe { vd_ext_signal() };
            }
            // If the app crashes, never leave a helper visible with an old snapshot.
            std::process::exit(1)
        })
        .ok()?;
    // SAFETY: All pointers stay valid until the platform event loop exits.
    Some(unsafe {
        vd_ext_run(
            html.as_ptr(),
            rules.as_ptr(),
            path.as_ptr(),
            next,
            release,
            event,
        )
    })
}

pub fn run_child() -> i32 {
    let result = start().unwrap_or(1);
    if result == 0 {
        let _ = writeln!(std::io::stdout(), "{}", r#"{"type":"videron:back"}"#);
    }
    result
}
