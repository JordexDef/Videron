//! Presentation preferences live next to the device's theme and language,
//! independent of workspace files and still readable before unlocking.
use super::{Directory, MISSING, Profile, Result, atomic_file};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
const FILE: &str = "interface-display.json";
const LIMIT: usize = 256;
const SAVE: &str = "Не удалось сохранить выбор на этом устройстве";
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DisplayOptions {
    pub percent: u16,
    pub reduce_motion: bool,
}
impl Default for DisplayOptions {
    fn default() -> Self {
        Self {
            percent: 100,
            reduce_motion: false,
        }
    }
}
impl DisplayOptions {
    pub const MIN: u16 = 80;
    pub const MAX: u16 = 150;
    pub fn step(self, delta: i16) -> Self {
        let percent = if delta == 0 {
            100
        } else {
            self.percent
                .saturating_add_signed(delta)
                .clamp(Self::MIN, Self::MAX)
        };
        Self { percent, ..self }
    }
    fn valid(&self) -> bool {
        (Self::MIN..=Self::MAX).contains(&self.percent) && self.percent.is_multiple_of(10)
    }
}
impl Profile {
    fn display_bytes(&self) -> Result<Option<Vec<u8>>> {
        let dir = self.personal().parent().ok_or(SAVE)?;
        match Directory::root(dir).and_then(|d| d.bytes(FILE.as_ref(), LIMIT)) {
            Ok(data) => Ok(Some(data)),
            Err(MISSING) => Ok(None),
            Err(_) => Err(SAVE),
        }
    }
    pub fn load_display(&self) -> DisplayOptions {
        self.display_bytes()
            .ok()
            .flatten()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .filter(DisplayOptions::valid)
            .unwrap_or_default()
    }
    pub fn save_display(&self, options: DisplayOptions) -> Result<()> {
        if !options.valid() {
            return Err(SAVE);
        }
        let previous = self.display_bytes()?;
        let data = serde_json::to_vec(&options).map_err(|_| SAVE)?;
        if previous.as_ref() == Some(&data)
            || previous.is_none() && options == DisplayOptions::default()
        {
            return Ok(());
        }
        if previous
            .as_ref()
            .is_some_and(|p| serde_json::from_slice::<DisplayOptions>(p).is_err())
        {
            return Err(SAVE);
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
    fn restart_and_invalid_display_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = || Profile::load_in(dir.path()).unwrap();
        let defaults = p().load_display();
        assert_eq!(defaults.percent, 100);
        assert_eq!(defaults.step(-100).percent, 80);
        assert_eq!(defaults.step(100).percent, 150);
        let x = DisplayOptions {
            percent: 120,
            reduce_motion: true,
        };
        p().save_display(x).unwrap();
        assert_eq!(p().load_display(), x);
        assert!(p().load_display().step(0).reduce_motion);
        let path = dir.path().join(FILE);
        for bad in [
            r#"{"percent":0,"reduceMotion":true}"#,
            r#"{"percent":400,"reduceMotion":false}"#,
        ] {
            std::fs::write(&path, bad).unwrap();
            assert_eq!(p().load_display(), defaults);
        }
        let other = r#"{"notes":[]}"#;
        std::fs::write(&path, other).unwrap();
        assert!(p().save_display(x).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), other);
    }
}
