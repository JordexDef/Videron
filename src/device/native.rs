//! Opaque binary records in this OS account's local credential store.
//! The Rust port never reads entries owned by the Go app.
use zeroize::Zeroizing;

// Only macOS may also carry a Secure Enclave-wrapped credential.
const MAX_BYTES: usize = if cfg!(target_os = "macos") {
    16 * 1024
} else {
    512
};
const INVALID: &str = "Некорректная запись сохранённого доступа";
const UNAVAILABLE: &str =
    "Системное хранилище недоступно. Разблокируйте его или введите пароль вручную.";
type Result<T> = std::result::Result<T, &'static str>;

#[cfg(windows)]
#[path = "native/windows.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "native/linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "native/macos.rs"]
mod platform;

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
mod platform {
    use super::*;
    pub(super) fn put(_: &str, _: &[u8]) -> Result<()> {
        Err(UNAVAILABLE)
    }
    pub(super) fn get(_: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        Err(UNAVAILABLE)
    }
    pub(super) fn delete(_: &str) -> Result<()> {
        Err(UNAVAILABLE)
    }
}

fn validate(id: &str) -> Result<()> {
    if id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        Ok(())
    } else {
        Err(INVALID)
    }
}

pub(super) fn put(id: &str, bytes: &[u8]) -> Result<()> {
    validate(id)?;
    if !(1..=MAX_BYTES).contains(&bytes.len()) {
        return Err(INVALID);
    }
    platform::put(id, bytes)
}

pub(super) fn get(id: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
    validate(id)?;
    platform::get(id)
}

pub(super) fn delete(id: &str) -> Result<()> {
    validate(id)?;
    platform::delete(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_ids_and_lengths_before_calling_os() {
        for id in [
            "a".repeat(63),
            "b".repeat(65),
            "A".repeat(64),
            "/".repeat(64),
            "\0".repeat(64),
        ] {
            assert_eq!(put(&id, &[12]), Err(INVALID));
            assert!(matches!(get(&id), Err(INVALID)));
            assert_eq!(delete(&id), Err(INVALID));
        }
        let id = "b".repeat(64);
        assert_eq!(put(&id, &[]), Err(INVALID));
        assert_eq!(put(&id, &[0; MAX_BYTES + 1]), Err(INVALID));
    }

    /// Explicit opt-in only. This touches a new random test record, never
    /// enumerates any credentials and deletes its item even on assertion failure.
    #[test]
    #[ignore = "requires an unlocked OS credential store"]
    fn native_credential_round_trip() {
        struct Cleanup(String);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = delete(&self.0);
            }
        }
        let mut random = [0_u8; 32];
        getrandom::fill(&mut random).unwrap();
        let id: String = random.iter().map(|b| format!("{b:02x}")).collect();
        assert!(get(&id).unwrap().is_none());
        let _cleanup = Cleanup(id.clone());
        for len in [MAX_BYTES, 87] {
            let mut secret = Zeroizing::new(vec![0; len]);
            getrandom::fill(&mut secret).unwrap();
            secret[1] = 0;
            secret[5] = 0xff;
            put(&id, &secret).unwrap();
            assert!(get(&id).unwrap().unwrap().as_slice() == secret.as_slice());
        }
        delete(&id).unwrap();
        assert!(get(&id).unwrap().is_none());
        delete(&id).unwrap();
    }
}
