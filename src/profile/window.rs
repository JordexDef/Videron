//! The main window belongs to the device, independently of the active library.
//! Load only its small record before opening the window. Write once on approved
//! close, never from a resize or paint callback.
use super::{Directory, MISSING, atomic_file, verify_components};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const FILE: &str = "window.json";
const LIMIT: usize = 512;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowPosition {
    pub display: Option<String>,
    // Native logical window units relative to the work area, before UI zoom.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl WindowPosition {
    pub fn valid(&self) -> bool {
        [self.x, self.y].iter().all(|n| n.abs() <= 131_072.)
            && [self.width, self.height]
                .iter()
                .all(|n| (1. ..=32_768.).contains(n))
            && self
                .display
                .as_ref()
                .is_none_or(|d| d.len() <= 64 && d.is_ascii())
    }
}

pub struct WindowFile {
    path: PathBuf,
    digest: Option<[u8; 32]>,
    pub previous: Option<WindowPosition>,
}
impl WindowFile {
    pub fn local() -> Option<Self> {
        Self::open(&crate::idle::config_dir().ok()?)
    }

    pub fn open(dir: &Path) -> Option<Self> {
        let dir = super::absolute(dir).ok()?;
        verify_components(&dir, true).ok()?;
        let path = dir.join(FILE);
        let empty = || {
            Some(Self {
                path: path.clone(),
                digest: None,
                previous: None,
            })
        };
        if !dir.try_exists().ok()? {
            return empty();
        }
        let bytes = match Directory::root(&dir).ok()?.bytes(FILE.as_ref(), LIMIT) {
            Ok(raw) => raw,
            Err(MISSING) => return empty(),
            Err(_) => return None,
        };
        // Do not replace unrelated files, unsupported versions or invalid JSON.
        let state: WindowPosition = serde_json::from_slice(&bytes).ok()?;
        Some(Self {
            path,
            digest: Some(Sha256::digest(&bytes).into()),
            previous: state.valid().then_some(state),
        })
    }

    pub fn save(&self, position: &WindowPosition) -> bool {
        if !position.valid() {
            return false;
        }
        if self.previous.as_ref() == Some(position) {
            return true;
        }
        serde_json::to_vec(position).is_ok_and(|bytes| {
            atomic_file::write_limited(&self.path, &bytes, self.digest, LIMIT).is_ok()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_valid_record_from_this_instance_can_replace_window_json() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("fresh");
        let open = || WindowFile::open(&dir).unwrap();
        let start = open();
        assert!(start.previous.is_none());
        let mut state = WindowPosition {
            display: Some("monitor-2".into()),
            x: -110.5,
            y: 30.,
            width: 1110.25,
            height: 800.,
            maximized: true,
        };
        let profile = super::super::Profile::load_in(&dir).unwrap();
        assert!(start.save(&state));
        assert_eq!(open().previous, Some(state.clone()));
        let older = open();
        state.x = 8.;
        assert!(open().save(&state));
        state.x = 16.;
        assert!(!older.save(&state));
        assert_eq!(open().previous.unwrap().x, 8.);
        assert!(!profile.personal().exists());
        for width in [0., f32::NAN, 32769., f32::INFINITY] {
            state.width = width;
            assert!(!open().save(&state));
        }
        assert_eq!(open().previous.unwrap().width, 1110.25);
        for bad in [
            vec![0; LIMIT + 1],
            b"not-json".to_vec(),
            br#"{"notes":[]}"#.to_vec(),
        ] {
            std::fs::write(dir.join(FILE), &bad).unwrap();
            assert!(WindowFile::open(&dir).is_none());
            assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), bad);
        }
    }
}
