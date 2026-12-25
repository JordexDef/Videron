//! Bind only the C functions provided by the verified Vosk runtime.
//! The library, acoustic model and recognizer share a single worker lifetime.
use super::{CANCELLED, DECODE, MODEL, RATE, Result, TEXT_LIMIT};
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr::NonNull;
use std::sync::{
    Mutex, MutexGuard, TryLockError,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

type Handle = *mut c_void;
type Free = unsafe extern "C" fn(Handle);
type NewModel = unsafe extern "C" fn(*const c_char) -> Handle;
type NewRecognizer = unsafe extern "C" fn(Handle, f32) -> Handle;
type Accept = unsafe extern "C" fn(Handle, *const c_char, c_int) -> c_int;
type Read = unsafe extern "C" fn(Handle) -> *const c_char;

pub(super) struct Stream {
    model: NonNull<c_void>,
    rec: NonNull<c_void>,
    free_model: Free,
    free_rec: Free,
    accept: Accept,
    partial: Read,
    result: Read,
    finish: Read,
    _lib: Library,
    _exclusive: MutexGuard<'static, ()>,
}

// Vosk mutates process-global Kaldi logging state when loading. A rapid
// close/reopen may start the next worker before the previous worker drops
// its native handles. Keep the lease through DLL unload, outside UI threads.
static NATIVE: Mutex<()> = Mutex::new(());

fn claim<'a>(slot: &'a Mutex<()>, cancel: &AtomicBool) -> Result<MutexGuard<'a, ()>> {
    let start = Instant::now();
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(CANCELLED);
        }
        match slot.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(TryLockError::Poisoned(_)) => return Err(MODEL),
            Err(TryLockError::WouldBlock) if start.elapsed() >= Duration::from_secs(15) => {
                return Err("Ещё завершается предыдущая диктовка. Попробуйте снова.");
            }
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

fn library(path: &Path) -> Result<Library> {
    if !path.is_absolute() {
        return Err(MODEL);
    }
    // SAFETY: Only a pre-verified absolute path under the managed runtime
    // directory reaches this private module. Do not search the current dir.
    #[cfg(windows)]
    {
        use libloading::os::windows::{
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, Library as WinLib,
        };
        let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32;
        unsafe { WinLib::load_with_flags(path, flags) }
            .map(Library::from)
            .map_err(|_| MODEL)
    }
    #[cfg(unix)]
    {
        use libloading::os::unix::{Library as UnixLib, RTLD_LOCAL, RTLD_NOW};
        unsafe { UnixLib::open(Some(path), RTLD_LOCAL | RTLD_NOW) }
            .map(Library::from)
            .map_err(|_| MODEL)
    }
}

#[cfg(unix)]
fn model_name(path: &Path) -> Result<CString> {
    use std::os::unix::ffi::OsStrExt;
    CString::new(path.as_os_str().as_bytes()).map_err(|_| MODEL)
}

// Vosk on Windows uses the narrow CRT API for model names. Never take
// a lossy best-fit mapping to another directory. Try the NTFS short name
// for a user name that can't be represented by the active code page.
#[cfg(windows)]
fn model_name(path: &Path) -> Result<CString> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetACP() -> u32;
        fn WideCharToMultiByte(
            cp: u32,
            flags: u32,
            src: *const u16,
            len: i32,
            dest: *mut u8,
            size: i32,
            default: *const u8,
            substitute: *mut i32,
        ) -> i32;
        fn GetShortPathNameW(path: *const u16, dest: *mut u16, size: u32) -> u32;
    }
    // SAFETY: All inputs and capacities are validated here; Win32 keeps
    // no references to these buffers once the call returns.
    fn ansi(wide: &[u16]) -> Option<CString> {
        let mut bytes = vec![0u8; wide.len() * 4];
        let mut substituted = 0;
        let n = unsafe {
            WideCharToMultiByte(
                0,
                0x400,
                wide.as_ptr(),
                wide.len().try_into().ok()?,
                bytes.as_mut_ptr(),
                bytes.len().try_into().ok()?,
                std::ptr::null(),
                &mut substituted,
            )
        };
        if n <= 0 || substituted != 0 {
            return None;
        }
        bytes.truncate(n as usize);
        CString::new(bytes).ok()
    }
    if unsafe { GetACP() } == 65001 {
        return CString::new(path.to_str().ok_or(MODEL)?).map_err(|_| MODEL);
    }
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.is_empty() || wide.len() >= 32768 || wide.contains(&0) {
        return Err(MODEL);
    }
    if let Some(name) = ansi(&wide) {
        return Ok(name);
    }
    wide.push(0);
    let mut short = vec![0u16; 32768];
    let n = unsafe { GetShortPathNameW(wide.as_ptr(), short.as_mut_ptr(), short.len() as u32) }
        as usize;
    if n == 0 || n >= short.len() {
        return Err(MODEL);
    }
    ansi(&short[..n]).ok_or(MODEL)
}

