//! Videron v1 records, shared with the Go client's internal/vault package.
//! Password derivation is deliberately expensive. Use a background worker,
//! then keep only the derived key for the unlocked session. Only the device
//! credential store may export it on an explicit remember request.
use aes_gcm::{AeadInPlace, AesGcm, KeyInit, Nonce, Tag, aead::consts::U12};
use argon2::{Algorithm, Argon2, Block, Params, Version};
use base64::prelude::*;
use hmac::{Hmac, KeyInit as _, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::{borrow::Cow, fmt};
use zeroize::Zeroizing;

pub const NOTE: &str = "videron.note";
pub const SPACE: &str = "videron.space";
pub const PROJECT: &str = "videron.project";
pub(crate) const RECOVERY: &str = "videron.rust.recovery";
pub(crate) const QUICK_DRAFT: &str = "videron.quick-draft";
pub(crate) const MAP_VIEW: &str = "videron.map-view";
pub(crate) const EDITOR_HISTORY: &str = "videron.editor-history";
pub const SYNC: &str = "videron.space.sync";
pub(crate) const CLEANUP: &str = "videron.space.protection.cleanup";
pub(crate) const RESTORE: &str = "videron.space.restore";

const MEMORY_KIB: u32 = 65_536;
const ITERATIONS: u32 = 3;
const LANES: u32 = 4;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const KDF: &str = "argon2id";
const CIPHER: &str = "aes-256-gcm";

pub type Error = &'static str;
pub const INVALID: Error = "Некорректный формат зашифрованной записи";
pub const UNSUPPORTED: Error = "Неподдерживаемая версия шифрования";
pub const PASSWORD: Error = "Неверный пароль или запись повреждена";
pub const WEAK: Error = "Используйте пароль из 8 или более символов";
const DERIVE: Error = "Не удалось подготовить ключ шифрования";
const SEAL: Error = "Не удалось зашифровать запись";
const RANDOM: Error = "Не удалось получить случайные данные системы";

type Cipher = AesGcm<aes::Aes256, U12>;

/// Keep the key at a stable address. Sharing a session should use Arc<Key>,
/// not an independent copy of the key material.
pub struct Key {
    salt: [u8; SALT_LEN],
    secret: Box<Zeroizing<[u8; 32]>>,
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Key").finish_non_exhaustive()
    }
}

pub struct Envelope {
    scope: &'static str,
    salt: [u8; SALT_LEN],
    data: Vec<u8>,
}

impl fmt::Debug for Envelope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Envelope").finish_non_exhaustive()
    }
}

// Decode directly from the original JSON. A map/Value intermediary would
// silently discard duplicate fields before the validator could reject them.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Wire<'a> {
    #[serde(borrow)]
    vault: Cow<'a, str>,
    version: u32,
    #[serde(borrow)]
    kdf: Cow<'a, str>,
    #[serde(rename = "memoryKiB")]
    memory: u32,
    iterations: u32,
    parallelism: u32,
    #[serde(borrow)]
    cipher: Cow<'a, str>,
    #[serde(borrow)]
    salt: Cow<'a, str>,
    #[serde(borrow)]
    data: Cow<'a, str>,
}

fn known_scope(scope: &str) -> Result<&'static str, Error> {
    [
        SPACE,
        PROJECT,
        NOTE,
        SYNC,
        CLEANUP,
        RESTORE,
        RECOVERY,
        EDITOR_HISTORY,
        MAP_VIEW,
        QUICK_DRAFT,
    ]
    .into_iter()
    .find(|&v| v == scope)
    .ok_or(INVALID)
}

fn associated_data(scope: &str, id: &str) -> Result<String, Error> {
    match scope {
        NOTE | SYNC | RECOVERY | EDITOR_HISTORY | MAP_VIEW | QUICK_DRAFT | RESTORE
            if !id.is_empty() =>
        {
            ()
        }
        SPACE | PROJECT if id.is_empty() => (),
        CLEANUP if crate::legacy_history::valid_id(id) => (),
        _ => return Err(INVALID),
    }
    Ok(format!(
        "{scope}\0v1\0argon2id:m=65536,t=3,p=4\0aes-256-gcm\0{id}"
    ))
}

