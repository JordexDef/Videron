//! Videron Sync v1's OPAQUE profile uses a 32-byte KSF output with SHA-512.
//! The compatibility archive in tools/opaque retains the original bytemare
//! implementation. TLS, certificate binding and HTTP stay in the Rust client.

use std::ffi::c_int;
use std::num::NonZeroUsize;

unsafe extern "C" {
    fn VideronOpaqueBegin(pw: *const u8, len: usize, out: *mut u8, capacity: usize) -> usize;
    fn VideronOpaqueFinish(
        handle: usize,
        reply: *const u8,
        len: usize,
        pin: *const u8,
        out: *mut u8,
        capacity: usize,
    ) -> c_int;
    fn VideronOpaqueClose(handle: usize);
}

/// A single attempt. The handle is owned, never copied, and never serialized.
pub(super) struct Client(NonZeroUsize);

pub(super) fn begin(password: &str) -> Result<(Client, Vec<u8>), ()> {
    if password.len() > 1024 || password.trim().is_empty() || password.contains(['\r', '\n', '\0'])
    {
        return Err(());
    }
    let mut first = vec![0; 96];
    // SAFETY: both slices live through the call. The archive checks capacity,
    // borrows the password read-only and keeps no Rust pointers.
    let id = unsafe {
        VideronOpaqueBegin(
            password.as_ptr(),
            password.len(),
            first.as_mut_ptr(),
            first.len(),
        )
    };
    Ok((Client(NonZeroUsize::new(id).ok_or(())?), first))
}

impl Client {
    pub(super) fn finish(self, response: &[u8], pin: &str) -> Result<Vec<u8>, ()> {
        if response.len() != 320 || pin.len() != 64 || !pin.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(());
        }
        let mut last = vec![0; 64];
        // SAFETY: self owns a live handle. The archive copies the response and
        // exactly 64 bytes of the validated pin. The output has its own buffer.
        let ok = unsafe {
            VideronOpaqueFinish(
                self.0.get(),
                response.as_ptr(),
                response.len(),
                pin.as_ptr(),
                last.as_mut_ptr(),
                last.len(),
            )
        };
        (ok == 1).then_some(last).ok_or(())
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: Drop runs exactly once, including after a cancelled attempt.
        // The archive clears the client state before releasing the handle.
        unsafe { VideronOpaqueClose(self.0.get()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_passwords_before_enrollment() {
        for password in ["", "  ", "a\nb", "a\rb", "a\0b", &"ю".repeat(513)] {
            assert!(begin(password).is_err());
        }
    }

    #[test]
    fn cancelled_and_invalid_attempts_release_the_client() {
        let (cancelled, first) = begin("fixture").unwrap();
        assert_eq!(first.len(), 96);
        drop(cancelled);
        let (next, second) = begin("fixture").unwrap();
        assert_ne!(first, second);
        assert!(next.finish(&[0; 320], &"a".repeat(64)).is_err());
        let (bad_pin, _) = begin("fixture").unwrap();
        assert!(bad_pin.finish(&[0; 320], "short").is_err());
    }
}
