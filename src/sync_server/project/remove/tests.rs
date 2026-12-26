use super::*;
use std::{cell::RefCell, fs};
use tempfile::TempDir;
use working::HISTORY;

thread_local! {
    static AT_DETACH: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
}
pub(super) fn after_detach() {
    if let Some(run) = AT_DETACH.take() {
        run();
    }
}

struct Case {
    _tmp: TempDir,
    dir: PathBuf,
    copy: PathBuf,
    profile: Profile,
    store: Store,
    link: Link,
}

impl Case {
    fn new(password: Option<&str>, edits: bool) -> Self {
        let tmp = tempfile::Builder::new()
            .prefix("vd-remove-test-")
            .tempdir()
            .unwrap();
        let dir = tmp.path().join("config");
        let mut profile = Profile::load_in(&dir).unwrap();
        let copy = tmp.path().join("папка с данными");
        fs::create_dir(&copy).unwrap();
        let path = profile.checked_destination(&copy.join(MAIN)).unwrap();
        let mut store = Store::create_workspace(&path, "Workspace", password)
            .unwrap()
            .store;
        if edits {
            store = store.create_note("A", "B", None, 0., 0.).unwrap().store;
        }
        let link = Link {
            path: path.clone(),
            origin: "https://example.invalid".into(),
            pin: "a".repeat(64),
            project: "b".repeat(64),
            lineage: store.server_lineage().unwrap().into(),
            encrypted: store.encrypted(),
            paused: true,
            pending: false,
            protected_lineage: None,
        };
        profile.activate(&path, store.encrypted()).unwrap();
        let personal = profile.personal().to_owned();
        Store::create_personal(&personal).unwrap();
        profile.activate(&personal, false).unwrap();
        Self {
            _tmp: tmp,
            dir,
            copy,
            profile,
            store,
            link,
        }
    }
    fn bound(&self) {
        self.link.register(&self.dir, None).unwrap();
    }
    fn run(&mut self, bound: bool) -> Result<()> {
        remove_local(&mut self.profile, &self.store, bound.then_some(&self.link))
    }
    fn still_here(&self) {
        self.store.server_files().unwrap().current().unwrap();
        let disk = Profile::load_in(&self.dir).unwrap();
        assert_eq!(disk.external(), &[self.store.path().to_owned()]);
        assert_eq!(disk.external(), self.profile.external());
        assert_eq!(disk.startup(), self.profile.personal());
    }
}

#[test]
fn shallow_copy_removal_checks_the_exact_window_before_deleting_it() {
    let mut c = Case::new(None, true);
    c.bound();
    let reopened = Store::open(c.store.path(), None).unwrap();
    let list = reopened.history.unwrap().unwrap().list().unwrap();
    let cut = working::retire_root(&c.store, &list.revisions.last().unwrap().id);
    let graph = c.copy.join(HISTORY).join(&cut.lineage);
    let receipt = graph.join(crate::legacy_history::window::NAME);
    let bytes = fs::read(&receipt).unwrap();
    let changed = receipt.clone();
    AT_DETACH.set(Some(Box::new(move || {
        fs::write(changed, b"changed").unwrap()
    })));
    assert_eq!(c.run(true), Err(Error::Changed));
    c.still_here();
    assert_eq!(fs::read(&receipt).unwrap(), b"changed");
    fs::write(receipt, bytes).unwrap();
    c.run(true).unwrap();
    assert!(!graph.exists());
}

#[test]
fn encrypted_paused_copy_deletes_only_authenticated_records_and_preserves_neighbors() {
    let mut c = Case::new(Some("sample-passphrase"), true);
    let sibling = c.profile.personal().with_file_name("other.space");
    fs::write(&sibling, b"other").unwrap();
    c.profile.activate(&sibling, false).unwrap();
    let other = Link {
        path: c.dir.join(MAIN),
        project: "c".repeat(64),
        ..c.link.clone()
    };
    c.bound();
    other.register(&c.dir, None).unwrap();
    let graph = c.copy.join(HISTORY).join(&c.link.lineage);
    let neighbor = c.copy.join(HISTORY).join("d".repeat(64));
    fs::create_dir(&neighbor).unwrap();
    let keep = [
        c.copy.join("readme.txt"),
        graph.join("foreign"),
        graph.join("objects/cloud-note.txt"),
        neighbor.join("test.json"),
    ];
    for file in &keep {
        fs::write(file, b"keep").unwrap();
    }
    let names = c.store.server_files().unwrap().list().unwrap();
    assert!(names.len() >= 3);
    c.run(true).unwrap();
    assert!(!c.store.path().exists());
    for name in names {
        assert!(!c.copy.join(name).exists());
    }
    for path in keep {
        assert_eq!(fs::read(path).unwrap(), b"keep");
    }
    let disk = Profile::load_in(&c.dir).unwrap();
    assert_eq!(disk.startup(), sibling);
    assert_eq!(disk.external(), &[sibling]);
    assert_eq!(disk.external(), c.profile.external());
    assert_eq!(registry(&c.dir).unwrap().0, vec![other]);
}