impl Envelope {
    /// The caller specifies which record type is expected. Unlike JSON object
    /// decoding through a Value, serde's struct decoder checks field identity.
    pub fn parse(raw: &[u8], scope: &str) -> Result<Self, Error> {
        let scope = known_scope(scope)?;
        // A struct also accepts a positional array in serde. Go requires an object.
        if raw.trim_ascii_start().first() != Some(&b'{') {
            return Err(INVALID);
        }
        let wire: Wire<'_> = serde_json::from_slice(raw).map_err(|_| INVALID)?;
        if wire.vault != scope {
            return Err(INVALID);
        }
        if wire.version != 1
            || wire.kdf != KDF
            || wire.memory != MEMORY_KIB
            || wire.iterations != ITERATIONS
            || wire.parallelism != LANES
            || wire.cipher != CIPHER
        {
            return Err(UNSUPPORTED);
        }
        let mut salt = [0; SALT_LEN];
        if BASE64_STANDARD
            .decode_slice(wire.salt.as_bytes(), &mut salt)
            .map_err(|_| INVALID)?
            != SALT_LEN
        {
            return Err(INVALID);
        }
        let data = BASE64_STANDARD
            .decode(wire.data.as_bytes())
            .map_err(|_| INVALID)?;
        if data.len() < NONCE_LEN + TAG_LEN {
            return Err(INVALID);
        }
        Ok(Self { scope, salt, data })
    }

    /// The minimum length applies to new passwords only. Unlocking accepts
    /// the exact existing UTF-8 bytes without trimming or normalizing.
    pub fn unlock(&self, password: &str, id: &str) -> Result<(Key, Zeroizing<Vec<u8>>), Error> {
        let key = Key::derive(password, self.salt)?;
        let plain = self.open(&key, id)?;
        Ok((key, plain))
    }

    /// Authenticate with a previously derived key. This is used for repeated
    /// saves and archive records, never for a different file salt.
    pub fn open(&self, key: &Key, id: &str) -> Result<Zeroizing<Vec<u8>>, Error> {
        if self.salt != key.salt {
            return Err(PASSWORD);
        }
        let aad = associated_data(self.scope, id)?;
        let (nonce, rest) = self.data.split_at(NONCE_LEN);
        let (bytes, tag) = rest.split_at(rest.len() - TAG_LEN);
        let mut plain = Zeroizing::new(bytes.to_vec());
        key.cipher()
            .decrypt_in_place_detached(
                Nonce::from_slice(nonce),
                aad.as_bytes(),
                plain.as_mut_slice(),
                Tag::from_slice(tag),
            )
            .map_err(|_| PASSWORD)?;
        Ok(plain)
    }
}

impl Key {
    /// The device store supplies the version and binds the item to its target.
    /// Do not implement serde for Key or put this buffer in a workspace file.
    pub(crate) fn device_bytes(&self) -> Zeroizing<Vec<u8>> {
        let mut bytes = Zeroizing::new(Vec::with_capacity(SALT_LEN + self.secret.len()));
        bytes.extend_from_slice(&self.salt);
        bytes.extend_from_slice(self.secret.as_slice());
        bytes
    }

    pub(crate) fn from_device(bytes: &[u8]) -> Result<Self, Error> {
        let (salt, raw) = bytes.split_at_checked(SALT_LEN).ok_or(INVALID)?;
        if raw.len() != 32 {
            return Err(INVALID);
        }
        let mut secret = Box::new(Zeroizing::new([0; 32]));
        secret.copy_from_slice(raw);
        Ok(Self {
            salt: salt.try_into().map_err(|_| INVALID)?,
            secret,
        })
    }

