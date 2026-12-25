//! Per-editor history lives only in this process. A parked history must not
//! keep its editor, the unlocked file or any key alive.
use super::*;
use serde::{Serialize, de::DeserializeOwned};
use std::hash::{Hash, Hasher};
use std::sync::{
    Weak,
    atomic::{AtomicBool, Ordering},
};

/// All background-save clones share the same access. Only the result of a
/// successful in-place switch may rewrap the predecessor's editor buffers.
#[derive(Clone, Default)]
pub(super) struct Access {
    retired: Arc<AtomicBool>,
    predecessor: Option<Weak<AtomicBool>>,
}

impl Access {
    pub(super) fn protected_from(&mut self, source: &Store) {
        source.undo.retired.store(true, Ordering::Release);
        self.predecessor = Some(Arc::downgrade(&source.undo.retired));
    }
}

#[derive(Clone, Debug)]
pub struct UndoSpace {
    canonical: PathBuf,
    opened_as: PathBuf,
    active: Option<String>,
    lineage: Option<String>,
}

impl UndoSpace {
    fn identity(&self) -> (&Path, Option<&str>, Option<&str>) {
        (
            &self.canonical,
            self.active.as_deref(),
            self.lineage.as_deref(),
        )
    }

    /// The file may already be unavailable when the user detaches it.
    pub fn for_file(&self, path: &Path) -> bool {
        self.opened_as == path || self.canonical == path
    }

    pub fn same_library_space(&self, other: &Self, id: &str) -> bool {
        other.active.is_some()
            && self.canonical == other.canonical
            && self.active.as_deref() == Some(id)
    }
}

// Aliases of the same file share one history. The supplied path is only
// retained for offline removal and must not participate in lookup.
impl PartialEq for UndoSpace {
    fn eq(&self, other: &Self) -> bool {
        self.identity() == other.identity()
    }
}
impl Eq for UndoSpace {}
impl Hash for UndoSpace {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.identity().hash(state);
    }
}

// Text and quick notes share the rich-text UI, but cannot apply one
// another's block history if a different client changes a note's type.
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
enum EditorKind {
    Text,
    Quick,
    Canvas,
    Data,
}

impl EditorKind {
    fn of(note: &Value) -> Self {
        match note["type"].as_str() {
            Some("quick") => Self::Quick,
            Some("canvas") => Self::Canvas,
            Some("data") => Self::Data,
            _ => Self::Text,
        }
    }
}

pub struct UndoBuffer {
    space: UndoSpace,
    id: String,
    encrypted_file: bool,
    private: bool,
    kind: EditorKind,
    // A note sealed before the folder was protected keeps its original
    // authenticated context inside the new folder protection boundary.
    inner_context: Option<String>,
    payload: Zeroizing<Vec<u8>>,
}

impl UndoBuffer {
    /// A locked note does not expose its type. Verify that too once it opens.
    pub fn matches(&self, store: &Store, id: &str) -> bool {
        self.id == id
            && store
                .identity()
                .is_ok_and(|path| self.space.identity() == (path, store.active(), store.lineage()))
            && self.encrypted_file == store.encrypted()
            && if self.private {
                store.protected(id)
            } else {
                store
                    .editor_note(id)
                    .or_else(|| store.data_note(id))
                    .is_some_and(|n| EditorKind::of(n) == self.kind)
            }
    }

    fn context(&self) -> Option<String> {
        // Serialize a tuple to avoid ambiguity in user-supplied path and ID
        // components. Use the original OS bytes, including non-UTF-8 paths.
        serde_json::to_string(&(
            self.space.canonical.as_os_str().as_encoded_bytes(),
            &self.space.active,
            &self.space.lineage,
            &self.id,
            self.encrypted_file,
            self.private,
            self.kind,
        ))
        .ok()
    }

    fn seal(&mut self, key: &Key) -> Option<()> {
        let sealed = key
            .seal(vault::EDITOR_HISTORY, &self.context()?, &self.payload)
            .ok()?;
        self.payload = Zeroizing::new(sealed.into_bytes());
        Some(())
    }
}

