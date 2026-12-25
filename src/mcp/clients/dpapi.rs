//! Windows pairings are bound to the current user, as in the Go client.
use super::{LIMIT, Result, STORE};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zeroize::{Zeroize, Zeroizing};

fn convert(data: &[u8], protect: bool) -> Result<Zeroizing<Vec<u8>>> {
    if data.is_empty() || data.len() > LIMIT {
        return Err(STORE);
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: Both calls only read input during this call. No prompts, extra
    // entropy, description or machine-wide flag. DPAPI owns the output allocation.
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
    };
    if ok == 0 || out.pbData.is_null() {
        return Err(STORE);
    }
    // SAFETY: On success DPAPI returned cbData bytes. Copy just that range,
    // wipe the native buffer, and release it once with LocalFree.
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let result = if bytes.is_empty() || bytes.len() > LIMIT {
            Err(STORE)
        } else {
            Ok(Zeroizing::new(bytes.to_vec()))
        };
        bytes.zeroize();
        LocalFree(out.pbData.cast());
        result
    }
}

pub(super) fn protect(data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    convert(data, true)
}

pub(super) fn unprotect(data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    convert(data, false)
}
