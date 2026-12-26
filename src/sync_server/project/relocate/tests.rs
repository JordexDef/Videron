use super::*;
use std::{cell::RefCell, fs};
use tempfile::TempDir;

thread_local! {
    static AT_SWITCH: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
}

pub(super) fn after_binding() {
    if let Some(run) = AT_SWITCH.take() {
        run();
    }
}

struct Case {
    _base: TempDir,
    dir: PathBuf,
    profile: Profile,
    file: OpenFile,
    target: PathBuf,
}

impl Case {
    fn new(password: Option<&str>) -> Self {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("settings");
        let mut profile = Profile::load_in(&dir).unwrap();
        let old = base.path().join("old");
        let target = base.path().join("новая папка");
        fs::create_dir(&old).unwrap();
        fs::create_dir(&target).unwrap();
        let path = profile.checked_destination(&old.join(MAIN)).unwrap();
        let file = Store::create_workspace(&path, "Offline", password).unwrap();
        profile.activate(&path, password.is_some()).unwrap();
        Self {
            _base: base,
            dir,
            profile,
            file,
            target,
        }
    }

    fn edit(&mut self, title: &str) {
        self.file = self
            .file
            .store
            .create_note(title, "text", None, 0., 0.)
            .unwrap();
    }

    fn link(&self) -> Link {
        Link {
            path: self.file.store.path().to_owned(),
            origin: "https://127.0.0.1:12345".into(),
            pin: "a".repeat(64),
            project: "b".repeat(64),
            lineage: self.file.store.server_lineage().unwrap().into(),
            encrypted: self.file.store.encrypted(),
            paused: false,
            pending: false,
            protected_lineage: None,
        }
    }

    fn run(&mut self, cancel: &Cancel) -> Result<(OpenFile, Option<Link>)> {
        relocate(
            &mut self.profile,
            &self.file.store,
            &Layout::capture(&self.file.file.maps),
            &self.target,
            cancel,
        )
    }

    fn unchanged(&self) {
        let old = self.file.store.path();
        assert_eq!(self.profile.active(), old);
        assert_eq!(Profile::load_in(&self.dir).unwrap().active(), old);
        assert!(fs::read_dir(&self.target).unwrap().next().is_none());
        self.file.store.server_files().unwrap().current().unwrap();
    }
}

#[test]
fn local_before_first_save_preserves_the_slot_and_never_touches_neighboring_files() {
    let mut c = Case::new(None);
    let sibling = c.profile.personal().with_file_name("sibling.json");
    fs::write(&sibling, b"other").unwrap();
    c.profile.activate(&sibling, false).unwrap();
    let source = c.file.store.path().to_owned();
    c.profile.activate(&source, false).unwrap();
    let unrelated = source.with_file_name("readme.txt");
    fs::write(&unrelated, b"private").unwrap();
    let (moved, binding) = c.run(&Cancel::default()).unwrap();
    assert!(binding.is_none() && !c.dir.join(FILE).exists());
    assert!(!c.target.join("readme.txt").exists());
    assert_eq!(fs::read(unrelated).unwrap(), b"private");
    assert_eq!(
        fs::read(&source).unwrap(),
        fs::read(moved.store.path()).unwrap()
    );
    let saved = Profile::load_in(&c.dir).unwrap();
    assert_eq!(saved.external(), &[moved.store.path().to_owned(), sibling]);
    assert_eq!(saved.startup(), moved.store.path());
    assert!(saved.resolve(&source).is_err());
    let next = moved.store.create_note("Here", "", None, 0., 0.).unwrap();
    assert!(
        next.history
            .unwrap()
            .unwrap()
            .list()
            .unwrap()
            .revisions
            .len()
            >= 2
    );
    assert_eq!(
        Store::open(&source, None)
            .unwrap()
            .store
            .current_space()
            .notes,
        0
    );
}

#[test]
fn shallow_encrypted_copy_preserves_the_cut_on_move_and_on_staging() {
    let mut c = Case::new(Some("sample-passphrase"));
    c.edit("First");
    c.edit("Second");
    let old = &c.file.store;
    let list = c
        .file
        .history
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .list()
        .unwrap();
    let cut = working::retire_root(old, &list.revisions.last().unwrap().id);
    let before = working::window_digest(old.path(), &cut.lineage).unwrap();
    assert!(before.is_some());
    let stage = Staged::new(&c.dir, None).unwrap();
    working::copy_history(old.path(), &stage.path(), &c.link(), &Cancel::default()).unwrap();
    assert_eq!(
        working::window_digest(&stage.path(), &cut.lineage).unwrap(),
        before
    );
    let (moved, _) = c.run(&Cancel::default()).unwrap();
    for store in [&c.file.store, &moved.store] {
        assert_eq!(
            working::window_digest(store.path(), &cut.lineage).unwrap(),
            before
        );
    }
    let list = moved.history.unwrap().unwrap().list().unwrap();
    assert_eq!(list.warning, None);
    assert_eq!(list.revisions.len(), 2);
    assert_eq!(list.revisions.last().unwrap().notes, 1);
}