impl Store {
    pub fn undo_space(&self) -> Option<UndoSpace> {
        Some(UndoSpace {
            canonical: self.identity().ok()?.to_owned(),
            opened_as: self.path.clone(),
            active: self.active().map(str::to_owned),
            lineage: self.lineage().map(str::to_owned),
        })
    }

    // Only a public note in a plaintext workspace can have no history key.
    // In particular a workspace key cannot stand in for a private note key.
    fn undo_key<'a>(
        &'a self,
        id: &str,
        private: Option<&'a PrivateNote>,
        canvas: bool,
    ) -> Result<(Option<&'a Key>, EditorKind)> {
        if self.undo.retired.load(Ordering::Acquire) {
            return Err(LOCKED);
        }
        let (record, key) = if let Some(note) = private {
            let sealed = self.note(id)?["sealed"].as_str().ok_or(BAD_NOTE)?;
            if !note.access.matches(self, id, sealed) {
                return Err(BAD_NOTE);
            }
            (
                note.editor_note().or_else(|| note.data_note()),
                Some(note.access.key.as_ref()),
            )
        } else {
            (
                self.editor_note(id).or_else(|| self.data_note(id)),
                self.key.as_deref(),
            )
        };
        let kind = EditorKind::of(record.ok_or(BAD_NOTE)?);
        if (kind == EditorKind::Canvas) != canvas {
            return Err(BAD_NOTE);
        }
        Ok((key, kind))
    }

    pub fn pack_undo<T: Serialize>(
        &self,
        id: &str,
        private: Option<&PrivateNote>,
        canvas: bool,
        value: &T,
    ) -> Option<UndoBuffer> {
        let (key, kind) = self.undo_key(id, private, canvas).ok()?;
        let mut buffer = UndoBuffer {
            space: self.undo_space()?,
            id: id.to_owned(),
            encrypted_file: self.encrypted(),
            private: private.is_some(),
            kind,
            inner_context: None,
            payload: Zeroizing::new(Vec::new()),
        };
        serde_json::to_writer(&mut *buffer.payload, value).ok()?;
        if let Some(key) = key {
            buffer.seal(key)?;
        }
        // A commit can race serialization on another clone.
        (!self.undo.retired.load(Ordering::Acquire)).then_some(buffer)
    }

    /// Rewrap without opening a locked note or retaining either key. A mere
    /// change of lineage at the same path does not authorize a transfer.
    pub fn protect_undo(&self, source: &Store, mut buffer: UndoBuffer) -> Option<UndoBuffer> {
        let predecessor = self.undo.predecessor.as_ref()?.upgrade()?;
        if !Arc::ptr_eq(&predecessor, &source.undo.retired)
            || source.encrypted()
            || source.library()
            || !self.shared_folder()
            || self.identity().ok()? != source.identity().ok()?
            || self.lineage() == source.lineage()
            || !buffer.matches(source, &buffer.id)
        {
            return None;
        }
        if buffer.private {
            if source.note(&buffer.id).ok()?["sealed"] != self.note(&buffer.id).ok()?["sealed"] {
                return None;
            }
            buffer.inner_context = Some(buffer.context()?);
        }
        buffer.space = self.undo_space()?;
        buffer.encrypted_file = true;
        if !buffer.matches(self, &buffer.id) {
            return None;
        }
        buffer.seal(self.key.as_deref()?)?;
        Some(buffer)
    }

    pub fn unpack_undo<T: DeserializeOwned>(
        &self,
        id: &str,
        private: Option<&PrivateNote>,
        canvas: bool,
        buffer: UndoBuffer,
    ) -> Option<T> {
        if buffer.private != private.is_some() || !buffer.matches(self, id) {
            return None;
        }
        let (key, kind) = self.undo_key(id, private, canvas).ok()?;
        if buffer.kind != kind {
            return None;
        }
        let plain = if let Some(inner) = &buffer.inner_context {
            let sealed = Envelope::parse(&buffer.payload, vault::EDITOR_HISTORY)
                .ok()?
                .open(self.key.as_deref()?, &buffer.context()?)
                .ok()?;
            Envelope::parse(&sealed, vault::EDITOR_HISTORY)
                .ok()?
                .open(key?, inner)
                .ok()?
        } else if let Some(key) = key {
            Envelope::parse(&buffer.payload, vault::EDITOR_HISTORY)
                .ok()?
                .open(key, &buffer.context()?)
                .ok()?
        } else {
            buffer.payload
        };
        serde_json::from_slice(&plain).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn quick_undo_cannot_be_applied_to_text_with_the_same_id() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        let write = |kind: &str| {
            let data = json!({"areas":[], "notes":[{"id":"q", "type":kind, "body":[]}]});
            fs::write(&path, data.to_string()).unwrap();
            Store::open(&path, None).unwrap().store
        };
        let quick = write("quick");
        let history = || quick.pack_undo("q", None, false, &42).unwrap();
        assert!(quick.pack_undo("q", None, true, &42).is_none());
        assert_eq!(
            quick.unpack_undo::<i32>("q", None, false, history()),
            Some(42)
        );
        let old = history();
        let text = write("text");
        assert!(!old.matches(&text, "q"));
        assert!(text.unpack_undo::<i32>("q", None, false, old).is_none());
        let plain = text.pack_undo("q", None, false, &42).unwrap();
        assert!(!plain.matches(&quick, "q"));
    }

    #[test]
    fn plain_history_is_scoped_to_the_file_and_active_project() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let copy = dir.path().join("copy.json");
        let data = json!({"version":3,"active":"personal","spaces":{
            "personal":{"areas":[],"notes":[{"id":"a"},{"id":"b"}]},
            "other":{"areas":[],"notes":[{"id":"a"}]}
        }});
        fs::write(&path, data.to_string()).unwrap();
        fs::copy(&path, &copy).unwrap();
        let store = Store::open(&path, None).unwrap().store;
        let space = store.undo_space().unwrap();
        let saved = store.pack_undo("a", None, false, &[10, 20]).unwrap();
        assert!(!saved.matches(&store, "b"));
        assert!(store.pack_undo("a", None, true, &42).is_none());
        let mut deleted = store.clone();
        deleted.set_deleted(&["a".into()], true).unwrap();
        assert!(!saved.matches(&deleted, "a"));
        let copied = Store::open(&copy, None).unwrap().store;
        assert!(!saved.matches(&copied, "a"));
        assert!(!space.same_library_space(&copied.undo_space().unwrap(), "personal"));
        let other = store.switch("other").unwrap().store;
        assert!(!saved.matches(&other, "a"));
        let second = other.undo_space().unwrap();
        assert_ne!(space, second);
        assert!(space.same_library_space(&second, "personal"));
        assert!(!space.same_library_space(&second, "other"));
        let back = other.switch("personal").unwrap().store;
        assert_eq!(back.undo_space().unwrap(), space);
        assert_eq!(
            back.unpack_undo::<[i32; 2]>("a", None, false, saved),
            Some([10, 20])
        );
        fs::remove_file(&path).unwrap();
        assert!(space.for_file(&path));
        assert!(space.for_file(store.identity().unwrap()));
        assert!(!space.for_file(&copy));
    }

    #[test]
    fn protected_histories_keep_no_key_and_require_fresh_authorization() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Videron.space");
        let disk = include_bytes!("../fixtures/protected/encrypted/Videron.space");
        fs::write(&path, disk).unwrap();
        let open = || {
            Store::open(&path, Some("workspace-fixture-only"))
                .unwrap()
                .store
        };
        let store = open();
        let mut note = store.unlock("log", "document-fixture-only").unwrap();
        let file_key = Arc::downgrade(store.key.as_ref().unwrap());
        let note_key = Arc::downgrade(&note.access.key);
        let history = json!({"undo":["sensitive draft"], "redo":["other"]});
        let canvas = store.pack_undo("scheme", None, true, &history).unwrap();
        let saved = store
            .pack_undo("log", Some(&note), false, &history)
            .unwrap();
        assert!(store.pack_undo("log", None, false, &history).is_none());
        assert!(
            store
                .pack_undo("scheme", Some(&note), true, &history)
                .is_none()
        );
        assert!(
            store
                .pack_undo("log", Some(&note), true, &history)
                .is_none()
        );
        for buffer in [&canvas, &saved] {
            assert!(!String::from_utf8_lossy(&buffer.payload).contains("sensitive draft"));
            assert!(Envelope::parse(&buffer.payload, vault::RECOVERY).is_err());
        }
        let sealed = Envelope::parse(&saved.payload, vault::EDITOR_HISTORY).unwrap();
        assert!(
            sealed
                .open(store.key.as_ref().unwrap(), &saved.context().unwrap())
                .is_err()
        );
        let mut changed = store.clone();
        let stale = note.clone();
        changed.rename("log", Some(&mut note), "Updated").unwrap();
        assert!(
            changed
                .pack_undo("log", Some(&stale), false, &history)
                .is_none()
        );
        assert!(
            changed
                .pack_undo("log", Some(&note), false, &history)
                .is_some()
        );
        drop((changed, store, note, stale));
        assert!(file_key.upgrade().is_none() && note_key.upgrade().is_none());
        let reopened = open();
        assert!(saved.matches(&reopened, "log"));
        assert_eq!(
            reopened.unpack_undo::<Value>("scheme", None, true, canvas),
            Some(history.clone())
        );
        let renewed = reopened.unlock("log", "document-fixture-only").unwrap();
        assert_eq!(
            reopened.unpack_undo::<Value>("log", Some(&renewed), false, saved),
            Some(history)
        );
        assert_eq!(fs::read(&path).unwrap().as_slice(), &disk[..]);
    }

    #[test]
    fn folder_protection_rewraps_history_and_retires_plaintext_handles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Videron.space");
        let mut fixture: Value =
            serde_json::from_str(include_str!("../fixtures/protected/open/Videron.space")).unwrap();
        fixture["space"]
            .as_object_mut()
            .unwrap()
            .shift_remove(MARKER);
        fs::write(&path, fixture.to_string()).unwrap();

        let source = Store::open(&path, None).unwrap().store;
        let stale = source.clone();
        let unrelated = Store::open(&path, None).unwrap().store;
        let note = source.unlock("log", "document-fixture-only").unwrap();
        let note_key = Arc::downgrade(&note.access.key);
        let history = json!({"undo":["sensitive draft"],"redo":["recovered"]});
        let canvas = || source.pack_undo("scheme", None, true, &history).unwrap();
        let locked = || {
            source
                .pack_undo("log", Some(&note), false, &history)
                .unwrap()
        };
        let public = canvas();
        let other = canvas();
        let private = locked();
        let no_note = locked();
        let old_note = locked();
        let original_context = private.context().unwrap();
        let staged = source.prepare_protection("folder-password").unwrap();
        // A preflight is reversible. It may neither consume nor revoke a stack.
        let still_plain = canvas();
        assert!(staged.staged().protect_undo(&source, canvas()).is_none());
        let protected = staged.commit(dir.path()).unwrap().0.store;
        let file_key = Arc::downgrade(protected.key.as_ref().unwrap());
        assert!(stale.pack_undo("scheme", None, true, &history).is_none());
        assert!(
            stale
                .unpack_undo::<Value>("scheme", None, true, still_plain)
                .is_none()
        );
        assert!(protected.protect_undo(&unrelated, other).is_none());

        let public = protected.protect_undo(&source, public).unwrap();
        let private = protected.protect_undo(&source, private).unwrap();
        for saved in [&public, &private] {
            assert!(!saved.matches(&source, &saved.id));
            assert!(saved.matches(&protected, &saved.id));
            assert!(!String::from_utf8_lossy(&saved.payload).contains("sensitive draft"));
        }
        let inner = Envelope::parse(&private.payload, vault::EDITOR_HISTORY)
            .unwrap()
            .open(protected.key.as_ref().unwrap(), &private.context().unwrap())
            .unwrap();
        assert!(!String::from_utf8_lossy(&inner).contains("sensitive draft"));
        let sealed = Envelope::parse(&inner, vault::EDITOR_HISTORY).unwrap();
        assert!(sealed.open(&note.access.key, &original_context).is_ok());
        assert!(
            sealed
                .open(protected.key.as_ref().unwrap(), &original_context)
                .is_err()
        );
        let no_note = protected.protect_undo(&source, no_note).unwrap();
        let old_note = protected.protect_undo(&source, old_note).unwrap();
        assert!(
            protected
                .unpack_undo::<Value>("log", None, false, no_note)
                .is_none()
        );
        assert!(
            protected
                .unpack_undo::<Value>("log", Some(&note), false, old_note)
                .is_none()
        );
        drop((source, stale, unrelated, note, protected));
        assert!(file_key.upgrade().is_none() && note_key.upgrade().is_none());

        let alias = dir.path().join(".").join("Videron.space");
        let reopened = Store::open(&alias, Some("folder-password")).unwrap().store;
        assert_eq!(
            reopened.unpack_undo::<Value>("scheme", None, true, public),
            Some(history.clone())
        );
        let renewed = reopened.unlock("log", "document-fixture-only").unwrap();
        assert_eq!(
            reopened.unpack_undo::<Value>("log", Some(&renewed), false, private),
            Some(history)
        );
    }

    #[cfg(any(unix, windows))]
    struct FolderAlias(PathBuf);

    #[cfg(any(unix, windows))]
    impl FolderAlias {
        fn create(path: PathBuf, target: &Path) -> Self {
            #[cfg(unix)]
            std::os::unix::fs::symlink(target, &path).unwrap();
            #[cfg(windows)]
            if let Err(error) = std::os::windows::fs::symlink_dir(target, &path) {
                use std::os::windows::process::CommandExt;
                // A junction works without the directory symlink privilege.
                let status = std::process::Command::new("powershell.exe")
                    .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                    .args(["-NoProfile", "-NonInteractive", "-Command"])
                    .arg(
                        "New-Item -ItemType Junction -Path $env:VIDERON_TEST_LINK \
                          -Target $env:VIDERON_TEST_TARGET -ErrorAction Stop | Out-Null",
                    )
                    .env("VIDERON_TEST_LINK", &path)
                    .env("VIDERON_TEST_TARGET", target)
                    .status()
                    .unwrap();
                assert!(
                    status.success(),
                    "symlink failed ({error}), junction failed ({status})"
                );
            }
            Self(path)
        }
    }

    #[cfg(any(unix, windows))]
    impl Drop for FolderAlias {
        fn drop(&mut self) {
            #[cfg(unix)]
            let _ = fs::remove_file(&self.0);
            #[cfg(windows)]
            let _ = fs::remove_dir(&self.0);
        }
    }

    // HIS-045. A link is not an approved picker path. Only the known local
    // target of this fixture may be used for the two editor sessions.
    #[cfg(any(unix, windows))]
    #[test]
    fn folder_alias_preserves_verified_history_and_rejects_late_plaintext_saves() {
        use crate::profile::Profile;

        const PASSWORD: &str = "folder-alias-password";
        let dir = tempfile::tempdir().unwrap();
        let profile_dir = dir.path().join("profile");
        let mut profile = Profile::load_in(&profile_dir).unwrap();
        let folder = dir.path().join("real folder");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("Videron.space");
        let data = json!({"name":"workspace", "areas":[], "notes":[
            {"id":"old","type":"text","title":"original","body":[]}
        ]});
        fs::write(&path, data.to_string()).unwrap();
        let direct = profile.checked_file(&path).unwrap();
        let initial = Store::open(&direct, None).unwrap();
        let layout = Layout::capture(&initial.file.maps);
        let FolderPlan::Ready(plan) = initial.store.start_history(&layout).unwrap() else {
            panic!("expected a new folder history");
        };
        let opened = plan.commit().unwrap();
        let layout = Layout::capture(&opened.file.maps);
        let source = opened.store;
        drop(initial);
        profile.activate(&direct, false).unwrap();

        let link = FolderAlias::create(dir.path().join("folder alias"), &folder);
        let alias = link.0.join("Videron.space");
        assert_ne!(path, alias);
        assert!(profile.checked_file(&alias).is_err());
        assert!(Store::open(&alias, None).is_err());
        let verified_target = |profile: &Profile| {
            let target = alias.canonicalize().unwrap();
            assert_eq!(target, direct.canonicalize().unwrap());
            profile.checked_file(&target).unwrap()
        };
        let via_target = Store::open(&verified_target(&profile), None).unwrap().store;
        assert_eq!(
            via_target.undo_space().unwrap(),
            source.undo_space().unwrap()
        );
        let history = json!({"undo":["undo edit"],"redo":[]});
        let park = || via_target.pack_undo("old", None, false, &history).unwrap();
        let parked = [park(), park()];
        let plain = park();
        drop(via_target);

        let mut delayed = source.clone();
        delayed.rename("old", None, "late plaintext edit").unwrap();
        assert!(delayed.changed(&layout));
        assert!(plain.matches(&delayed, "old"));
        let (file, pending) = source
            .prepare_protection(PASSWORD)
            .unwrap()
            .commit(&profile_dir)
            .unwrap();
        assert!(!pending && file.store.encrypted());
        let protected = parked.map(|buffer| file.store.protect_undo(&source, buffer).unwrap());
        for buffer in &protected {
            assert!(!String::from_utf8_lossy(&buffer.payload).contains("undo edit"));
        }
        profile.activate(&direct, true).unwrap();
        let sealed = fs::read(&direct).unwrap();
        drop((file, source, profile));

        assert!(
            delayed
                .unpack_undo::<Value>("old", None, false, plain)
                .is_none()
        );
        assert!(delayed.pack_undo("old", None, false, &history).is_none());
        assert_eq!(
            delayed.checkpoint(&layout).err(),
            Some(legacy_history::CHANGED)
        );
        assert_eq!(delayed.save(&layout).err(), Some(legacy_history::CHANGED));
        drop(delayed);
        assert_eq!(fs::read(&direct).unwrap(), sealed);
        assert!(
            !crate::recovery_file::Journal::new(&direct)
                .unwrap()
                .exists()
                .unwrap()
        );

        let profile = Profile::load_in(&profile_dir).unwrap();
        assert!(profile.checked_file(&alias).is_err());
        assert!(Store::open(&alias, Some(PASSWORD)).is_err());
        let paths = [verified_target(&profile), profile.resolve(&direct).unwrap()];
        for (path, buffer) in paths.into_iter().zip(protected) {
            assert!(profile.was_encrypted(&path));
            assert_eq!(Store::open(&path, None).err(), Some(LOCKED));
            let reopened = Store::open(&path, Some(PASSWORD)).unwrap().store;
            assert!(!reopened.recovered());
            assert_eq!(reopened.note("old").unwrap()["title"], "original");
            assert_eq!(
                reopened.unpack_undo::<Value>("old", None, false, buffer),
                Some(history.clone())
            );
        }
        drop(link);
        assert!(!alias.try_exists().unwrap());
        assert_eq!(fs::read(&direct).unwrap(), sealed);
    }

    #[test]
    fn changed_protection_lineage_and_mismatched_editor_context_discard_stacks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Videron.space");
        fs::write(&path, r#"{"areas":[],"notes":[{"id":"a"},{"id":"b"}]}"#).unwrap();
        let mut store = Store::open(&path, None).unwrap().store;
        let plain = store.pack_undo("a", None, false, &42).unwrap();
        store.marker = Some(json!({"lineage":"replacement"}));
        assert!(!plain.matches(&store, "a"));
        store.marker = None;
        store.key = Some(Arc::new(Key::from_device(&[5; 48]).unwrap()));
        assert!(!plain.matches(&store, "a"));
        let mut sealed = store.pack_undo("a", None, false, &42).unwrap();
        // Substituting a snapshot under a different editor with the same
        // workspace key must still fail authentication.
        sealed.id = "b".into();
        assert!(store.unpack_undo::<i32>("b", None, false, sealed).is_none());
    }
}
