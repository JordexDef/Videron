//! Optional libsecret backend. Resolve GLib dynamically in the C bridge.
//! A local D-Bus and an unlocked default collection are required.
use super::*;
use std::{
    env,
    ffi::{CString, c_char, c_int, c_void},
    ptr::NonNull,
    sync::{OnceLock, mpsc},
    thread,
    time::Duration,
};

unsafe extern "C" {
    fn vd_secret_init() -> c_int;
    fn vd_secret_cancellable() -> *mut c_void;
    fn vd_secret_cancel(cancel: *mut c_void);
    fn vd_secret_release(cancel: *mut c_void);
    fn vd_secret_run(
        op: c_int,
        cancel: *mut c_void,
        id: *const c_char,
        buffer: *mut c_void,
        size: usize,
        written: *mut usize,
    ) -> c_int;
}

struct Cancellation(NonNull<c_void>);
// SAFETY: GLib allows GCancellable cancellation from a different thread.
// The scoped worker always finishes before the owner can release its handle.
unsafe impl Sync for Cancellation {}
impl Cancellation {
    fn cancel(&self) {
        unsafe { vd_secret_cancel(self.0.as_ptr()) }
    }
}
impl Drop for Cancellation {
    fn drop(&mut self) {
        unsafe { vd_secret_release(self.0.as_ptr()) }
    }
}

enum Operation<'a> {
    Put(&'a [u8]),
    Get(&'a mut [u8]),
    Delete,
}

fn local_bus(address: &str, service: &str) -> bool {
    (service.is_empty() || service == "org.freedesktop.secrets")
        && address.starts_with("unix:")
        && !address.contains(';')
}

fn run(id: &str, op: Operation<'_>) -> Result<Option<usize>> {
    static LOADED: OnceLock<bool> = OnceLock::new();
    let address = env::var("DBUS_SESSION_BUS_ADDRESS").map_err(|_| UNAVAILABLE)?;
    let service = env::var_os("SECRET_SERVICE_BUS_NAME").unwrap_or_default();
    if !local_bus(&address, service.to_str().ok_or(UNAVAILABLE)?)
        || !LOADED.get_or_init(|| unsafe { vd_secret_init() != 0 })
    {
        return Err(UNAVAILABLE);
    }
    let id = CString::new(id).map_err(|_| INVALID)?;
    let cancel = Cancellation(NonNull::new(unsafe { vd_secret_cancellable() }).ok_or(UNAVAILABLE)?);
    let (op, ptr, len) = match op {
        Operation::Put(bytes) => (1, bytes.as_ptr().cast_mut().cast(), bytes.len()),
        Operation::Get(bytes) => (2, bytes.as_mut_ptr().cast(), bytes.len()),
        Operation::Delete => (3, std::ptr::null_mut(), 0),
    };
    thread::scope(|scope| {
        let (stop, waiting) = mpsc::channel::<()>();
        let token = &cancel;
        thread::Builder::new()
            .spawn_scoped(scope, move || {
                if waiting.recv_timeout(Duration::from_secs(3))
                    == Err(mpsc::RecvTimeoutError::Timeout)
                {
                    token.cancel();
                }
            })
            .map_err(|_| UNAVAILABLE)?;
        let mut written = 0;
        // SAFETY: put only reads the slice, get checks capacity before writing,
        // delete ignores the pointer. Buffers live through this synchronous call.
        let status =
            unsafe { vd_secret_run(op, cancel.0.as_ptr(), id.as_ptr(), ptr, len, &mut written) };
        drop(stop);
        match status {
            0 => Ok(Some(written)),
            2 => Ok(None),
            _ => Err(UNAVAILABLE),
        }
    })
}

pub(super) fn put(id: &str, bytes: &[u8]) -> Result<()> {
    run(id, Operation::Put(bytes))?.ok_or(UNAVAILABLE)?;
    Ok(())
}
pub(super) fn get(id: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
    let mut buffer = Zeroizing::new(vec![0; MAX_BYTES]);
    let Some(written) = run(id, Operation::Get(&mut buffer))? else {
        return Ok(None);
    };
    if !(1..=MAX_BYTES).contains(&written) {
        return Err(INVALID);
    }
    buffer.truncate(written);
    Ok(Some(buffer))
}
pub(super) fn delete(id: &str) -> Result<()> {
    run(id, Operation::Delete)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_single_local_session_bus() {
        let local = "unix:path=/run/user/1000/bus";
        assert!(local_bus(local, ""));
        assert!(!local_bus(local, "test.secrets"));
        assert!(!local_bus("unix:path=/tmp/test;tcp:host=localhost", ""));
        assert!(!local_bus("autolaunch:", ""));
    }
}