#[test]
fn encrypted_paused_binding_moves_exact_offline_graph_and_session_key() {
    let password = Some("fixture-move-password");
    let mut c = Case::new(password);
    c.edit("Only here");
    c.edit("Unsent");
    let files = c.file.store.server_files().unwrap();
    let mut old = c.link();
    old.paused = true;
    old.register(&c.dir, None).unwrap();
    let cancel = Cancel::default();
    let (moved, link) = c.run(&cancel).unwrap();
    let mut expected = old.clone();
    expected.path = moved.store.path().to_owned();
    assert_eq!(link, Some(expected.clone()));
    assert_eq!(registry(&c.dir).unwrap().0, vec![expected]);
    assert_eq!(old.detach(&c.dir), Err(Error::Changed));
    let copied = moved.store.server_files().unwrap();
    assert_eq!(
        files.main().unwrap().as_slice(),
        copied.main().unwrap().as_slice()
    );
    let names = files.list().unwrap();
    assert_eq!(cancel.progress(), (names.len() * 2, names.len() * 2));
    assert_eq!(names, copied.list().unwrap());
    for name in names {
        assert_eq!(
            files.read(&name).unwrap().as_slice(),
            copied.read(&name).unwrap().as_slice()
        );
    }
    let list = moved.history.unwrap().unwrap().list().unwrap();
    assert_eq!(list.revisions.len(), 3);
    let saved = Profile::load_in(&c.dir).unwrap();
    assert!(saved.was_encrypted(saved.active()));
    assert!(Store::open(saved.active(), None).is_err());
    assert!(
        c.file
            .store
            .access()
            .unwrap()
            .reopen(saved.active())
            .is_err()
    );
    let again = moved
        .store
        .access()
        .unwrap()
        .reopen(saved.active())
        .unwrap();
    assert_eq!(again.store.current_space().notes, 2);
    assert_eq!(
        Store::open(&saved.startup(), password)
            .unwrap()
            .store
            .current_space()
            .notes,
        2
    );
}

#[test]
fn invalid_destinations_stale_catalog_and_unsaved_edits_are_rejected() {
    let mut c = Case::new(None);
    let valid = c.target.clone();
    c.target = valid.join("missing");
    assert_eq!(c.run(&Cancel::default()).err(), Some(Error::WrongFolder));
    assert!(!c.target.exists());
    c.target = c.file.store.path().parent().unwrap().join("nested");
    fs::create_dir(&c.target).unwrap();
    assert_eq!(c.run(&Cancel::default()).err(), Some(Error::WrongFolder));
    c.unchanged();
    c.target = valid;
    let foreign = c.target.join(".hidden");
    fs::write(&foreign, b"keep").unwrap();
    assert_eq!(c.run(&Cancel::default()).err(), Some(Error::NotEmpty));
    assert_eq!(fs::read(&foreign).unwrap(), b"keep");
    fs::remove_file(foreign).unwrap();
    let stale = c.profile.clone();
    let other = c.dir.join("other.space");
    fs::write(&other, b"unrelated").unwrap();
    c.profile.activate(&other, false).unwrap();
    c.profile.activate(c.file.store.path(), false).unwrap();
    let fresh = std::mem::replace(&mut c.profile, stale);
    assert_eq!(c.run(&Cancel::default()).err(), Some(Error::Changed));
    c.unchanged();
    c.profile = fresh;
    c.edit("Saved");
    let id = c.file.file.maps[0].scene.nodes[0].id.clone();
    c.file.store.rename(&id, None, "Pending").unwrap();
    assert_eq!(c.run(&Cancel::default()).err(), Some(Error::Changed));
    c.unchanged();
}

#[test]
fn pending_and_preserved_recovery_are_never_consumed() {
    let mut c = Case::new(None);
    let journal = Journal::new(c.file.store.path()).unwrap();
    let token = journal
        .put(c.file.store.server_version(), b"unsaved", None)
        .unwrap();
    assert_eq!(c.run(&Cancel::default()).err(), Some(Error::Changed));
    assert_eq!(journal.load().unwrap().unwrap().token, token);
    journal.preserve(token).unwrap();
    assert_eq!(c.run(&Cancel::default()).err(), Some(Error::Changed));
    c.unchanged();
}

#[test]
fn missing_object_and_tampered_encrypted_record_stop_before_publication() {
    let mut c = Case::new(Some("fixture-record-password"));
    c.edit("Offline");
    let files = c.file.store.server_files().unwrap();
    let names = files.list().unwrap();
    let object = names
        .iter()
        .find(|name| name.contains("/objects/"))
        .unwrap();
    let path = files.path().parent().unwrap().join(object);
    fs::remove_file(&path).unwrap();
    assert_eq!(c.run(&Cancel::default()).err(), Some(Error::Corrupt));
    c.unchanged();
    let other = names
        .iter()
        .find(|name| name.contains("/objects/") && *name != object)
        .unwrap();
    fs::write(path, &*files.read(other).unwrap()).unwrap();
    assert_eq!(c.run(&Cancel::default()).err(), Some(Error::Corrupt));
    c.unchanged();
}

