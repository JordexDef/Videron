//! Device preferences only. Never persist a download URL or an installer path.
use super::{Directory, MISSING, Profile, Result, atomic_file};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const FILE: &str = "updates.json";
const LIMIT: usize = 512;
const SAVE: &str = "Не удалось сохранить выбор на этом устройстве";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UpdateOptions {
    pub automatic: bool,
    pub last_check: u64,
    // A restart during the cooldown must not hide an available update.
    // This is a hint only. Installation always needs a fresh verified offer.
    pub available_for: Option<String>,
}

impl Default for UpdateOptions {
    fn default() -> Self {
        Self {
            automatic: true,
            last_check: 0,
            available_for: None,
        }
    }
}

impl UpdateOptions {
    pub fn due(&self, now: u64) -> bool {
        self.automatic
            && (self.last_check == 0 || self.last_check > now || now - self.last_check >= 86_400)
    }
}

impl Profile {
    fn update_bytes(&self) -> Result<Option<Vec<u8>>> {
        let dir = self.personal().parent().ok_or(SAVE)?;
        match Directory::root(dir).and_then(|d| d.bytes(FILE.as_ref(), LIMIT)) {
            Ok(data) => Ok(Some(data)),
            Err(MISSING) => Ok(None),
            Err(_) => Err(SAVE),
        }
    }

    pub fn load_updates(&self) -> Result<UpdateOptions> {
        match self.update_bytes()? {
            None => Ok(UpdateOptions::default()),
            Some(data) => serde_json::from_slice(&data).map_err(|_| SAVE),
        }
    }

    pub fn save_updates(&self, options: &UpdateOptions) -> Result<()> {
        let previous = self.update_bytes()?;
        let data = serde_json::to_vec(options).map_err(|_| SAVE)?;
        if previous.as_ref() == Some(&data) {
            return Ok(());
        }
        if let Some(raw) = &previous {
            serde_json::from_slice::<UpdateOptions>(raw).map_err(|_| SAVE)?;
        }
        let digest = previous.map(|p| Sha256::digest(p).into());
        atomic_file::write_limited(&self.personal().with_file_name(FILE), &data, digest, LIMIT)
            .map_err(|_| SAVE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn daily_check_is_local_and_respects_opt_out_and_clock_changes() {
        let dir = tempfile::tempdir().unwrap();
        let profile = || Profile::load_in(dir.path()).unwrap();
        let mut prefs = profile().load_updates().unwrap();
        assert!(prefs.due(123));
        prefs.last_check = 123;
        prefs.available_for = Some("0.1.0".into());
        profile().save_updates(&prefs).unwrap();
        let mut saved = profile().load_updates().unwrap();
        assert_eq!(saved, prefs);
        assert!(!saved.due(123 + 86_399));
        assert!(saved.due(123 + 86_400));
        assert!(saved.due(50));
        saved.automatic = false;
        profile().save_updates(&saved).unwrap();
        assert!(!profile().load_updates().unwrap().due(900_000));
        assert!(!profile().personal().exists());
    }
    #[test]
    fn corrupt_settings_are_not_silently_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let file = dir.path().join(FILE);
        std::fs::write(&file, b"broken").unwrap();
        assert!(profile.load_updates().is_err());
        assert!(profile.save_updates(&UpdateOptions::default()).is_err());
        assert_eq!(std::fs::read(file).unwrap(), b"broken");
    }
}
