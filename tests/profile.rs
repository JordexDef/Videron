//! Use disposable files exclusively. An external file can outlive its entry.
use std::{
    fs,
    path::{Path, PathBuf},
};
use videron_map::profile::Profile;

fn project(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        br#"{"name":"synthetic-private-title","notes":[],"areas":[]}"#,
    )
    .unwrap();
    // TEMP can contain an 8.3 alias on Windows. The catalog records the
    // resolved file path and must still recognize it after the file goes away.
    path.canonicalize().unwrap()
}

#[cfg(windows)]
#[test]
fn windows_catalog_resolves_local_app_data_without_touching_the_go_profile() {
    const CHILD: &str = "VD_TEST_CATALOG_ROOT";
    if let Some(root) = std::env::var_os(CHILD) {
        let root = PathBuf::from(root);
        assert!(root.is_absolute() && root.join("fixture").is_file());
        assert_eq!(std::env::var_os("LOCALAPPDATA").unwrap(), root.as_os_str());
        let mut profile = Profile::local().unwrap();
        let dir = root.join("Videron-Rust");
        assert_eq!(
            profile.personal().parent().unwrap().canonicalize().unwrap(),
            dir.canonicalize().unwrap()
        );
        assert!(profile.personal().ends_with("library.json"));
        let named = project(&root, "shared/Videron.space");
        profile.activate(&named, false).unwrap();
        assert!(dir.join("workspaces.json").is_file());
        assert_eq!(Profile::local().unwrap().active(), profile.active());
        return;
    }
    // Never set process-wide environment variables in the parallel test runner.
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let go = project(dir, "Videron/workspace.json");
    let original = fs::read(&go).unwrap();
    fs::write(dir.join("fixture"), []).unwrap();
    let ok = std::process::Command::new(std::env::current_exe().unwrap())
        .env(CHILD, dir)
        .env("APPDATA", dir)
        .env("LOCALAPPDATA", dir)
        .args([
            "--exact",
            "windows_catalog_resolves_local_app_data_without_touching_the_go_profile",
        ])
        .status()
        .unwrap();
    assert!(ok.success());
    assert!(dir.join("Videron-Rust/workspaces.json").exists());
    assert_eq!(fs::read(go).unwrap(), original);
}