#[test]
fn no_server_or_unbound_and_no_history_both_work() {
    for edits in [true, false] {
        let mut c = Case::new(None, edits);
        if edits {
            c.bound();
            c.link.detach(&c.dir).unwrap();
        }
        c.run(false).unwrap();
        assert!(c.copy.is_dir());
        assert!(fs::read_dir(&c.copy).unwrap().next().is_none());
        assert!(Profile::load_in(&c.dir).unwrap().external().is_empty());
        assert!(registry(&c.dir).unwrap().0.is_empty());
    }
}

#[test]
fn refuses_active_unregistered_personal_and_stale_profile() {
    let mut c = Case::new(None, true);
    let home = c.profile.personal().to_owned();
    let library = Store::open(&home, None).unwrap();
    assert_eq!(
        remove_local(&mut c.profile, &library.store, None),
        Err(Error::WrongFolder)
    );
    let stale = c.profile.clone();
    c.profile.activate(c.store.path(), false).unwrap();
    assert_eq!(c.run(false), Err(Error::WrongFolder));
    let current = std::mem::replace(&mut c.profile, stale);
    assert_eq!(c.run(false), Err(Error::Changed));
    c.profile = current;
    c.profile.forget(c.store.path()).unwrap();
    assert_eq!(c.run(false), Err(Error::WrongFolder));
    assert!(home.exists() && c.store.path().exists());
}

#[test]
fn refuses_unreviewed_or_paused_binding_and_busy_or_recoverable_copy() {
    let mut c = Case::new(None, true);
    assert_eq!(c.run(true), Err(Error::Changed));
    c.bound();
    assert_eq!(c.run(false), Err(Error::Changed));
    c.link.paused = false;
    assert_eq!(c.run(true), Err(Error::Changed));
    c.link.paused = true;
    let journal = Journal::new(c.store.path()).unwrap();
    let lease = journal.try_lease().unwrap();
    assert_eq!(c.run(true), Err(Error::Changed));
    drop(lease);
    let token = journal
        .put(c.store.server_version(), b"draft", None)
        .unwrap();
    assert_eq!(c.run(true), Err(Error::Changed));
    assert_eq!(journal.load().unwrap().unwrap().token, token);
    journal.preserve(token).unwrap();
    assert_eq!(c.run(true), Err(Error::Changed));
    c.still_here();
    assert_eq!(registry(&c.dir).unwrap().0, vec![c.link]);
}

#[test]
fn malformed_or_substituted_history_never_authorizes_deletion() {
    let mut c = Case::new(None, true);
    c.bound();
    let files = c.store.server_files().unwrap();
    let foreign = c
        .copy
        .join(HISTORY)
        .join(files.lineage())
        .join("objects")
        .join(format!("{}.json", "0".repeat(64)));
    fs::write(&foreign, b"alien").unwrap();
    assert_eq!(c.run(true), Err(Error::Corrupt));
    assert_eq!(fs::read(&foreign).unwrap(), b"alien");
    c.still_here();
    assert_eq!(registry(&c.dir).unwrap().0, vec![c.link]);
}

#[test]
fn change_after_unbind_restores_registry_without_overwriting_local_changes() {
    let mut c = Case::new(None, true);
    let old = serde_json::to_vec_pretty(&[c.link.clone()]).unwrap();
    fs::write(c.dir.join(FILE), &old).unwrap();
    let path = c.store.path().to_owned();
    let history = c.store.server_files().unwrap().list().unwrap();
    AT_DETACH.set(Some(Box::new(move || {
        fs::write(path, b"replacement").unwrap()
    })));
    assert_eq!(c.run(true), Err(Error::Changed));
    assert_eq!(fs::read(c.dir.join(FILE)).unwrap(), old);
    assert_eq!(fs::read(c.store.path()).unwrap(), b"replacement");
    assert_eq!(
        Profile::load_in(&c.dir).unwrap().external(),
        &[c.store.path().to_owned()]
    );
    assert!(history.iter().all(|rel| c.copy.join(rel).exists()));
}

