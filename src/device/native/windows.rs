use super::*;
use std::ptr::{NonNull, null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_NOT_FOUND, GetLastError},
    Security::Credentials::{
        CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
        CredDeleteW, CredFree, CredReadW, CredWriteW,
    },
};
use zeroize::Zeroize;

fn target(id: &str) -> Vec<u16> {
    format!("Videron-Rust/SavedUnlock/v1/{id}\0")
        .encode_utf16()
        .collect()
}

pub(super) fn put(id: &str, bytes: &[u8]) -> Result<()> {
    let mut name = target(id);
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        CredentialBlob: bytes.as_ptr().cast_mut(),
        CredentialBlobSize: bytes.len() as u32,
        ..Default::default()
    };
    // SAFETY: CredWriteW reads the input only during this call. The name
    // is NUL terminated and the size is the number of binary bytes.
    if unsafe { CredWriteW(&credential, 0) } == 0 {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

struct Credential(NonNull<CREDENTIALW>);

impl Drop for Credential {
    fn drop(&mut self) {
        // SAFETY: CredReadW gives us a single writable block. The blob is
        // inside that allocation and this guard is its only owner.
        unsafe {
            let c = self.0.as_ref();
            if !c.CredentialBlob.is_null() && c.CredentialBlobSize <= CRED_MAX_CREDENTIAL_BLOB_SIZE
            {
                std::slice::from_raw_parts_mut(c.CredentialBlob, c.CredentialBlobSize as usize)
                    .zeroize();
            }
            CredFree(self.0.as_ptr().cast());
        }
    }
}

pub(super) fn get(id: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
    let name = target(id);
    let mut raw = null_mut();
    // SAFETY: output pointer lives through the call and is owned on success.
    if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) } == 0 {
        return if unsafe { GetLastError() } == ERROR_NOT_FOUND {
            Ok(None)
        } else {
            Err(UNAVAILABLE)
        };
    }
    let guard = Credential(NonNull::new(raw).ok_or(INVALID)?);
    let c = unsafe { guard.0.as_ref() };
    let len = c.CredentialBlobSize as usize;
    if c.Type != CRED_TYPE_GENERIC
        || c.Persist != CRED_PERSIST_LOCAL_MACHINE
        || c.CredentialBlob.is_null()
        || !(1..=MAX_BYTES).contains(&len)
    {
        return Err(INVALID);
    }
    // SAFETY: the OS returned this blob and its byte length in the guarded block.
    let bytes = unsafe { std::slice::from_raw_parts(c.CredentialBlob, len) };
    Ok(Some(Zeroizing::new(bytes.to_vec())))
}

pub(super) fn delete(id: &str) -> Result<()> {
    let name = target(id);
    // SAFETY: name is a NUL-terminated UTF-16 string alive for this call.
    if unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0
        && unsafe { GetLastError() } != ERROR_NOT_FOUND
    {
        return Err(UNAVAILABLE);
    }
    Ok(())
}
