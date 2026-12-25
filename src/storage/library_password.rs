//! Replace the library envelope, preserving all inline spaces and independent
//! note envelopes. A folder replica must migrate its history separately.
use super::*;
use crate::profile::Profile;

impl Store {
    /// Change a standalone library file. Use change_profile_password when
    /// the device index also tracks this library's protection status.
    pub fn change_library_password(
        &self,
        current: Option<&str>,
        new_password: Option<&str>,
        layout: &Layout,
    ) -> Result<OpenFile> {
        self.replace_library_envelope(current, new_password, layout, None)
    }

    pub fn change_profile_password(
        &self,
        current: Option<&str>,
        new_password: Option<&str>,
        layout: &Layout,
        profile: &mut Profile,
    ) -> Result<OpenFile> {
        self.replace_library_envelope(current, new_password, layout, Some(profile))
    }

    fn replace_library_envelope(
        &self,
        current: Option<&str>,
        new_password: Option<&str>,
        layout: &Layout,
        mut profile: Option<&mut Profile>,
    ) -> Result<OpenFile> {
        if !self.library() || self.original.outer.is_some() {
            return Err("Пароль библиотеки не меняет защиту папочного пространства");
        }
        if self.encrypted() {
            // A session opened with a device key still requires the current
            // password. Authenticate the exact file this editor opened.
            let password = current.ok_or(LOCKED)?;
            let disk = atomic_file::read(self.path())?;
            if canonical_path(self.path())? != self.identity()?
                || <[u8; 32]>::from(Sha256::digest(&disk)) != self.digest
            {
                return Err(legacy_history::CHANGED);
            }
            let bytes = disk.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&disk);
            drop(Envelope::parse(bytes, PROJECT)?.unlock(password, "")?);
        } else {
            if current.is_some() || new_password.is_none() {
                return Err(vault::INVALID);
            }
            self.ensure_current()?;
        }

        // Validate every space, including pending map edits and any recovered
        // changes, before altering either the index or the on-disk library.
        let key = new_password.map(Key::new).transpose()?.map(Arc::new);
        let raw = self.materialize(layout, false, None)?;
        let encoded;
        let output = if let Some(key) = &key {
            encoded = self.encode(&raw, Some(key))?;
            encoded.as_str()
        } else {
            // This authenticated removal is the only explicit downgrade.
            // Normal save and export must keep rejecting an absent key.
            raw.as_str()
        };
        let mut next = Self::project(
            self.path.clone(),
            output.as_bytes(),
            raw.as_bytes(),
            key.as_ref().map(|_| PROJECT),
            key,
        )?;
        let _lease = profile
            .as_deref_mut()
            .map(|profile| {
                profile.prepare_library_password(
                    self.path(),
                    self.encrypted(),
                    new_password.is_some(),
                    output.as_bytes(),
                )
            })
            .transpose()?;
        // Use the ordinary journal lease and atomic compare-and-publish.
        // The previous session's access handles do not match the new file.
        let publication = self.publish(output.as_bytes());
        let finish = profile
            .map(|profile| {
                if publication.is_ok() {
                    profile.forget_cameras(self.path());
                }
                profile.finish_library_password(publication.is_ok())
            })
            .transpose();
        next.store.recovery_warning = match publication {
            Err(error) => {
                finish?;
                return Err(error);
            }
            // Never report a failed password change after committing it.
            Ok(_) if finish.is_err() => Some(
                "Защита библиотеки изменена. Не удалось обновить список пространств. Откройте приложение заново",
            ),
            Ok(warning) => warning,
        };
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recovery_file::Journal;
    use std::fs;

    const FIRST: &str = "workspace-fixture-only";
    const SECOND: &str = "другой-пароль";