#[cfg(windows)]
#[test]
fn portable_profile_is_explicit_stable_and_never_falls_back_to_appdata() {
    use videron_map::idle::Preferences;
    const CHILD: &str = "VD_TEST_PORTABLE_ROOT";
    if let Some(root) = std::env::var_os(CHILD) {
        let root = PathBuf::from(root);
        assert_eq!(std::env::var_os("LOCALAPPDATA").unwrap(), root.as_os_str());
        assert_eq!(
            std::env::current_exe().unwrap(),
            root.join("profile-test.exe")
        );
        let dir = root.join("Videron-Data");
        let appdata = root.join("Videron-Rust");
        if root.join("videron-installed.txt").exists() {
            assert!(Profile::portable_dir().unwrap().is_none());
            assert_eq!(
                Profile::local()
                    .unwrap()
                    .personal()
                    .parent()
                    .unwrap()
                    .canonicalize()
                    .unwrap(),
                appdata.canonicalize().unwrap()
            );
            assert_eq!(Preferences::load().unwrap(), Preferences::default());
        } else if dir.is_file() {
            assert!(Profile::local().is_err());
            assert!(!appdata.exists());
        } else {
            let profile = Profile::local().unwrap();
            assert_eq!(
                profile.personal().parent().unwrap().canonicalize().unwrap(),
                dir.canonicalize().unwrap()
            );
            let prefs = Preferences {
                idle_minutes: 15,
                ..Default::default()
            };
            prefs.save().unwrap();
            fs::remove_file(root.join("videron-portable.txt")).unwrap();
            assert_eq!(Profile::local().unwrap().personal(), profile.personal());
            assert_eq!(Preferences::load().unwrap(), prefs);
            assert!(!appdata.exists());
        }
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let exe = root.join("profile-test.exe");
    fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let run = || {
        let status = std::process::Command::new(&exe)
            .env(CHILD, root)
            .env("LOCALAPPDATA", root)
            .args([
                "--exact",
                "portable_profile_is_explicit_stable_and_never_falls_back_to_appdata",
            ])
            .status()
            .unwrap();
        assert!(status.success());
    };
    fs::write(root.join("videron-portable.txt"), []).unwrap();
    fs::write(root.join("Videron-Data"), []).unwrap();
    run();
    fs::remove_file(root.join("Videron-Data")).unwrap();
    run();
    assert!(root.join("Videron-Data/lock-preferences.json").is_file());
    fs::write(root.join("videron-portable.txt"), []).unwrap();
    fs::write(root.join("videron-installed.txt"), []).unwrap();
    run();
    assert!(root.join("Videron-Rust").is_dir());
}

#[test]
fn first_run_opens_personal_then_last_successful_selection_survives_restart() {
    let base = tempfile::tempdir().unwrap();
    let dir = base.path().join("settings");
    let mut profile = Profile::load_in(&dir).unwrap();
    assert_eq!(profile.active(), profile.personal());
    assert_eq!(profile.startup(), profile.personal());
    assert!(profile.external().is_empty());
    assert!(!profile.personal().exists());
    let mine = project(&dir, "library.json");
    let a = project(base.path(), "Работа/Videron.space");
    let b = project(base.path(), "Клиенты/Videron.space");
    assert!(profile.resolve(&a).is_err());
    assert!(profile.checked_file(&a).is_ok());
    assert!(profile.external().is_empty());
    profile.activate(&a, true).unwrap();
    profile.activate(&b, false).unwrap();
    let order = profile.external().to_owned();
    assert_eq!(order.len(), 2);
    profile.activate(&a.canonicalize().unwrap(), true).unwrap();
    let mut restart = Profile::load_in(&dir).unwrap();
    assert_eq!(restart.startup(), order[0]);
    assert_eq!(restart.resolve(&b).unwrap(), order[1]);
    assert_eq!(restart.external(), order);
    assert!(restart.was_encrypted(&a));
    assert!(!restart.was_encrypted(&b));
    restart.activate(&mine, true).unwrap();
    let restart = Profile::load_in(&dir).unwrap();
    assert_eq!(restart.startup(), restart.personal());
    assert_eq!(restart.external(), order);
    assert!(restart.was_encrypted(&mine));
    assert!(restart.was_encrypted(&a));
    let raw = fs::read_to_string(dir.join("workspaces.json")).unwrap();
    assert!(!raw.contains("synthetic-private-title"));
    let json: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert!(
        json.as_object()
            .unwrap()
            .keys()
            .all(|k| matches!(k.as_str(), "version" | "external" | "active" | "encrypted"))
    );
}

#[test]
fn forget_reindexes_and_never_touches_files() {
    let base = tempfile::tempdir().unwrap();
    let mut profile = Profile::load_in(base.path()).unwrap();
    let a = project(base.path(), "one.json");
    let b = project(base.path(), "two.JSON");
    let c = project(base.path(), "three.space");
    profile.activate(&a, false).unwrap();
    profile.activate(&b, true).unwrap();
    profile.activate(&c, false).unwrap();
    profile.activate(&b, true).unwrap();
    let selected = profile.active().to_owned();
    let contents = fs::read(&b).unwrap();
    profile.forget(&c).unwrap();
    profile.forget(&a).unwrap();
    let mut restart = Profile::load_in(base.path()).unwrap();
    assert_eq!(restart.external(), std::slice::from_ref(&selected));
    assert_eq!(restart.startup(), selected);
    assert!(restart.was_encrypted(&b));
    restart.forget(&b).unwrap();
    let mut restart = Profile::load_in(base.path()).unwrap();
    assert_eq!(restart.startup(), restart.personal());
    assert!(restart.external().is_empty());
    assert!(restart.forget(&base.path().join("library.json")).is_err());
    assert!(restart.forget(&a).is_err());
    for path in [a, b, c] {
        assert_eq!(fs::read(&path).unwrap(), contents);
    }
}

#[test]
fn missing_project_falls_back_without_forgetting_or_recreating_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::load_in(dir.path()).unwrap();
    let path = project(dir.path(), "Videron.space");
    profile.activate(&path, true).unwrap();
    let original = profile.active().to_owned();
    let moved = dir.path().join("moved.space");
    fs::rename(&path, &moved).unwrap();
    let mut restart = Profile::load_in(dir.path()).unwrap();
    assert_eq!(restart.startup(), restart.personal());
    assert_eq!(restart.active(), original);
    assert!(restart.resolve(&path).is_err());
    assert!(restart.checked_file(&path).is_err());
    assert!(restart.checked_destination(&path).is_err());
    assert!(!path.exists());
    fs::rename(&moved, &path).unwrap();
    assert_eq!(restart.startup(), original);
    fs::rename(&path, &moved).unwrap();
    restart.forget(&path).unwrap();
    assert!(Profile::load_in(dir.path()).unwrap().external().is_empty());
    assert!(moved.exists() && !path.exists());
}

