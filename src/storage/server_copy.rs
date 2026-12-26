//! Prepare a standalone copy without exporting other spaces, registry data or plugins.
use super::*;

mod retention;

impl Store {
    pub(crate) fn server_head(&self) -> Option<&str> {
        self.marker.as_ref()?["head"]
            .as_str()
            .filter(|h| !h.is_empty())
    }
    pub fn server_version(&self) -> [u8; 32] {
        self.digest
    }
    pub(crate) fn server_lineage(&self) -> Option<&str> {
        self.lineage()
    }

    pub(crate) fn project_copy(&self, path: &Path, layout: &Layout) -> Result<OpenFile> {
        self.copy_with_key(path, layout, self.key.clone())
    }

    fn copy_with_key(
        &self,
        path: &Path,
        layout: &Layout,
        key: Option<Arc<Key>>,
    ) -> Result<OpenFile> {
        self.ensure_current()?;
        let mut doc = parse(self.materialize(layout, true, None)?.as_bytes())?;
        let mut space = match self.active() {
            Some(id) => doc["spaces"][id].take(),
            None => doc,
        };
        if self.library() && space["name"].as_str().is_none_or(|n| n.trim().is_empty()) {
            space["name"] = json!(self.current_space().name);
        }
        space[MARKER] = json!({"lineage":protection::fresh_lineage()?});
        Self::publish_copy(path, key, space, None, || Ok(()))
    }

    /// The main file is the only commit point for a standalone copy.
    /// A restored copy links its new name to the re-keyed historical tip.
    pub(super) fn publish_copy(
        path: &Path,
        key: Option<Arc<Key>>,
        mut space: Value,
        parent: Option<String>,
        before_commit: impl FnOnce() -> Result<()>,
    ) -> Result<OpenFile> {
        use protection::payload as serialize;
        let root = history_write::Snapshot::from_payload(
            &serialize(&space)?,
            key.as_deref(),
            parent.map(|id| vec![id]),
        )?;
        space[MARKER]["head"] = json!(root.head);
        if !root.parents.is_empty() {
            space[MARKER]["parents"] = json!(root.parents);
        }
        let raw = serialize(&space)?;
        let (disk, scope) = if let Some(key) = &key {
            (
                Zeroizing::new(key.seal(SPACE, "", raw.as_bytes())?),
                Some(SPACE),
            )
        } else {
            (
                serialize(&json!({"format":SPACE, "version":1,"space":space}))?,
                None,
            )
        };
        let payload = if scope.is_some() { &raw } else { &disk };
        root.publish(path, key.as_deref())?;
        before_commit()?;
        atomic_file::write(path, disk.as_bytes(), None)?;
        Self::project(
            path.to_owned(),
            disk.as_bytes(),
            payload.as_bytes(),
            scope,
            key,
        )
    }
    /// Extract only the active space, never publishing an unencrypted working
    /// directory. A crash before library removal always leaves the original
    /// in place. A crash afterwards leaves the verified folder registered.
    pub fn protect_inline(
        &self,
        profile: &mut crate::profile::Profile,
        layout: &Layout,
        password: &str,
    ) -> Result<OpenFile> {
        let id = self.active().ok_or(BAD)?;
        if self.path() != profile.personal() || self.changed(layout) || self.recovered() {
            return Err("Сначала сохраните пространство в личной библиотеке");
        }
        self.check_protection_recovery()?;
        self.ensure_current()?;
        let key = Arc::new(Key::new(password)?);
        let dir = profile.personal().parent().ok_or(BAD)?;
        let _root = legacy_history::Directory::root(dir)?;
        let folder = tempfile::Builder::new()
            .prefix("space-")
            .tempdir_in(dir)
            .map_err(|_| "Не удалось создать защищённую папку")?;
        let path = profile.checked_destination(&folder.path().join("Videron.space"))?;
        let staged = self.copy_with_key(&path, layout, Some(key))?;
        let mut verified = Self::open(&path, Some(password))?;
        if staged.store.digest != verified.store.digest
            || !verified.store.shared_folder()
            || verified.store.current_space().notes != self.current_space().notes
        {
            return Err(BAD);
        }
        drop(staged);
        self.check_protection_recovery()?;
        self.ensure_current()?;
        profile.activate(&path, true)?;
        // From here on another process can already have opened the new
        // directory. Never remove it even if the source changed meanwhile.
        let _ = folder.keep();
        let other = match self
            .check_protection_recovery()
            .and_then(|_| self.delete_space(id))
        {
            Ok(other) => other,
            Err(_) => {
                let _ = profile.activate(self.path(), self.encrypted());
                return Err(
                    "Защищённая копия создана. Исходное пространство осталось в библиотеке. Проверьте обе версии.",
                );
            }
        };
        profile.forget_camera_project(self.path(), id);
        verified.store.recovery_warning = other.store.recovery_warning();
        Ok(verified)
    }

