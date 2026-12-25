//! Move just the selected space out of the application library. The source
//! stays authoritative until its atomic replacement with the Go folder link.
use super::*;
use crate::{
    legacy_history::{CHANGED, Directory, ENVELOPE_SIZE, protection::remove_copy},
    profile::{Profile, identity},
    recovery_file::Journal,
};
use std::fs;

const MAIN: &str = "Videron.space";
const OCCUPIED: &str = "Папка занята. Выберите пустую папку.";
const CANCELLED: &str = "Перенос отменён";
const INDEX_WARNING: &str = "Пространство перенесено. Перезапустите Videron для обновления списка.";

fn only_entry(dir: &Path, expected: Option<&Path>) -> Result<()> {
    for entry in fs::read_dir(dir).map_err(|_| legacy_history::UNSAFE)? {
        if Some(entry.map_err(|_| legacy_history::UNSAFE)?.path().as_path()) != expected {
            return Err(OCCUPIED);
        }
    }
    Ok(())
}

impl Store {
    /// A protected library requires its existing password. Its derived key
    /// must never become the key of a possibly shared folder.
    pub fn move_inline(
        &self,
        profile: &mut Profile,
        layout: &Layout,
        folder: &Path,
        password: Option<&str>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<OpenFile> {
        let check = || if cancelled() { Err(CANCELLED) } else { Ok(()) };
        check()?;
        let id = self.active().ok_or(CHANGED)?;
        if self.path() != profile.personal()
            || self.path() != profile.active()
            || self.changed(layout)
            || profile.was_encrypted(self.path()) && !self.encrypted()
        {
            return Err(CHANGED);
        }
        let target = profile.checked_destination(&folder.join(MAIN))?;
        let parent = target.parent().ok_or(CHANGED)?;
        let dir = Directory::root(parent)?;
        only_entry(parent, None)?;
        let _lease = Journal::new(self.path())?.try_lease()?;
        self.check_protection_recovery()?;
        let disk = Zeroizing::new(atomic_file::read(self.path())?);
        if canonical_path(self.path())? != self.identity()?
            || <[u8; 32]>::from(Sha256::digest(&disk)) != self.digest
        {
            return Err(CHANGED);
        }
        let bytes = disk.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&disk);
        let (mut library, key) = if self.encrypted() {
            let password = password.ok_or(LOCKED)?;
            let (_, plain) = Envelope::parse(bytes, PROJECT)?.unlock(password, "")?;
            check()?;
            (parse(&plain)?, Some(Arc::new(Key::new(password)?)))
        } else {
            if password.is_some() {
                return Err(CHANGED);
            }
            (parse(bytes)?, None)
        };
        drop(disk);
        if library["active"] != id
            || library["spaces"]
                .as_object()
                .ok_or(BAD)?
                .values()
                .any(|entry| {
                    entry["folder"]
                        .as_str()
                        .is_some_and(|p| identity(Path::new(p)) == identity(parent))
                })
        {
            return Err(CHANGED);
        }
        // Take the persisted value rather than the map projection. Drawings,
        // images, sealed notes and unknown fields must round-trip verbatim.
        self.validate_notes(&library, None)?;
        let mut space = catalog::take_inline(&mut library, id)?;
        let name = self.current_space().name;
        if space.get("name").is_none() {
            space["name"] = Value::String(name.clone());
        }
        space[MARKER] = json!({"lineage":protection::fresh_lineage()?});
        library["spaces"][id] = json!({
            "name":name, "encrypted":self.encrypted(),
            "folder":parent.to_str().ok_or(legacy_history::UNSAFE)?
        });
        let remaining = Zeroizing::new(serde_json::to_string(&library).map_err(|_| BAD)?);
        drop(library);
        legacy_workspace::read(&remaining)?;
        let replacement = self.encode(&remaining, self.key.as_deref())?;
        let next_digest: [u8; 32] = Sha256::digest(replacement.as_bytes()).into();

        let (payload, ciphertext) = if let Some(key) = &key {
            let raw = Zeroizing::new(serde_json::to_vec(&space).map_err(|_| BAD)?);
            drop(space);
            let sealed = key.seal(SPACE, "", &raw)?;
            (raw, Some(sealed))
        } else {
            let mut doc = json!({"format":SPACE, "version":1});
            doc["space"] = space;
            (
                Zeroizing::new(serde_json::to_vec(&doc).map_err(|_| BAD)?),
                None,
            )
        };
        let encoded = ciphertext.as_deref().map(str::as_bytes).unwrap_or(&payload);
        let digest: [u8; 32] = Sha256::digest(encoded).into();
        check()?;
        self.ensure_current()?;
        let _index = profile.prepare_extraction(&target, self.encrypted(), next_digest)?;
        let mut installed = false;
        let result = (|| {
            only_entry(parent, None)?;
            atomic_file::write_checked(&target, encoded, None, ENVELOPE_SIZE, &check)?;
            installed = true;
            let _target_lease = Journal::new(&target)?.try_lease()?;
            let opened = Self::project(
                target.clone(),
                encoded,
                &payload,
                key.as_ref().map(|_| SPACE),
                key,
            )?;
            if !opened.store.shared_folder() || matches!(opened.history, Some(Err(_))) {
                return Err(CHANGED);
            }
            self.check_protection_recovery()?;
            atomic_file::write_checked(
                self.path(),
                replacement.as_bytes(),
                Some(self.digest),
                ENVELOPE_SIZE,
                &|| {
                    check()?;
                    only_entry(parent, Some(&target))?;
                    opened.store.ensure_current()
                },
            )
            .or_else(|e| {
                // On Unix a parent directory sync can fail after rename.
                if atomic_file::read(self.path())
                    .is_ok_and(|raw| <[u8; 32]>::from(Sha256::digest(raw)) == next_digest)
                {
                    Ok(())
                } else {
                    Err(e)
                }
            })?;
            Ok(opened)
        })();
        let registered = profile.finish_extraction(result.is_ok());
        match result {
            Ok(mut opened) => {
                if registered.is_err() {
                    opened.store.recovery_warning = Some(INDEX_WARNING);
                }
                Ok(opened)
            }
            Err(error) => {
                // Never remove a changed file or the only accessible copy.
                if installed
                    && self.ensure_current().is_ok()
                    && let Ok(journal) = Journal::new(&target)
                    && let Ok(_lock) = journal.try_lease()
                    && journal.exists() == Ok(false)
                {
                    let _ = remove_copy(&dir, MAIN, &digest);
                }
                registered?;
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    const PASSWORD: &str = "workspace-fixture-only";

    #[test]
    fn moves_active_id_only_preserves_map_links_media_and_new_edits() {
        let home = tempdir().unwrap();
        let target = tempdir().unwrap();
        let mut profile = Profile::load_in(home.path()).unwrap();
        let path = profile.personal().to_owned();
        let data = json!({
            "version":3,"active":"project-01","plugins":[{"id":"private-plugin"}],
            "spaces":{
                "second":{"name":"Office","areas":[],"notes":[],"extra":"private-space"},
                "project-01":{
                    "name":"Sketches","areas":[{"id":"studio","name":"Studio"}],
                    "notes":[
                        {"id":"A","title":"Draft","x":112,"y":224,"areaId":"studio",
                        "links":["B"],"body":[{"type":"image","src":"data:image/png;base64,Zm9v"}]},
                        {"id":"B","title":"B","body":[],"extra":{"a":1}}
                    ],
                    "view":{"manualLayout":true},"custom":"unknown"
                }
            }
        });
        fs::write(&path, data.to_string()).unwrap();
        let mut original = Store::open(&path, None).unwrap();
        let layout = Layout::capture(&original.file.maps);
        original.store.rename("B", None, "Edited").unwrap();
        assert_eq!(
            original
                .store
                .move_inline(&mut profile, &layout, target.path(), None, &|| false)
                .err(),
            Some(CHANGED)
        );
        original.store.flush(&layout).unwrap();
        let mut before = parse(&fs::read(&path).unwrap()).unwrap();
        let moved = original
            .store
            .move_inline(&mut profile, &layout, target.path(), None, &|| false)
            .unwrap();
        let disk = parse(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(disk["spaces"]["second"], data["spaces"]["second"]);
        assert_eq!(disk["active"], "second");
        assert_eq!(disk["plugins"], data["plugins"]);
        let link = &disk["spaces"]["project-01"];
        assert_eq!(link["name"], "Sketches");
        assert_eq!(link["encrypted"], false);
        assert!(link.get("notes").is_none());
        let next = Profile::load_in(home.path()).unwrap();
        let dest = next.startup();
        assert_eq!(next.external(), &[dest.clone()]);
        assert_eq!(Path::new(link["folder"].as_str().unwrap()).join(MAIN), dest);
        let mut reopened = Store::open(&dest, None).unwrap();
        assert_eq!(reopened.store.public_title("B"), Some("Edited"));
        assert!(Layout::capture(&reopened.file.maps) == Layout::capture(&moved.file.maps));
        before["spaces"]["project-01"][MARKER] = reopened.store.original_space()[MARKER].clone();
        assert_eq!(
            reopened.store.original_space(),
            &before["spaces"]["project-01"]
        );
        reopened.store.rename("B", None, "After move").unwrap();
        reopened
            .store
            .flush(&Layout::capture(&reopened.file.maps))
            .unwrap();
        assert!(dest.parent().unwrap().join(".videron-sync").is_dir());
        assert_eq!(
            Store::open(&dest, None).unwrap().store.public_title("B"),
            Some("After move")
        );
        assert_eq!(Store::open(&path, None).unwrap().store.catalog().len(), 1);
    }

    #[test]
    fn encrypted_extraction_checks_existing_password_gives_folder_its_own_salt_and_keeps_note_key()
    {
        let home = tempdir().unwrap();
        let target = tempdir().unwrap();
        let mut profile = Profile::load_in(home.path()).unwrap();
        let path = profile.personal().to_owned();
        let fixture = include_bytes!("../../fixtures/protected/v047/library.json");
        fs::write(&path, fixture).unwrap();
        let original = Store::open(&path, Some(PASSWORD)).unwrap();
        let layout = Layout::capture(&original.file.maps);
        for (password, expected) in [(None, LOCKED), (Some("wrong"), vault::PASSWORD)] {
            assert_eq!(
                original
                    .store
                    .move_inline(&mut profile, &layout, target.path(), password, &|| false)
                    .err(),
                Some(expected)
            );
            assert_eq!(fs::read(&path).unwrap(), fixture);
            assert_eq!(target.path().read_dir().unwrap().count(), 0);
        }
        original
            .store
            .move_inline(
                &mut profile,
                &layout,
                target.path(),
                Some(PASSWORD),
                &|| false,
            )
            .unwrap();
        let next = Profile::load_in(home.path()).unwrap();
        let dest = next.startup();
        assert_ne!(dest, path);
        assert!(next.was_encrypted(&dest) && next.was_encrypted(&path));
        let disk = fs::read(&dest).unwrap();
        assert_eq!(parse(&disk).unwrap()["vault"], SPACE);
        assert_ne!(
            parse(&disk).unwrap()["salt"],
            parse(fixture).unwrap()["salt"]
        );
        assert_eq!(Store::open(&dest, None).err(), Some(LOCKED));
        let moved = Store::open(&dest, Some(PASSWORD)).unwrap();
        assert_eq!(
            moved.store.note("compat-note").unwrap()["sealed"],
            original.store.note("compat-note").unwrap()["sealed"]
        );
        assert_eq!(
            moved
                .store
                .unlock("compat-note", "document-fixture-only")
                .unwrap()
                .title(),
            "Release 0.47"
        );
        let local = Store::open(&path, Some(PASSWORD)).unwrap();
        assert!(local.store.note("compat-note").is_err());
        let link = &local.store.original.document["spaces"][original.store.active().unwrap()];
        assert_eq!(link["encrypted"], true);
        assert!(link.get("notes").is_none());
    }

    #[test]
    fn occupied_changed_and_late_cancel_leave_no_broken_reference_or_missing_source() {
        let home = tempdir().unwrap();
        let target = tempdir().unwrap();
        let mut profile = Profile::load_in(home.path()).unwrap();
        let original = Store::create_personal(profile.personal()).unwrap();
        let layout = Layout::capture(&original.file.maps);
        let before = fs::read(profile.personal()).unwrap();
        let keep = target.path().join("keep.txt");
        fs::write(&keep, "mine").unwrap();
        assert_eq!(
            original
                .store
                .move_inline(&mut profile, &layout, target.path(), None, &|| false)
                .err(),
            Some(OCCUPIED)
        );
        assert_eq!(fs::read(&keep).unwrap(), b"mine");
        fs::remove_file(keep).unwrap();
        let cancel = || target.path().join(MAIN).exists();
        assert_eq!(
            original
                .store
                .move_inline(&mut profile, &layout, target.path(), None, &cancel)
                .err(),
            Some(CANCELLED)
        );
        assert_eq!(target.path().read_dir().unwrap().count(), 0);
        assert_eq!(fs::read(profile.personal()).unwrap(), before);
        assert!(Profile::load_in(home.path()).unwrap().external().is_empty());
        fs::write(profile.personal(), b"concurrent edit").unwrap();
        assert_eq!(
            original
                .store
                .move_inline(&mut profile, &layout, target.path(), None, &|| false)
                .err(),
            Some(CHANGED)
        );
        assert_eq!(fs::read(profile.personal()).unwrap(), b"concurrent edit");
        assert_eq!(target.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn interrupted_extraction_recovers_only_a_committed_library() {
        for committed in [false, true] {
            let home = tempdir().unwrap();
            let target = tempdir().unwrap();
            let mut profile = Profile::load_in(home.path()).unwrap();
            Store::create_personal(profile.personal()).unwrap();
            let dest = profile
                .checked_destination(&target.path().join(MAIN))
                .unwrap();
            let replacement =
                br#"{"version":3,"active":"other","spaces":{"other":{"areas":[],"notes":[]}}}"#;
            let lease = profile
                .prepare_extraction(&dest, false, Sha256::digest(replacement).into())
                .unwrap();
            Store::create_workspace(&dest, "New", None).unwrap();
            if committed {
                fs::write(profile.personal(), replacement).unwrap();
            }
            drop(lease);
            let restored = Profile::load_in(home.path()).unwrap();
            assert_eq!(restored.external().len(), usize::from(committed));
            assert_eq!(
                restored.startup(),
                if committed {
                    dest
                } else {
                    profile.personal().to_owned()
                }
            );
        }
    }
}