#[test]
fn changed_protection_and_stale_writes_leave_the_catalog_intact() {
    let dir = tempfile::tempdir().unwrap();
    let one = project(dir.path(), "1.space");
    let two = project(dir.path(), "2.space");
    let mut profile = Profile::load_in(dir.path()).unwrap();
    let mut stale = profile.clone();
    profile.activate(&one, true).unwrap();
    assert!(stale.activate(&two, false).is_err());
    assert!(stale.external().is_empty());
    let mut next = profile.clone();
    let previous = next.active().to_owned();
    profile.activate(&two, false).unwrap();
    assert!(next.forget(&one).is_err());
    assert_eq!(next.active(), previous);
    let mut disk = Profile::load_in(dir.path()).unwrap();
    assert!(disk.activate(&one, false).is_err());
    assert!(disk.was_encrypted(&one));
    assert_eq!(disk.active(), profile.active());
    assert_eq!(
        Profile::load_in(dir.path()).unwrap().active(),
        profile.active()
    );
}

#[cfg(windows)]
#[test]
fn reopening_a_workspace_by_its_windows_verbatim_path_reuses_the_original_slot() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::load_in(dir.path()).unwrap();
    let path = project(dir.path(), "Заметки/Проект/Videron.space");
    let canonical = path.canonicalize().unwrap();
    let ordinary = Path::new(canonical.to_str().unwrap().strip_prefix(r"\\?\").unwrap());
    assert_ne!(canonical, ordinary);
    profile.activate(ordinary, false).unwrap();
    let first = profile.active().to_owned();
    drop(profile);
    let mut reopened = Profile::load_in(dir.path()).unwrap();
    assert_eq!(reopened.resolve(&canonical).unwrap(), first);
    reopened.activate(&canonical, false).unwrap();
    assert_eq!(reopened.external(), &[first.clone()]);
    assert_eq!(Profile::load_in(dir.path()).unwrap().active(), first);
}

#[test]
fn no_relative_paths_invalid_locations_or_invalid_indexes() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::load_in(dir.path()).unwrap();
    let file = project(dir.path(), "not-workspace.txt");
    let folder = dir.path().join("folder.space");
    fs::create_dir(&folder).unwrap();
    for p in [
        Path::new("x.json"),
        Path::new("//server/share/Videron.space"),
        &file,
        &folder,
    ] {
        assert!(profile.activate(p, false).is_err());
    }
    #[cfg(windows)]
    for p in [
        r"\\example\files\secret.json",
        r"\\?\UNC\example\files\a.space",
        r"C:\a\Videron.space:stream.json",
        r"\\.\pipe\Bad.json",
    ] {
        assert!(profile.activate(Path::new(p), false).is_err());
    }
    assert!(profile.external().is_empty());
    let index = dir.path().join("workspaces.json");
    for raw in [
        "{",
        "[1,0,[],[false]]",
        r#"{"version":1,"active":1,"external":[],"encrypted":[false]}"#,
        r#"{"version":1,"active":1,"external":["relative.json"],"encrypted":[false,true]}"#,
        r#"{"version":1,"active":0,"external":[],"encrypted":[]}"#,
        r#"{"version":2,"active":0,"external":[],"encrypted":[true]}"#,
        r#"{"version":1,"active":0,"external":[],"encrypted":[true],"title":"extra"}"#,
    ] {
        fs::write(&index, raw).unwrap();
        assert!(Profile::load_in(dir.path()).is_err());
        assert_eq!(fs::read_to_string(&index).unwrap(), raw);
    }
}