impl Stream {
    pub(super) fn open(lib_path: &Path, model_path: &Path, cancel: &AtomicBool) -> Result<Self> {
        if !model_path.is_absolute() || cfg!(target_endian = "big") {
            return Err(MODEL);
        }
        let path = model_name(model_path)?;
        let exclusive = claim(&NATIVE, cancel)?;
        let lib = library(lib_path)?;
        // SAFETY: These signatures are the Vosk C ABI. Resolve the whole
        // table before acquiring any handles and keep lib until Drop.
        unsafe {
            let set_log = *lib
                .get::<unsafe extern "C" fn(c_int)>(b"vosk_set_log_level\0")
                .map_err(|_| MODEL)?;
            let create_model = *lib
                .get::<NewModel>(b"vosk_model_new\0")
                .map_err(|_| MODEL)?;
            let free_model = *lib.get::<Free>(b"vosk_model_free\0").map_err(|_| MODEL)?;
            let create_rec = *lib
                .get::<NewRecognizer>(b"vosk_recognizer_new\0")
                .map_err(|_| MODEL)?;
            let free_rec = *lib
                .get::<Free>(b"vosk_recognizer_free\0")
                .map_err(|_| MODEL)?;
            let accept = *lib
                .get::<Accept>(b"vosk_recognizer_accept_waveform\0")
                .map_err(|_| MODEL)?;
            let partial = *lib
                .get::<Read>(b"vosk_recognizer_partial_result\0")
                .map_err(|_| MODEL)?;
            let result = *lib
                .get::<Read>(b"vosk_recognizer_result\0")
                .map_err(|_| MODEL)?;
            let finish = *lib
                .get::<Read>(b"vosk_recognizer_final_result\0")
                .map_err(|_| MODEL)?;
            set_log(-1);
            let model = NonNull::new(create_model(path.as_ptr())).ok_or(MODEL)?;
            if cancel.load(Ordering::Acquire) {
                free_model(model.as_ptr());
                return Err(CANCELLED);
            }
            let Some(rec) = NonNull::new(create_rec(model.as_ptr(), RATE as f32)) else {
                free_model(model.as_ptr());
                return Err(DECODE);
            };
            Ok(Self {
                model,
                rec,
                free_model,
                free_rec,
                accept,
                partial,
                result,
                finish,
                _lib: lib,
                _exclusive: exclusive,
            })
        }
    }

    pub(super) fn accept(&mut self, pcm: &[i16]) -> Result<(String, bool)> {
        let len = std::mem::size_of_val(pcm).try_into().map_err(|_| DECODE)?;
        // SAFETY: C borrows the aligned LE sample buffer synchronously and
        // expects a byte count. The recognizer is never shared across threads.
        match unsafe { (self.accept)(self.rec.as_ptr(), pcm.as_ptr().cast(), len) } {
            0 => Ok((self.read(self.partial, "partial")?, false)),
            1 => Ok((self.read(self.result, "text")?, true)),
            _ => Err(DECODE),
        }
    }

    pub(super) fn finish(&mut self) -> Result<String> {
        self.read(self.finish, "text")
    }

    fn read(&mut self, call: Read, field: &str) -> Result<String> {
        // SAFETY: The returned C string lives until the next call on this
        // recognizer. Copy only the text before that point.
        let ptr = unsafe { call(self.rec.as_ptr()) };
        if ptr.is_null() {
            return Err(DECODE);
        }
        let raw = unsafe { CStr::from_ptr(ptr) }.to_bytes();
        parse(raw, field)
    }
}

fn parse(raw: &[u8], field: &str) -> Result<String> {
    if raw.len() > TEXT_LIMIT {
        return Err(DECODE);
    }
    let json: serde_json::Value = serde_json::from_slice(raw).map_err(|_| DECODE)?;
    Ok(json[field].as_str().ok_or(DECODE)?.trim().to_owned())
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: A constructed Stream owns both handles. Free in reverse
        // order before Rust drops the library.
        unsafe {
            (self.free_rec)(self.rec.as_ptr());
            (self.free_model)(self.model.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_worker_waits_for_previous_unload_but_can_cancel() {
        let slot = Mutex::new(());
        let cancel = AtomicBool::new(false);
        let held = claim(&slot, &cancel).unwrap();
        std::thread::scope(|scope| {
            let pending = scope.spawn(|| claim(&slot, &cancel).map(drop));
            cancel.store(true, Ordering::Release);
            assert_eq!(pending.join().unwrap(), Err(CANCELLED));
        });
        drop(held);
        cancel.store(false, Ordering::Release);
        assert!(claim(&slot, &cancel).is_ok());
    }
    #[test]
    fn only_a_bounded_utf8_transcript_may_reach_the_editor() {
        assert_eq!(parse(br#"{"partial":" a  "}"#, "partial").unwrap(), "a");
        assert_eq!(parse(br#"{"text":""}"#, "text").unwrap(), "");
        assert!(parse(br#"{"text":123}"#, "text").is_err());
        assert!(parse(&[0xff], "text").is_err());
        assert!(parse(&vec![0; TEXT_LIMIT + 1], "text").is_err());
    }
}