#[test]
fn cancelled_switch_restores_exact_registry_and_removes_only_its_own_outputs() {
    let mut c = Case::new(None);
    c.edit("Saved");
    let original = serde_json::to_vec_pretty(&[c.link()]).unwrap();
    fs::write(c.dir.join(FILE), &original).unwrap();
    let cancel = Cancel::default();
    let signal = cancel.clone();
    let extra = c.target.join("foreign");
    let file = extra.clone();
    AT_SWITCH.set(Some(Box::new(move || {
        fs::write(&file, b"concurrent").unwrap();
        signal.stop();
    })));
    assert_eq!(c.run(&cancel).err(), Some(Error::Cancelled));
    assert_eq!(fs::read(c.dir.join(FILE)).unwrap(), original);
    assert_eq!(fs::read(&extra).unwrap(), b"concurrent");
    fs::remove_file(extra).unwrap();
    c.unchanged();
}

#[test]
fn stale_relink_never_overwrites_a_new_pause_and_pending_is_ineligible() {
    let mut c = Case::new(None);
    let mut link = c.link();
    link.pending = true;
    link.register(&c.dir, None).unwrap();
    assert_eq!(c.run(&Cancel::default()).err(), Some(Error::Space));
    c.unchanged();
    let ready = c.link();
    ready.register(&c.dir, Some(&link)).unwrap();
    let plan = Binding::plan(&c.dir, &c.file.store, Some(&c.target.join(MAIN))).unwrap();
    ready.pause(&c.dir).unwrap();
    assert_eq!(plan.publish(&c.dir), Err(Error::Changed));
    assert!(registry(&c.dir).unwrap().0[0].paused());
    c.unchanged();
}

#[test]
fn restart_after_process_exit_between_registry_and_catalog_completes_the_switch() {
    const FLAG: &str = "VIDERON_RELOCATE_EXIT_TEST";
    if std::env::var_os(FLAG).is_some() {
        let dir = std::env::current_dir().unwrap();
        assert!(
            dir.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("vd-relocate-")
        );
        let mut profile = Profile::load_in(&dir.join("settings")).unwrap();
        let file = Store::open(profile.active(), None).unwrap();
        AT_SWITCH.set(Some(Box::new(|| std::process::exit(86))));
        let _ = relocate(
            &mut profile,
            &file.store,
            &Layout::capture(&file.file.maps),
            &dir.join("new"),
            &Cancel::default(),
        );
        panic!("expected process interruption");
    }
    let root = tempfile::Builder::new()
        .prefix("vd-relocate-")
        .tempdir()
        .unwrap();
    let dir = root.path().join("settings");
    let old = root.path().join("old");
    let new = root.path().join("new");
    fs::create_dir(&old).unwrap();
    fs::create_dir(&new).unwrap();
    let mut profile = Profile::load_in(&dir).unwrap();
    let source = profile.checked_destination(&old.join(MAIN)).unwrap();
    let target = profile.checked_destination(&new.join(MAIN)).unwrap();
    let file = Store::create_workspace(&source, "Crash test", None).unwrap();
    let edited = file
        .store
        .create_note("Unsent", "old", None, 0., 0.)
        .unwrap();
    profile.activate(&source, false).unwrap();
    let link = Link {
        path: source.clone(),
        origin: "https://127.0.0.1:12345".into(),
        pin: "a".repeat(64),
        project: "b".repeat(64),
        lineage: edited.store.server_lineage().unwrap().into(),
        encrypted: false,
        paused: false,
        pending: false,
        protected_lineage: None,
    };
    link.register(&dir, None).unwrap();
    let binding = Binding::plan(&dir, &edited.store, Some(&target)).unwrap();
    let lease = profile.lock_index().unwrap();
    profile
        .prepare_relocation(&target, false, binding.after.unwrap())
        .unwrap();
    let intent = fs::read(dir.join("workspaces.json")).unwrap();
    assert_eq!(Profile::load_in(&dir).unwrap().active(), source);
    assert_eq!(fs::read(dir.join("workspaces.json")).unwrap(), intent);
    drop(lease);
    // Abandoned before the registry write, so retain the approved source.
    assert_eq!(Profile::load_in(&dir).unwrap().active(), source);
    assert_ne!(fs::read(dir.join("workspaces.json")).unwrap(), intent);
    let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
    cmd.current_dir(root.path()).env(FLAG, "1").args([
        "--exact",
        &format!(
            "{}::restart_after_process_exit_between_registry_and_catalog_completes_the_switch",
            module_path!().split_once("::").unwrap().1
        ),
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    assert_eq!(cmd.status().unwrap().code(), Some(86));
    assert_eq!(Profile::load_in(&dir).unwrap().startup(), target);
    assert_eq!(
        Profile::load_in(&dir).unwrap().external(),
        &[target.clone()]
    );
    let opened = Store::open(&target, None).unwrap();
    assert!(registry(&dir).unwrap().0[0].matches(&opened.store));
    assert_eq!(opened.store.current_space().notes, 1);
    assert_eq!(fs::read(source).unwrap(), fs::read(target).unwrap());
}