#[test]
fn redirected_history_does_not_authorize_deleting_files_outside_the_copy() {
    let mut c = Case::new(None, true);
    let real = c.copy.join(HISTORY);
    let outside = c.dir.join("external-history");
    fs::rename(&real, &outside).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &real).unwrap();
    #[cfg(windows)]
    if let Err(err) = std::os::windows::fs::symlink_dir(&outside, &real) {
        if err.raw_os_error() == Some(1314) {
            eprintln!("Windows symlink privilege unavailable");
            return;
        }
        panic!("{err}");
    }
    assert!(c.run(false).is_err());
    c.still_here();
    let graph = outside.join(c.link.lineage);
    assert!(
        fs::read_dir(graph.join("objects"))
            .unwrap()
            .next()
            .is_some()
    );
}

#[test]
fn pending_local_and_server_protection_are_ineligible() {
    let mut c = Case::new(Some("sample-passphrase"), false);
    let hash = Sha256::new()
        .chain_update(b"videron.local-protection.v1\0")
        .chain_update(c.link.lineage.as_bytes())
        .chain_update(
            crate::legacy_history::checked_path(&c.store.path().canonicalize().unwrap())
                .unwrap()
                .as_os_str()
                .as_encoded_bytes(),
        )
        .finalize();
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    let receipt = c.dir.join(format!(".protection-{hex}.pending"));
    fs::write(receipt, b"pending").unwrap();
    assert!(c.store.protection_pending(&c.dir));
    assert_eq!(c.run(false), Err(Error::ProtectionPending));
    c.still_here();

    let mut c = Case::new(None, false);
    c.link.protected_lineage = Some("d".repeat(64));
    c.bound();
    assert_eq!(c.run(true), Err(Error::ProtectionPending));
    c.still_here();
    assert_eq!(registry(&c.dir).unwrap().0, vec![c.link]);
}

#[cfg(windows)]
#[test]
fn busy_history_record_is_reported_as_incomplete_without_resurrecting_binding() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut c = Case::new(None, true);
    c.bound();
    let name = c.store.server_files().unwrap().list().unwrap().remove(0);
    let path = c.copy.join(name);
    let before = fs::read(&path).unwrap();
    let _hold = fs::File::options()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    assert_eq!(c.run(true), Err(Error::Local));
    assert!(!c.store.path().exists());
    assert!(registry(&c.dir).unwrap().0.is_empty());
    assert!(c.profile.external().is_empty());
    assert!(Profile::load_in(&c.dir).unwrap().external().is_empty());
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn interruption_after_detach_leaves_complete_files_and_never_resumes_deletion() {
    const FLAG: &str = "VIDERON_REMOVE_TEST_STAGE";
    if std::env::var_os(FLAG).is_some() {
        let cwd = std::env::current_dir().unwrap();
        assert!(
            cwd.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("vd-remove-test-")
        );
        let dir = cwd.join("config");
        let mut profile = Profile::load_in(&dir).unwrap();
        let link = registry(&dir).unwrap().0.remove(0);
        let path = profile.resolve(link.path()).unwrap();
        assert_eq!(
            path.canonicalize().unwrap(),
            cwd.join("папка с данными")
                .join(MAIN)
                .canonicalize()
                .unwrap()
        );
        let store = Store::open(&path, None).unwrap().store;
        AT_DETACH.set(Some(Box::new(|| std::process::exit(83))));
        remove_local(&mut profile, &store, Some(&link)).unwrap();
        panic!("expected interruption");
    }
    let mut c = Case::new(None, true);
    c.bound();
    let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
    cmd.current_dir(c._tmp.path()).env(FLAG, "1").args([
        "--exact",
        &format!(
            "{}::interruption_after_detach_leaves_complete_files_and_never_resumes_deletion",
            module_path!().split_once("::").unwrap().1
        ),
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    assert_eq!(cmd.status().unwrap().code(), Some(83));
    c.still_here();
    assert!(registry(&c.dir).unwrap().0.is_empty());
    let opened = Store::open(c.store.path(), None).unwrap();
    assert_eq!(opened.store.current_space().notes, 1);
    assert_eq!(
        opened
            .history
            .unwrap()
            .unwrap()
            .list()
            .unwrap()
            .revisions
            .len(),
        2
    );
    assert_eq!(c.run(true), Err(Error::Changed));
    c.run(false).unwrap();
}