    #[test]
    fn profile_change_survives_restarts_and_drops_old_camera_records() {
        let dir = tempfile::tempdir().unwrap();
        let path = Profile::load_in(dir.path()).unwrap().personal().to_owned();
        Store::create_personal(&path).unwrap();
        let views = path.with_file_name("map-views.json");
        for (old, new) in [
            (None, Some(FIRST)),
            (Some(FIRST), Some(SECOND)),
            (Some(SECOND), None),
        ] {
            let mut profile = Profile::load_in(dir.path()).unwrap();
            assert_eq!(profile.was_encrypted(&path), old.is_some());
            let mut file = Store::open(&profile.startup(), old).unwrap();
            file.file.maps[0].scene.camera.zoom = 1.;
            file.store
                .prepare_cameras(&profile, &file.file.maps, &[true])
                .unwrap()
                .finish()
                .unwrap();
            assert_ne!(fs::read_to_string(&views).unwrap(), "[]");
            let layout = Layout::capture(&file.file.maps);
            let next = file
                .store
                .change_profile_password(old, new, &layout, &mut profile)
                .unwrap();
            assert_eq!(next.store.recovery_warning(), None);
            assert_eq!(fs::read_to_string(&views).unwrap(), "[]");
            let mut restart = Profile::load_in(dir.path()).unwrap();
            assert_eq!(restart.was_encrypted(&path), new.is_some());
            restart.activate(&path, new.is_some()).unwrap();
            assert_eq!(
                Store::open(&path, new).unwrap().store.encrypted(),
                new.is_some()
            );
            if new.is_some() {
                assert!(restart.activate(&path, false).is_err());
            }
        }
    }

    #[test]
    fn rejected_profile_write_preserves_the_library_and_clears_its_intent() {
        let dir = tempfile::tempdir().unwrap();
        let mut profile = Profile::load_in(dir.path()).unwrap();
        let path = profile.personal().to_owned();
        let file = Store::create_personal(&path).unwrap();
        let original = fs::read(&path).unwrap();
        let layout = Layout::capture(&file.file.maps);
        let mut stale = profile.clone();
        let other = Store::create_personal(&path.with_file_name("unrelated.json")).unwrap();
        profile.activate(other.store.path(), false).unwrap();
        let index = path.with_file_name("workspaces.json");
        let registered = fs::read(&index).unwrap();
        assert!(
            file.store
                .change_profile_password(None, Some(FIRST), &layout, &mut stale)
                .is_err()
        );
        assert!(
            other
                .store
                .change_profile_password(None, Some(FIRST), &layout, &mut profile)
                .is_err()
        );
        assert_eq!(fs::read(&index).unwrap(), registered);
        assert_eq!(fs::read(other.store.path()).unwrap(), original);

        // A live writer blocks the library publication after the profile
        // was prepared. Roll back the intent without changing the selection.
        let _busy = Journal::new(&path).unwrap().try_lease().unwrap();
        assert_eq!(
            file.store
                .change_profile_password(None, Some(FIRST), &layout, &mut profile)
                .err(),
            Some(crate::recovery_file::BUSY)
        );
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(fs::read(&index).unwrap(), registered);
        let restart = Profile::load_in(dir.path()).unwrap();
        assert_eq!(restart.active(), other.store.path());
        assert!(!restart.was_encrypted(&path));
    }

