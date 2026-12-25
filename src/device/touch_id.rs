//! Optional protection for a saved credential, independent of OS-level
//! credential access control. Unwrapping errors never allow a plaintext retry.
use super::{LOCKED, Result, Zeroizing};
const MAGIC: &[u8] = b"VDR-BIO\x01";
const MAX: usize = 16 * 1024;
type Bytes = Zeroizing<Vec<u8>>;

#[cfg(videron_touch_id)]
unsafe extern "C" {
    fn videron_touch_id_available() -> i32;
    fn videron_touch_id_transform(
        enroll: i32,
        account: *const u8,
        input: *const u8,
        input_len: i32,
        output: *mut u8,
        capacity: i32,
    ) -> i32;
}

pub(super) fn available() -> bool {
    #[cfg(videron_touch_id)]
    // SAFETY: this capability probe takes no pointers and never prompts.
    unsafe {
        videron_touch_id_available() == 1
    }
    #[cfg(not(videron_touch_id))]
    false
}

fn native(enroll: bool, account: &str, input: &[u8]) -> Result<Bytes> {
    #[cfg(videron_touch_id)]
    {
        if account.len() != 64 || input.is_empty() || input.len() > MAX {
            return Err(LOCKED);
        }
        let mut output = Zeroizing::new(vec![0u8; MAX - MAGIC.len()]);
        // SAFETY: the C ABI borrows the 64 account bytes, input and bounded
        // destination synchronously. Swift checks capacity before writing.
        let written = unsafe {
            videron_touch_id_transform(
                i32::from(enroll),
                account.as_ptr(),
                input.as_ptr(),
                input.len() as i32,
                output.as_mut_ptr(),
                output.len() as i32,
            )
        };
        if written < 1 || written as usize > output.len() {
            return Err(LOCKED);
        }
        output.truncate(written as usize);
        Ok(output)
    }
    #[cfg(not(videron_touch_id))]
    {
        let _ = (enroll, account, input);
        Err(LOCKED)
    }
}

fn encode(
    account: &str,
    bytes: &[u8],
    transform: impl FnOnce(bool, &str, &[u8]) -> Result<Bytes>,
) -> Result<Bytes> {
    let sealed = transform(true, account, bytes)?;
    if sealed.is_empty() || sealed.len() > MAX - MAGIC.len() {
        return Err(LOCKED);
    }
    let mut packet = Zeroizing::new(Vec::with_capacity(MAGIC.len() + sealed.len()));
    packet.extend_from_slice(MAGIC);
    packet.extend_from_slice(&sealed);
    Ok(packet)
}

fn decode(
    account: &str,
    packet: Bytes,
    transform: impl FnOnce(bool, &str, &[u8]) -> Result<Bytes>,
) -> Result<Bytes> {
    let Some(body) = packet.strip_prefix(MAGIC) else {
        return Ok(packet); // Existing, explicitly non-biometric consent.
    };
    if body.is_empty() || packet.len() > MAX {
        return Err(LOCKED);
    }
    transform(false, account, body)
}

pub(super) fn enroll(account: &str, bytes: &[u8]) -> Result<Bytes> {
    encode(account, bytes, native)
}
pub(super) fn open(account: &str, bytes: Bytes) -> Result<Bytes> {
    decode(account, bytes, native)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bytes(data: &[u8]) -> Bytes {
        Zeroizing::new(data.to_vec())
    }
    #[test]
    fn touch_id_cancel_and_unavailable_never_fall_back_to_saved_plaintext() {
        let id = "c".repeat(64);
        let packet = encode(&id, b"synthetic", |enroll, account, input| {
            assert!(enroll);
            assert_eq!(account, id);
            assert_eq!(input, b"synthetic");
            Ok(bytes(b"wrapped"))
        })
        .unwrap();
        assert_eq!(
            decode(&id, packet.clone(), |_, _, _| Err(LOCKED)),
            Err(LOCKED)
        );
        assert_eq!(decode(&id, bytes(MAGIC), |_, _, _| panic!()), Err(LOCKED));
        assert_eq!(
            encode(&id, b"synthetic", |_, _, _| Err(LOCKED)),
            Err(LOCKED)
        );
        assert_eq!(
            decode(&id, packet, |enroll, account, input| {
                assert!(!enroll);
                assert_eq!(account, id);
                assert_eq!(input, b"wrapped");
                Ok(bytes(b"synthetic"))
            })
            .unwrap()
            .as_slice(),
            b"synthetic"
        );
        assert_eq!(
            decode(&id, bytes(b"previous"), |_, _, _| panic!())
                .unwrap()
                .as_slice(),
            b"previous"
        );
    }
    #[cfg(not(videron_touch_id))]
    #[test]
    fn touch_id_unavailable_keeps_manual_access_and_rejects_biometric_records() {
        let id = "a".repeat(64);
        assert!(!available());
        assert_eq!(enroll(&id, b"synthetic"), Err(LOCKED));
        let packet = encode(&id, b"synthetic", |_, _, _| Ok(bytes(b"wrapped"))).unwrap();
        assert_eq!(open(&id, packet), Err(LOCKED));
    }
}
