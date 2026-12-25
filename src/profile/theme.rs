//! Device-local theme choice. Save the mode itself so the first unlock
//! prompt can follow the system even if its colours changed while closed.
use super::{Directory, MISSING, Profile, Result, atomic_file};
use sha2::{Digest, Sha256};

const FILE: &str = "interface-theme.json";
const LIMIT: usize = 128;
const READ: &str = "Не удалось прочитать файл";
const SAVE: &str = "Не удалось сохранить выбор на этом устройстве";

impl Profile {
    fn theme_bytes(&self) -> Result<Option<Vec<u8>>> {
        let dir = self.personal().parent().ok_or(READ)?;
        match Directory::root(dir).and_then(|d| d.bytes(FILE.as_ref(), LIMIT)) {
            Ok(data) => Ok(Some(data)),
            Err(MISSING) => Ok(None),
            Err(_) => Err(READ),
        }
    }

    /// None follows the OS. An explicit choice overrides it on this device.
    pub fn load_theme(&self) -> Result<Option<bool>> {
        let Some(data) = self.theme_bytes()? else {
            return Ok(None);
        };
        match serde_json::from_slice::<String>(&data).as_deref() {
            Ok("system") => Ok(None),
            Ok("light") => Ok(Some(false)),
            Ok("dark") => Ok(Some(true)),
            _ => Err(READ),
        }
    }

    pub fn save_theme(&self, dark: Option<bool>) -> Result<()> {
        let mode = match dark {
            None => "system",
            Some(false) => "light",
            Some(true) => "dark",
        };
        let path = self.personal().with_file_name(FILE);
        let data = serde_json::to_vec(mode).map_err(|_| SAVE)?;
        let previous = self.theme_bytes().map_err(|_| SAVE)?;
        if previous.as_ref() == Some(&data) || previous.is_none() && dark.is_none() {
            return Ok(());
        }
        // An explicit choice can replace an unfamiliar mode, but never a
        // workspace or other object placed at this path.
        if previous
            .as_ref()
            .is_some_and(|bytes| serde_json::from_slice::<String>(bytes).is_err())
        {
            return Err(SAVE);
        }
        let digest = previous.map(|bytes| Sha256::digest(bytes).into());
        atomic_file::write_limited(&path, &data, digest, LIMIT).map_err(|_| SAVE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn restart_remembers_mode_only_on_this_device_and_leaves_workspaces_untouched() {
        let home = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let profile = || Profile::load_in(home.path()).unwrap();
        let mut p = profile();
        assert_eq!(p.load_theme().unwrap(), None);
        p.save_theme(None).unwrap();
        assert!(!home.path().join(FILE).exists());

        let space = other.path().join("Videron.space");
        fs::write(&space, b"external").unwrap();
        fs::write(p.personal(), b"personal").unwrap();
        p.activate(&space, false).unwrap();
        let index = home.path().join(super::super::INDEX);
        let before = fs::read(&index).unwrap();
        for (choice, name) in [
            (Some(true), "dark"),
            (Some(false), "light"),
            (None, "system"),
        ] {
            p.save_theme(choice).unwrap();
            assert_eq!(profile().load_theme().unwrap(), choice);
            assert_eq!(
                fs::read(home.path().join(FILE)).unwrap(),
                serde_json::to_vec(name).unwrap()
            );
            assert_eq!(
                Profile::load_in(other.path())
                    .unwrap()
                    .load_theme()
                    .unwrap(),
                None
            );
            assert_eq!(fs::read(&index).unwrap(), before);
            assert_eq!(fs::read(&space).unwrap(), b"external");
            assert_eq!(fs::read(p.personal()).unwrap(), b"personal");
        }
    }

    #[test]
    fn unknown_mode_is_repairable_without_overwriting_other_data() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join(FILE);
        fs::write(&file, br#""unknown""#).unwrap();
        let p = Profile::load_in(home.path()).unwrap();
        assert_eq!(p.load_theme(), Err(READ));
        p.save_theme(Some(false)).unwrap();
        assert_eq!(p.load_theme().unwrap(), Some(false));
        for invalid in [br#"{"notes":[]}"#.as_slice(), &[b'x'; LIMIT + 1]] {
            fs::write(&file, invalid).unwrap();
            assert_eq!(p.load_theme(), Err(READ));
            assert_eq!(p.save_theme(None), Err(SAVE));
            assert_eq!(fs::read(&file).unwrap(), invalid);
        }
    }
}
