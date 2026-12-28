//! Signed applications only. The C adapter targets the local login keychain.
//! Serialize the legacy Security.framework interaction flag across operations.
use super::*;
use std::sync::Mutex;

static KEYCHAIN: Mutex<()> = Mutex::new(());
const SUCCESS: i32 = 0;
const AUTH_FAILED: i32 = -25293;
const ITEM_NOT_FOUND: i32 = -25300;

unsafe extern "C" {
    fn videron_saved_keychain_store(id: *const u8, id_len: u32, bytes: *const u8, len: u32) -> i32;
    fn videron_saved_keychain_load(
        id: *const u8,
        id_len: u32,
        bytes: *mut u8,
        capacity: u32,
        written: *mut u32,
    ) -> i32;
    fn videron_saved_keychain_delete(id: *const u8, id_len: u32) -> i32;
}

pub(super) fn put(id: &str, bytes: &[u8]) -> Result<()> {
    let _guard = KEYCHAIN.lock().map_err(|_| UNAVAILABLE)?;
    // SAFETY: id and bytes are bounded, length-delimited, and borrowed only for this call.
    let status = unsafe {
        videron_saved_keychain_store(
            id.as_ptr(),
            id.len() as u32,
            bytes.as_ptr(),
            bytes.len() as u32,
        )
    };
    if status != SUCCESS {
        return Err(UNAVAILABLE);
    }
    // Keychain can accept a write without granting this build read access.
    // Check the stored packet before publishing the local consent marker.
    if !matches!(load(id), Ok(Some(saved)) if saved.as_slice() == bytes) {
        // SAFETY: same bounded identifier and lock as the write above.
        unsafe { videron_saved_keychain_delete(id.as_ptr(), id.len() as u32) };
        return Err(UNAVAILABLE);
    }
    Ok(())
}
pub(super) fn get(id: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
    let _guard = KEYCHAIN.lock().map_err(|_| UNAVAILABLE)?;
    load(id)
}
fn load(id: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
    let mut buffer = Zeroizing::new(vec![0; MAX_BYTES]);
    let mut len = 0_u32;
    // SAFETY: load checks the returned length against the capacity before copying.
    let status = unsafe {
        videron_saved_keychain_load(
            id.as_ptr(),
            id.len() as u32,
            buffer.as_mut_ptr(),
            MAX_BYTES as u32,
            &mut len,
        )
    };
    match status {
        SUCCESS if (1..=MAX_BYTES).contains(&(len as usize)) => {
            buffer.truncate(len as usize);
            Ok(Some(buffer))
        }
        ITEM_NOT_FOUND => Ok(None),
        AUTH_FAILED => Err("Mac не разрешил доступ к ключу. Настройте вход заново с паролем."),
        _ => Err(UNAVAILABLE),
    }
}
pub(super) fn delete(id: &str) -> Result<()> {
    let _guard = KEYCHAIN.lock().map_err(|_| UNAVAILABLE)?;
    // SAFETY: id remains valid for the duration of this synchronous call.
    let status = unsafe { videron_saved_keychain_delete(id.as_ptr(), id.len() as u32) };
    match status {
        SUCCESS | ITEM_NOT_FOUND => Ok(()),
        _ => Err(UNAVAILABLE),
    }
}