    pub(crate) fn server_protection(disk: &[u8]) -> Result<bool> {
        let bytes = disk.strip_prefix(b"\xef\xbb\xbf").unwrap_or(disk);
        match scope_of(bytes)?.as_deref() {
            Some(SPACE) => {
                Envelope::parse(bytes, SPACE)?;
                Ok(true)
            }
            None => Ok(false),
            _ => Err(BAD),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn inline_protection_stops_for_an_unresolved_recovery_record() {
        let home = tempfile::tempdir().unwrap();
        let mut profile = crate::profile::Profile::load_in(home.path()).unwrap();
        let lib = Store::create_personal(profile.personal()).unwrap();
        let layout = Layout::capture(&lib.file.maps);
        let before = fs::read(profile.personal()).unwrap();
        let journal = crate::recovery_file::Journal::new(profile.personal()).unwrap();
        let token = journal.put([9; 32], b"unsaved", None).unwrap();
        journal.preserve(token).unwrap();
        assert!(
            lib.store
                .protect_inline(&mut profile, &layout, "correct fixture password")
                .is_err()
        );
        assert_eq!(profile.active(), profile.personal());
        assert_eq!(fs::read(profile.personal()).unwrap(), before);
    }

    #[test]
    fn inline_protection_registers_before_removing_only_the_active_space() {
        let home = tempfile::tempdir().unwrap();
        let mut profile = crate::profile::Profile::load_in(home.path()).unwrap();
        let lib = Store::create_personal(profile.personal()).unwrap();
        let other = lib
            .store
            .create_note("Keep sibling", "left", None, 0., 0.)
            .unwrap();
        let next = other.store.create_space("Project to protect").unwrap();
        let source = next
            .store
            .create_note("Only here", "secret body", None, 0., 0.)
            .unwrap();
        let layout = Layout::capture(&source.file.maps);
        let before = fs::read(profile.personal()).unwrap();
        assert!(
            source
                .store
                .protect_inline(&mut profile, &layout, "bad")
                .is_err()
        );
        assert_eq!(fs::read(profile.personal()).unwrap(), before);
        let next = source
            .store
            .protect_inline(&mut profile, &layout, "correct fixture password")
            .unwrap();
        assert_eq!(next.store.current_space().name, "Project to protect");
        let profile = crate::profile::Profile::load_in(home.path()).unwrap();
        assert_eq!(next.store.path(), profile.active());
        assert!(profile.was_encrypted(profile.active()));
        assert!(Store::open(profile.active(), None).is_err());
        let again = Store::open(profile.active(), Some("correct fixture password")).unwrap();
        assert_eq!(again.file.maps[0].scene.nodes[0].title, "Only here");
        assert_eq!(again.store.current_space().notes, 1);
        let old = Store::open(profile.personal(), None).unwrap();
        assert_eq!(old.store.catalog().len(), 1);
        assert_eq!(old.file.maps[0].scene.nodes[0].title, "Keep sibling");
        assert!(
            !fs::read_to_string(profile.personal())
                .unwrap()
                .contains("secret body")
        );
    }
    #[test]
    fn encrypted_library_exports_one_space_and_keeps_history_protected() {
        let local = tempfile::tempdir().unwrap();
        let working = tempfile::tempdir().unwrap();
        let original = local.path().join("library.json");
        let target = working.path().join("Videron.space");
        let password = Some("fixture-library-password");
        let title = "Publish just this encrypted note";
        let library = Store::create_personal(&original).unwrap();
        let other = library.store.create_space("Local only").unwrap();
        let other = other
            .store
            .create_note("Private project", "", None, 2., 3.)
            .unwrap();
        let active = other.store.switch("personal").unwrap();
        let active = active
            .store
            .create_note(title, "Text", None, 1., 1.)
            .unwrap();
        let locked = active
            .store
            .change_library_password(None, password, &Layout::capture(&active.file.maps))
            .unwrap();
        let before = fs::read(&original).unwrap();
        let copy = locked
            .store
            .project_copy(&target, &Layout::capture(&locked.file.maps))
            .unwrap();
        assert_eq!(fs::read(&original).unwrap(), before);
        assert!(copy.store.encrypted());
        let files = copy.store.server_files().unwrap();
        let hidden = |bytes: &[u8]| !bytes.windows(title.len()).any(|s| s == title.as_bytes());
        assert!(hidden(&files.main().unwrap()));
        let records = files.list().unwrap();
        assert!(records.len() >= 2);
        for path in records {
            assert!(hidden(&files.read(&path).unwrap()));
        }
        drop(copy);
        assert!(Store::open(&target, None).is_err());
        let reopened = Store::open(&target, password).unwrap();
        assert!(reopened.store.shared_folder());
        assert!(!reopened.store.library());
        assert_eq!(reopened.store.current_space().notes, 1);
        assert_eq!(reopened.file.maps[0].scene.nodes[0].title, title);
    }
}