    fn derive(password: &str, salt: [u8; SALT_LEN]) -> Result<Self, Error> {
        let params = Params::new(MEMORY_KIB, ITERATIONS, LANES, Some(32)).map_err(|_| DERIVE)?;
        let mut key = Key {
            salt,
            secret: Box::new(Zeroizing::new([0; 32])),
        };
        // Supply the memory arena so that all blocks are cleared on return,
        // including the failure path.
        let mut blocks = Zeroizing::new(Vec::<Block>::new());
        blocks
            .try_reserve_exact(params.block_count())
            .map_err(|_| DERIVE)?;
        blocks.resize(params.block_count(), Block::default());
        let kdf = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        kdf.hash_password_into_with_memory(
            password.as_bytes(),
            &salt,
            key.secret.as_mut_slice(),
            blocks.as_mut_slice(),
        )
        .map_err(|_| DERIVE)?;
        Ok(key)
    }

    pub fn new(password: &str) -> Result<Self, Error> {
        if password.chars().take(8).count() < 8 {
            return Err(WEAK);
        }
        let mut salt = [0; SALT_LEN];
        getrandom::fill(&mut salt).map_err(|_| RANDOM)?;
        Self::derive(password, salt)
    }

    fn cipher(&self) -> Cipher {
        Cipher::new((&**self.secret).into())
    }

    /// Go's cipher.NewGCMWithRandomNonce encodes nonce || ciphertext || tag.
    /// Always generate the nonce anew, even for an unchanged snapshot.
    pub fn seal(&self, scope: &str, id: &str, plaintext: &[u8]) -> Result<String, Error> {
        let aad = associated_data(scope, id)?;
        let mut nonce = [0; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|_| RANDOM)?;
        let mut data = Zeroizing::new(Vec::with_capacity(NONCE_LEN + plaintext.len() + TAG_LEN));
        data.extend_from_slice(&nonce);
        data.extend_from_slice(plaintext);
        let tag = self
            .cipher()
            .encrypt_in_place_detached(
                Nonce::from_slice(&nonce),
                aad.as_bytes(),
                &mut data[NONCE_LEN..],
            )
            .map_err(|_| SEAL)?;
        data.extend_from_slice(&tag);
        serde_json::to_string(&Wire {
            vault: scope.into(),
            version: 1,
            kdf: KDF.into(),
            memory: MEMORY_KIB,
            iterations: ITERATIONS,
            parallelism: LANES,
            cipher: CIPHER.into(),
            salt: BASE64_STANDARD.encode(self.salt).into(),
            data: BASE64_STANDARD.encode(data.as_slice()).into(),
        })
        .map_err(|_| SEAL)
    }

    #[cfg(feature = "server")]
    fn backup_seed(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(self.record_mac("videron.backup.v1\0MLKEM768-X25519\0", &[]))
    }

    /// Public recipient used by Videron Sync to wrap pre-existing backups.
    /// Keep the workspace key and the domain-separated seed off the wire.
    #[cfg(feature = "server")]
    pub(crate) fn backup_public_key(&self) -> Result<Vec<u8>, Error> {
        unsafe extern "C" {
            fn VideronBackupRecipient(
                seed: *const u8,
                length: usize,
                out: *mut u8,
                capacity: usize,
            ) -> i32;
        }
        let seed = self.backup_seed();
        let mut public = vec![0; 1184 + 32];
        // SAFETY: this synchronous adapter checks both lengths before copying
        // and does not retain pointers to either Rust allocation.
        let ok = unsafe {
            VideronBackupRecipient(seed.as_ptr(), seed.len(), public.as_mut_ptr(), public.len())
        };
        if ok != 1 {
            return Err(SEAL);
        }
        Ok(public)
    }