    #[test]
    fn protect_recovered_library_in_place_preserves_inactive_spaces_and_plugins() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let doc = json!({
            "version":3, "active":"personal", "spaces":{
                "personal":{"areas":[],"notes":[{"id":"a","title":"old title"}]},
                "second":{"areas":[],"notes":[{"id":"a","title":"internal second"}]},
                "external":{"folder":"never-follow-folder"}
            },
            "plugins":[{"name":"test-only extension"}]
        });
        fs::write(&path, doc.to_string()).unwrap();
        let mut file = Store::open(&path, None).unwrap();
        let layout = Layout::capture(&file.file.maps);
        file.store.rename("a", None, "recovered title").unwrap();
        file.store.checkpoint(&layout).unwrap();
        drop(file);
        let file = Store::open(&path, None).unwrap();
        assert!(file.store.recovered());
        let journal = Journal::new(&path).unwrap();
        assert_eq!(
            file.store
                .change_library_password(None, Some("short"), &layout)
                .err(),
            Some(vault::WEAK)
        );
        assert!(journal.exists().unwrap());
        let locked = file
            .store
            .change_library_password(None, Some(FIRST), &layout)
            .unwrap();
        assert!(locked.store.encrypted());
        assert!(!journal.exists().unwrap());
        assert!(!locked.store.changed(&layout));
        assert_eq!(Store::open(&path, None).err(), Some(LOCKED));
        let disk = fs::read_to_string(&path).unwrap();
        for secret in [
            "recovered title",
            "internal second",
            "never-follow-folder",
            "test-only extension",
            FIRST,
        ] {
            assert!(!disk.contains(secret));
        }
        let reopened = Store::open(&path, Some(FIRST)).unwrap();
        let saved = &reopened.store.original.document;
        assert_eq!(
            saved["spaces"]["personal"]["notes"][0]["title"],
            "recovered title"
        );
        assert_eq!(saved["spaces"]["second"], doc["spaces"]["second"]);
        assert_eq!(saved["spaces"]["external"], doc["spaces"]["external"]);
        assert_eq!(saved["plugins"], doc["plugins"]);
    }

    #[test]
    fn rotate_and_remove_go_library_password_keeps_note_ciphertext_and_revokes_old_grants() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let fixture = include_bytes!("../../fixtures/protected/v047/library.json");
        fs::write(&path, fixture).unwrap();
        let old = Store::open(&path, Some(FIRST)).unwrap();
        let layout = Layout::capture(&old.file.maps);
        let first = old.store.access().unwrap();
        let sealed = &old.store.note("compat-note").unwrap()["sealed"];
        for (current, new, error) in [
            (None, None, LOCKED),
            (Some("wrong"), Some(SECOND), vault::PASSWORD),
            (Some(FIRST), Some("short"), vault::WEAK),
        ] {
            assert_eq!(
                old.store
                    .change_library_password(current, new, &layout)
                    .err(),
                Some(error)
            );
            assert_eq!(fs::read(&path).unwrap(), fixture);
        }
        let fresh = old
            .store
            .change_library_password(Some(FIRST), Some(SECOND), &layout)
            .unwrap();
        assert_eq!(first.reopen(&path).err(), Some(LOCKED));
        assert_eq!(Store::open(&path, Some(FIRST)).err(), Some(vault::PASSWORD));
        let second = fresh.store.access().unwrap();
        let fresh = Store::open(&path, Some(SECOND)).unwrap();
        let before = fs::read(&path).unwrap();
        assert_eq!(
            fresh
                .store
                .change_library_password(Some("wrong"), None, &layout)
                .err(),
            Some(vault::PASSWORD)
        );
        assert_eq!(fs::read(&path).unwrap(), before);
        let plain = fresh
            .store
            .change_library_password(Some(SECOND), None, &layout)
            .unwrap();
        assert!(!plain.store.encrypted());
        assert_eq!(second.reopen(&path).err(), Some(LOCKED));
        assert!(!fs::read_to_string(&path).unwrap().contains("Meeting notes"));
        let reopened = Store::open(&path, None).unwrap();
        assert_eq!(
            &reopened.store.note("compat-note").unwrap()["sealed"],
            sealed
        );
        assert_eq!(
            reopened
                .store
                .unlock("compat-note", "document-fixture-only")
                .unwrap()
                .title(),
            "Release 0.47"
        );
    }

    #[test]
    fn folder_space_and_concurrent_write_are_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Videron.space");
        let file = Store::create_workspace(&path, "Folder", None).unwrap();
        let before = fs::read(&path).unwrap();
        assert!(
            file.store
                .change_library_password(None, Some(FIRST), &Layout::capture(&file.file.maps))
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), before);

        let path = dir.path().join("library.json");
        let file = Store::create_personal(&path).unwrap();
        let layout = Layout::capture(&file.file.maps);
        let other = Store::open(&path, None).unwrap();
        other.store.create_space("Another editor").unwrap();
        let before = fs::read(&path).unwrap();
        assert_eq!(
            file.store
                .change_library_password(None, Some(FIRST), &layout)
                .err(),
            Some(legacy_history::CHANGED)
        );
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}
