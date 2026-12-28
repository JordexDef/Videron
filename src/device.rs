//! Per-user device access. Only the OS credential service receives the
//! derived key. The local profile stores opaque consent references.
pub(crate) mod index;
mod native;
mod touch_id;
use crate::{idle, storage::LOCKED, vault::Key};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use zeroize::Zeroizing;

pub const CLEANUP_PENDING: &str =
    "Новый ключ сохранён. Разблокируйте связку ключей для удаления прежнего.";
pub const TOUCH_ID_RETRY: &str = "Повторите попытку с Touch ID или введите пароль.";
pub const STALE: &str = "Сохранённый ключ не подходит. Введите пароль заново.";
pub const REMOVED: &str = "Сохранённого ключа больше нет. Введите пароль заново.";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Target([u8; 32]);

fn hash(fields: &[&[u8]]) -> [u8; 32] {
    let mut hash = Sha256::new();
    for field in fields {
        hash.update((field.len() as u64).to_le_bytes());
        hash.update(field);
    }
    hash.finalize().into()
}
impl Target {
    pub(crate) fn new(path: &Path, scope: &str, space: &str, note: &str) -> Self {
        Self(hash(&[
            b"Videron Rust target v1",
            path.as_os_str().as_encoded_bytes(),
            scope.as_bytes(),
            space.as_bytes(),
            note.as_bytes(),
        ]))
    }
}

// Explicit locks always win over stored consent. After a full lock each
// target requires fresh authentication in this process, even in a new window.
#[derive(Default)]
struct Gate {
    locked: bool,
    exceptions: HashSet<Target>,
}
#[derive(Clone)]
pub struct Device {
    touch_id: bool,
    directory: Result<Arc<PathBuf>>,
    gate: Arc<Mutex<Gate>>,
}
impl Device {
    pub fn local() -> Self {
        Self {
            touch_id: false,
            directory: idle::config_dir().map(|p| Arc::new(p.join("saved-unlock"))),
            gate: Default::default(),
        }
    }
    pub fn in_profile(profile: &Path) -> Self {
        Self {
            touch_id: false,
            directory: Ok(Arc::new(profile.join("saved-unlock"))),
            gate: Default::default(),
        }
    }
    pub fn touch_id_available() -> bool {
        touch_id::available()
    }

    // Only the clone used for this explicit enrollment receives the choice.
    // Read policy always comes from the actual credential, never this flag.
    pub fn with_touch_id(mut self, enabled: bool) -> Self {
        self.touch_id = enabled;
        self
    }

    fn directory(&self) -> Result<&Path> {
        self.directory.as_ref().map(|p| p.as_path()).map_err(|e| *e)
    }
    fn id(&self, t: &Target) -> Result<([u8; 32], String)> {
        let digest = hash(&[
            b"Videron Rust device v1",
            self.directory()?.as_os_str().as_encoded_bytes(),
            &t.0,
        ]);
        let name = digest.iter().map(|b| format!("{b:02x}")).collect();
        Ok((digest, name))
    }
    pub fn lock_all(&self) {
        if let Ok(mut gate) = self.gate.lock() {
            gate.locked = true;
            gate.exceptions.clear();
        }
    }
    pub fn lock(&self, t: &Target) {
        if let Ok(mut gate) = self.gate.lock() {
            if gate.locked {
                gate.exceptions.remove(t);
            } else {
                gate.exceptions.insert(t.clone());
            }
        }
    }
    pub fn verified(&self, t: &Target) {
        if let Ok(mut gate) = self.gate.lock() {
            if gate.locked {
                gate.exceptions.insert(t.clone());
            } else {
                gate.exceptions.remove(t);
            }
        }
    }
    pub fn allowed(&self, t: &Target) -> bool {
        self.gate
            .lock()
            .is_ok_and(|gate| gate.locked == gate.exceptions.contains(t))
    }
    pub fn enabled(&self, t: &Target) -> Result<bool> {
        index::enabled(self.directory()?, &self.id(t)?.1)
    }
    pub fn forget(&self, t: &Target) -> Result<()> {
        self.lock(t);
        index::delete(self.directory()?, &self.id(t)?.1)
    }
    pub(crate) fn load(&self, t: &Target) -> Result<(Key, [u8; 32])> {
        if !self.allowed(t) {
            return Err(LOCKED);
        }
        let (digest, name) = self.id(t)?;
        let Some(bytes) = index::get(self.directory()?, &name)? else {
            return Err(LOCKED);
        };
        // Only a biometric record reaches the native transform. Do not
        // confuse a cancelled or unavailable sensor with a missing key.
        let bytes = touch_id::open(&name, bytes).map_err(|_| TOUCH_ID_RETRY)?;
        if bytes.len() < 64 || bytes[..32] != digest {
            return Err(STALE);
        }
        let binding = bytes[32..64].try_into().map_err(|_| STALE)?;
        let key = Key::from_device(&bytes[64..]).map_err(|_| STALE)?;
        if !self.allowed(t) {
            return Err(LOCKED);
        }
        Ok((key, binding))
    }
    pub(crate) fn save(&self, t: &Target, key: &Key, binding: [u8; 32]) -> Result<()> {
        let (digest, name) = self.id(t)?;
        let bytes = key.device_bytes();
        let mut payload = Zeroizing::new(Vec::with_capacity(64 + bytes.len()));
        payload.extend_from_slice(&digest);
        payload.extend_from_slice(&binding);
        payload.extend_from_slice(&bytes);
        if self.touch_id {
            payload = touch_id::enroll(&name, &payload)?;
        }
        index::put(self.directory()?, &name, &payload)
    }
}