    /// Content ID of a Go encrypted history object, using its literal
    /// "lineage/kind/" prefix and the exact original bytes.
    pub fn record_mac(&self, prefix: &str, data: &[u8]) -> [u8; 32] {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(self.secret.as_slice()).expect("fixed HMAC key size");
        mac.update(prefix.as_bytes());
        mac.update(data);
        mac.finalize().into_bytes().into()
    }
}

// VDB v1 from internal/backupvault. An encrypted archive from before a
// workspace was protected contains a tar stream of OLD records. Only the
// existing HPKE adapter needs the recipient seed. Each data frame stays in
// memory and is authenticated before exposing any bytes to the tar reader.
#[cfg(feature = "server")]
pub(crate) mod backup {
    use super::*;
    use sha2::Digest;
    use std::io::{self, Read};

    const MAGIC: &[u8] = b"VDBACK\0\x01";
    const SALT_END: usize = MAGIC.len() + SALT_LEN;
    const INFO_END: usize = SALT_END + 64;
    const HEADER: usize = INFO_END + 1088 + 32 + 32 + TAG_LEN;
    const CHUNK: usize = 256 << 10;

    pub(crate) fn open<'a>(
        key: &Key,
        input: &'a mut dyn Read,
    ) -> Result<(String, impl Read + 'a), Error> {
        unsafe extern "C" {
            fn VideronOpenBackupKey(
                seed: *const u8,
                length: usize,
                header: *const u8,
                size: usize,
                out: *mut u8,
                capacity: usize,
            ) -> i32;
        }

        let mut header = [0; HEADER];
        input.read_exact(&mut header).map_err(|_| INVALID)?;
        let lineage = std::str::from_utf8(&header[SALT_END..INFO_END]).map_err(|_| INVALID)?;
        if !header.starts_with(MAGIC)
            || !crate::legacy_history::valid_id(lineage)
            || header[MAGIC.len()..SALT_END] != key.salt
        {
            return Err(INVALID);
        }
        let seed = key.backup_seed();
        let mut secret = Zeroizing::new([0u8; 32]);
        // SAFETY: all buffers are disjoint, fixed-size allocations. The Go
        // wrapper verifies the lengths, copies synchronously and retains none.
        let result = unsafe {
            VideronOpenBackupKey(
                seed.as_ptr(),
                seed.len(),
                header.as_ptr(),
                header.len(),
                secret.as_mut_ptr(),
                secret.len(),
            )
        };
        if result != 1 {
            return Err(PASSWORD);
        }
        let mut aad = [0; 40];
        aad[..32].copy_from_slice(&Sha256::digest(header));
        Ok((
            lineage.to_owned(),
            Frames {
                input,
                cipher: Cipher::new((&*secret).into()),
                aad,
                index: 0,
                clear: Zeroizing::new(vec![0; CHUNK]),
                available: 0..0,
                done: false,
            },
        ))
    }

    struct Frames<'a> {
        input: &'a mut dyn Read,
        cipher: Cipher,
        aad: [u8; 40],
        index: u32,
        clear: Zeroizing<Vec<u8>>,
        available: std::ops::Range<usize>,
        done: bool,
    }

    impl Read for Frames<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if buf.is_empty() || self.done {
                return Ok(0);
            }
            if self.available.is_empty() {
                let mut count = [0; 4];
                self.input.read_exact(&mut count)?;
                let n = u32::from_be_bytes(count) as usize;
                if n > CHUNK || n > 0 && self.index == u32::MAX {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                self.aad[32..36].copy_from_slice(&self.index.to_be_bytes());
                self.aad[36..].copy_from_slice(&count);
                let mut nonce = Nonce::default();
                let mut tag = Tag::default();
                self.input.read_exact(&mut nonce)?;
                self.input.read_exact(&mut self.clear[..n])?;
                self.input.read_exact(&mut tag)?;
                self.cipher
                    .decrypt_in_place_detached(&nonce, &self.aad, &mut self.clear[..n], &tag)
                    .map_err(|_| io::ErrorKind::InvalidData)?;
                if n == 0 {
                    // Only the authenticated empty frame followed by a clean
                    // EOF can terminate the stream, even after the tar footer.
                    if self.input.read(&mut [0])? != 0 {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    self.done = true;
                    return Ok(0);
                }
                self.available = 0..n;
                self.index += 1;
            }
            let n = self.available.len().min(buf.len());
            buf[..n].copy_from_slice(&self.clear[self.available.start..][..n]);
            self.available.start += n;
            Ok(n)
        }
    }

    #[cfg(test)]
    #[test]
    fn go_v1_fixture_needs_matching_workspace_and_final_frame() {
        // Frozen artifact and synthetic values from internal/backupvault.
        let key = Key::derive("backup restore fixture", *b"0123456789abcdef").unwrap();
        let bytes = BASE64_STANDARD
            .decode(
                include_str!("../tools/opaque/testdata/v1.b64")
                    .lines()
                    .collect::<String>(),
            )
            .unwrap();
        let restore = |mut input: &[u8]| -> Result<Vec<u8>, Error> {
            let (lineage, mut stream) = open(&key, &mut input)?;
            assert_eq!(
                lineage,
                "9ac6a0ad04b5787d2c66bffe67d48492975c0728ff04fbdc0bd8551357e8a365"
            );
            let mut plain = Vec::new();
            stream.read_to_end(&mut plain).map_err(|_| INVALID)?;
            Ok(plain)
        };
        assert_eq!(restore(&bytes).unwrap(), b"historical record");
        for cut in [0, HEADER - 1, HEADER, bytes.len() - 32, bytes.len() - 1] {
            assert!(restore(&bytes[..cut]).is_err());
        }
        for offset in [MAGIC.len(), INFO_END, HEADER, HEADER + 4, bytes.len() - 1] {
            let mut corrupt = bytes.clone();
            corrupt[offset] ^= 1;
            assert!(restore(&corrupt).is_err());
        }
        let last = bytes.len() - (4 + NONCE_LEN + TAG_LEN);
        let repeated = [&bytes[..last], &bytes[HEADER..]].concat();
        assert!(restore(&repeated).is_err());
        let mut trailing = bytes;
        trailing.push(0);
        assert!(restore(&trailing).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_key_roundtrip_requires_exact_salt_and_secret() {
        let key = Key {
            salt: [15; SALT_LEN],
            secret: Box::new(Zeroizing::new([67; 32])),
        };
        let raw = key.seal(NOTE, "test-note", b"saved").unwrap();
        let envelope = Envelope::parse(raw.as_bytes(), NOTE).unwrap();
        let mut bytes = key.device_bytes();
        assert_eq!(bytes.len(), SALT_LEN + 32);
        let restored = Key::from_device(&bytes).unwrap();
        assert_eq!(
            envelope.open(&restored, "test-note").unwrap().as_slice(),
            b"saved"
        );
        for i in [0, SALT_LEN] {
            bytes[i] ^= 1;
            let wrong = Key::from_device(&bytes).unwrap();
            assert!(envelope.open(&wrong, "test-note").is_err());
            bytes[i] ^= 1;
        }
        for wrong_length in [0, SALT_LEN, SALT_LEN + 31, SALT_LEN + 33] {
            assert!(Key::from_device(&vec![0; wrong_length]).is_err());
        }
    }

    #[test]
    fn archive_mac_matches_go_fixture() {
        let key = Key {
            salt: [0; SALT_LEN],
            secret: Box::new(Zeroizing::new(std::array::from_fn(|i| i as u8))),
        };
        let id = key.record_mac("lineage/objects/", b"payload");
        assert_eq!(
            id.iter().map(|b| format!("{b:02x}")).collect::<String>(),
            "32d350ed28077e4417d004cab533508f28bfad499198bed3c7e987a7d428f2b0"
        );
    }
}