#[test]
fn redirected_ancestor_of_a_remembered_project_is_not_opened() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::load_in(dir.path()).unwrap();
    let path = project(dir.path(), "root/work/Videron.space");
    let _other = project(dir.path(), "other/work/Videron.space");
    profile.activate(&path, false).unwrap();
    let root = dir.path().join("root");
    let other = dir.path().join("other");
    fs::rename(&root, dir.path().join("old")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&other, &root).unwrap();
    #[cfg(windows)]
    if let Err(e) = std::os::windows::fs::symlink_dir(&other, &root) {
        if e.raw_os_error() == Some(1314) {
            return;
        }
        panic!("{e}");
    }
    let mut restart = Profile::load_in(dir.path()).unwrap();
    assert!(restart.resolve(&path).is_err());
    assert!(restart.checked_file(&path).is_err());
    assert!(restart.checked_destination(&path).is_err());
    assert!(restart.activate(&path, false).is_err());
    assert_eq!(restart.startup(), restart.personal());
    restart.forget(&path).unwrap();
    assert!(other.join("work/Videron.space").is_file());
}
#[test]
fn unchanged_selection_cannot_confirm_stale_protection_settings() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::load_in(dir.path()).unwrap();
    let p = project(dir.path(), "Videron.space");
    profile.activate(&p, false).unwrap();
    let mut stale = profile.clone();
    profile.activate(&p, true).unwrap();
    assert!(stale.activate(&p, false).is_err());
    assert!(Profile::load_in(dir.path()).unwrap().was_encrypted(&p));
}

#[test]
fn personal_and_encrypted_folder_keep_separate_active_documents() {
    use videron_map::storage::Store;
    const PASSWORD: &str = "profile-fixture-only";
    let root = tempfile::tempdir().unwrap();
    let settings = root.path().join("settings");
    let mut profile = Profile::load_in(&settings).unwrap();
    let library = Store::create_personal(profile.personal()).unwrap();
    let library = library.store.create_space("Имя внутри библиотеки").unwrap();
    let id = library.store.active().unwrap().to_owned();
    profile
        .activate(library.store.path(), library.store.encrypted())
        .unwrap();
    let folder = root.path().join("separate");
    fs::create_dir(&folder).unwrap();
    let doc = Store::create_workspace(
        &folder.join("Videron.space"),
        "Секретное название",
        Some(PASSWORD),
    )
    .unwrap();
    profile
        .activate(doc.store.path(), doc.store.encrypted())
        .unwrap();
    drop((profile, library, doc));

    let mut restart = Profile::load_in(&settings).unwrap();
    assert!(restart.was_encrypted(&restart.startup()));
    assert!(Store::open(&restart.startup(), None).is_err());
    let document = Store::open(&restart.startup(), Some(PASSWORD)).unwrap();
    assert_eq!(document.store.current_space().name, "Секретное название");
    let catalog = fs::read_to_string(settings.join("workspaces.json")).unwrap();
    for secret in ["Секретное название", "Имя внутри библиотеки", &id, PASSWORD]
    {
        assert!(!catalog.contains(secret));
    }
    let bytes = fs::read(document.store.path()).unwrap();
    restart.forget(document.store.path()).unwrap();
    drop(restart);
    let restart = Profile::load_in(&settings).unwrap();
    assert_eq!(restart.startup(), restart.personal());
    let mine = Store::open(&restart.startup(), None).unwrap();
    assert_eq!(mine.store.active(), Some(id.as_str()));
    assert_eq!(mine.store.current_space().name, "Имя внутри библиотеки");
    assert!(fs::read(document.store.path()).unwrap() == bytes);
}
#[test]
fn validate_an_empty_destination_before_creating_a_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::load_in(dir.path()).unwrap();
    let folder = dir.path().join("Новый проект");
    let path = folder.join("Videron.space");
    assert!(profile.checked_destination(&path).is_err());
    assert!(!folder.exists());
    fs::create_dir(&folder).unwrap();
    assert!(
        profile
            .checked_destination(&folder.join("personal.json"))
            .is_err()
    );
    let dest = profile.checked_destination(&path).unwrap();
    assert!(dest.is_absolute());
    assert!(!dest.exists());
    assert!(profile.external().is_empty());
    let made = videron_map::storage::Store::create_workspace(&dest, "Проект", None).unwrap();
    assert!(profile.checked_destination(&path).is_err());
    assert_eq!(profile.checked_file(&path).unwrap(), dest);
    profile
        .activate(made.store.path(), made.store.encrypted())
        .unwrap();
    assert_eq!(profile.resolve(&dest).unwrap(), dest);
    assert_eq!(profile.startup(), dest);
}
