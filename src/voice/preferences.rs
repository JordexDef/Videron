//! Settings follow the local profile, including when a workspace is on a shared disk.
use crate::{
    atomic_file,
    legacy_history::{Directory, MISSING},
    profile::Profile,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const FILE: &str = "voice-preferences.json";
const LIMIT: usize = 8192;
const READ: &str = "Не удалось прочитать настройки микрофона";
const WRITE: &str = "Не удалось сохранить выбор на этом устройстве";
const INVALID: &str = "Настройки микрофона повреждены";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Auto,
    #[default]
    Ru,
    En,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Live,
    Fast,
    Accurate,
}
impl Mode {
    fn live(&self) -> bool {
        *self == Self::Live
    }
}
fn disabled(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preferences {
    pub device: Option<String>,
    pub language: Language,
    #[serde(default, skip_serializing_if = "Mode::live")]
    pub mode: Mode,
    #[serde(default, skip_serializing_if = "disabled")]
    pub preview: bool,
}

pub(super) fn valid_id(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 2048 && !s.chars().any(char::is_control)
}
fn raw(profile: &Profile) -> Result<Option<Vec<u8>>> {
    let dir = profile.personal().parent().ok_or(READ)?;
    match Directory::root(dir).and_then(|d| d.bytes(FILE.as_ref(), LIMIT)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(MISSING) => Ok(None),
        Err(_) => Err(READ),
    }
}
impl Preferences {
    fn validate(&self) -> Result<()> {
        if self.device.as_deref().is_none_or(valid_id) {
            Ok(())
        } else {
            Err(INVALID)
        }
    }
    pub fn effective_mode(&self) -> Mode {
        if self.language == Language::Auto && self.mode == Mode::Live {
            Mode::Accurate
        } else {
            self.mode
        }
    }
    pub fn models(profile: &Profile) -> std::path::PathBuf {
        profile.personal().with_file_name("voice-models")
    }
    pub fn load(profile: &Profile) -> Result<Self> {
        let Some(data) = raw(profile)? else {
            return Ok(Self::default());
        };
        let preferences: Self = serde_json::from_slice(&data).map_err(|_| INVALID)?;
        preferences.validate()?;
        Ok(preferences)
    }
    pub fn save(&self, profile: &Profile) -> Result<()> {
        self.validate()?;
        let path = profile.personal().with_file_name(FILE);
        let digest = raw(profile)?.map(|s| Sha256::digest(s).into());
        let bytes = serde_json::to_vec(self).map_err(|_| INVALID)?;
        atomic_file::write_limited(&path, &bytes, digest, LIMIT).map_err(|_| WRITE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_remembers_only_input_id_and_language_on_this_device() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let profile = || Profile::load_in(dir.path()).unwrap();
        assert_eq!(
            Preferences::load(&profile()).unwrap(),
            Preferences::default()
        );
        let prefs = Preferences {
            device: Some("usb:abc".into()),
            language: Language::En,
            ..Default::default()
        };
        prefs.save(&profile()).unwrap();
        assert_eq!(Preferences::load(&profile()).unwrap(), prefs);
        assert_eq!(
            Preferences::load(&Profile::load_in(other.path()).unwrap()).unwrap(),
            Preferences::default()
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join(FILE)).unwrap(),
            r#"{"device":"usb:abc","language":"en"}"#
        );
        let tuned = Preferences {
            mode: Mode::Accurate,
            preview: true,
            ..prefs
        };
        tuned.save(&profile()).unwrap();
        assert_eq!(Preferences::load(&profile()).unwrap(), tuned);
        Preferences::default().save(&profile()).unwrap();
        assert_eq!(
            Preferences::load(&profile()).unwrap(),
            Preferences::default()
        );
    }
    #[test]
    fn malformed_settings_do_not_authorize_an_input() {
        let root = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(root.path()).unwrap();
        for bad in [
            r#"{"language":"ru","device":"","test":true}"#,
            r#"{"language":"en","device":""}"#,
            r#"{"language":"bad"}"#,
        ] {
            std::fs::write(root.path().join(FILE), bad).unwrap();
            assert!(Preferences::load(&profile).is_err());
        }
    }
}
