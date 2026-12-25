//! Only the visibility preference belongs to this device. No note IDs,
//! titles, active links, destinations or unlock states leave the editor.
use super::{Digest, Directory, MISSING, Profile, Result, Sha256, atomic_file};

const FILE: &str = "note-details.json";
const LIMIT: usize = 32;
const SAVE: &str = "Не удалось сохранить выбор на этом устройстве";

impl Profile {
    fn details_bytes(&self) -> Result<Option<Vec<u8>>> {
        let dir = self.personal().parent().ok_or(SAVE)?;
        match Directory::root(dir).and_then(|d| d.bytes(FILE.as_ref(), LIMIT)) {
            Ok(data) if serde_json::from_slice::<bool>(&data).is_ok() => Ok(Some(data)),
            Err(MISSING) => Ok(None),
            _ => Err(SAVE),
        }
    }

    pub fn note_details_open(&self) -> bool {
        self.details_bytes()
            .ok()
            .flatten()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(false)
    }

    pub fn save_note_details(&self, open: bool) -> Result<()> {
        let old = self.details_bytes()?;
        let data: &[u8] = if open { b"true" } else { b"false" };
        if old.as_deref() == Some(data) || old.is_none() && !open {
            return Ok(());
        }
        let digest = old.map(|bytes| Sha256::digest(bytes).into());
        atomic_file::write_limited(&self.personal().with_file_name(FILE), data, digest, LIMIT)
            .map_err(|_| SAVE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_details_are_local_to_the_profile_and_do_not_replace_unrelated_files() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let load = || Profile::load_in(dir.path()).unwrap();
        let path = dir.path().join(FILE);
        assert!(!load().note_details_open());
        load().save_note_details(false).unwrap();
        assert!(!path.exists());
        load().save_note_details(true).unwrap();
        assert!(load().note_details_open());
        assert_eq!(std::fs::read(&path).unwrap().as_slice(), b"true");
        assert!(!Profile::load_in(other.path()).unwrap().note_details_open());
        load().save_note_details(false).unwrap();
        assert!(!load().note_details_open());
        std::fs::write(&path, b"{}").unwrap();
        assert!(load().save_note_details(true).is_err());
        assert_eq!(std::fs::read(&path).unwrap().as_slice(), b"{}");
    }
}
