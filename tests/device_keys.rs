//! Credential tests use a fresh profile and synthetic files only. Run the
//! native checks explicitly with cargo test --test device_keys -- --ignored.
use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::tempdir;
use videron_map::{
    device::{Device, STALE, Target},
    save_layout::Layout,
    storage::{LOCKED, Store},
    vault::{Envelope, Key, NOTE, SPACE},
};

const FILE_PASSWORD: &str = "workspace-fixture-only";
const NOTE_PASSWORD: &str = "document-fixture-only";

// Declare this guard after the temporary directory and before any enrollment.
// Clean up every item even if an assertion fails midway through the test.
struct Cleanup<'a>(&'a Device, Vec<Target>);
impl Drop for Cleanup<'_> {
    fn drop(&mut self) {
        let failed = self.1.iter().filter(|t| self.0.forget(t).is_err()).count();
        if !std::thread::panicking() {
            assert_eq!(failed, 0, "could not delete a test credential");
        }
    }
}

fn copy(name: &str, path: &Path) {
    fs::copy(Path::new("fixtures/protected").join(name), path).unwrap();
}

#[test]
fn identity_binds_path_scope_and_note_without_enrolling() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Пространство.space");
    let copy_path = dir.path().join("copy.space");
    copy("v047/Videron.space", &path);
    fs::copy(&path, &copy_path).unwrap();
    let file = Store::file_target(&path).unwrap();
    assert!(file == Store::file_target(&path.canonicalize().unwrap()).unwrap());
    assert!(file != Store::file_target(&copy_path).unwrap());
    let opened = Store::open(&path, Some(FILE_PASSWORD)).unwrap().store;
    assert!(file == opened.current_file_target().unwrap());
    assert!(file == opened.access().unwrap().target());
    assert!(file != opened.note_target("compat-note").unwrap());
    assert!(opened.note_target("unknown").is_err());
    copy("v047/library.json", &path);
    assert!(file != Store::file_target(&path).unwrap());
    copy("open/Videron.space", &path);
    let device = Device::in_profile(dir.path());
    assert!(matches!(Store::open_saved(&path, &device), Err(STALE)));
    let plain = Store::open_auto(&path, &device).unwrap().store;
    assert!(!plain.encrypted() && plain.current_file_target().is_err());
    assert!(plain.note_target("scheme").is_err());
    assert!(!dir.path().join("saved-unlock").exists());
}

#[test]
#[ignore = "requires an unlocked OS credential store"]
fn released_workspace_and_note_reopen_and_revoke_independently() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    copy("v047/Videron.space", &path);
    let device = Device::in_profile(dir.path());
    let store = Store::open(&path, Some(FILE_PASSWORD)).unwrap().store;
    let note = store.unlock("compat-note", NOTE_PASSWORD).unwrap();
    let file_id = store.current_file_target().unwrap();
    let note_id = store.note_target(note.id()).unwrap();
    let _cleanup = Cleanup(&device, vec![file_id.clone(), note_id.clone()]);
    store.remember_file(&device).unwrap();
    store.remember_note(&note, &device).unwrap();
    drop((note, store));
    let other = Device::in_profile(&dir.path().join("other"));
    assert!(matches!(Store::open_auto(&path, &other), Err(LOCKED)));
    let other_path = dir.path().join("other.space");
    fs::copy(&path, &other_path).unwrap();
    assert!(matches!(
        Store::open_saved(&other_path, &device),
        Err(LOCKED)
    ));

    let next = Device::in_profile(dir.path());
    // Legitimate edits change both envelopes. Existing credentials must
    // survive that rewrite without saving the password a second time.
    let mut edit = Store::open_auto(&path, &next).unwrap();
    let mut private = edit.store.unlock_saved("compat-note", &next).unwrap();
    assert_eq!(private.title(), "Release 0.47");
    let title = "После перезапуска";
    edit.store
        .rename("compat-note", Some(&mut private), title)
        .unwrap();
    edit.store.save(&Layout::capture(&edit.file.maps)).unwrap();
    drop((private, edit, next));
    let next = Device::in_profile(dir.path());
    let store = Store::open_auto(&path, &next).unwrap().store;
    assert_eq!(
        store.unlock_saved("compat-note", &next).unwrap().title(),
        title
    );
    next.lock_all();
    assert!(matches!(Store::open_saved(&path, &next), Err(LOCKED)));
    assert!(matches!(
        store.unlock_saved("compat-note", &next),
        Err(LOCKED)
    ));
    next.forget(&note_id).unwrap();
    let next = Device::in_profile(dir.path());
    assert!(next.enabled(&file_id).unwrap() && !next.enabled(&note_id).unwrap());
    let store = Store::open_saved(&path, &next).unwrap().store;
    assert!(matches!(
        store.unlock_saved("compat-note", &next),
        Err(LOCKED)
    ));
    assert_eq!(
        store.unlock("compat-note", NOTE_PASSWORD).unwrap().title(),
        title
    );
    next.forget(&file_id).unwrap();
    let next = Device::in_profile(dir.path());
    assert!(matches!(Store::open_auto(&path, &next), Err(LOCKED)));
    assert!(Store::open(&path, Some(FILE_PASSWORD)).is_ok());
}

#[test]
#[ignore = "requires an unlocked OS credential store"]
fn same_note_id_and_ciphertext_in_another_inline_space_stay_locked() {
    let dir = tempdir().unwrap();
    let device = Device::in_profile(dir.path());
    let path = dir.path().join("library.json");
    let mut wrapped: Value =
        serde_json::from_slice(&fs::read("fixtures/protected/open/Videron.space").unwrap())
            .unwrap();
    let space = wrapped["space"].take();
    let library = json!({"active":"first","version":3,"spaces":{"first":&space,"second":&space}});
    fs::write(&path, serde_json::to_vec(&library).unwrap()).unwrap();
    let first = Store::open_auto(&path, &device).unwrap().store;
    let note = first.unlock("log", NOTE_PASSWORD).unwrap();
    let first_id = first.note_target("log").unwrap();
    let mut cleanup = Cleanup(&device, vec![first_id.clone()]);
    first.remember_note(&note, &device).unwrap();
    let second = first.switch("second").unwrap().store;
    cleanup.1.push(second.note_target("log").unwrap());
    assert!(first_id != second.note_target("log").unwrap());
    assert!(matches!(second.unlock_saved("log", &device), Err(LOCKED)));
    assert!(second.remember_note(&note, &device).is_err());
    assert!(first.unlock_saved("log", &device).is_err());
    let first = second.switch("first").unwrap().store;
    assert_eq!(
        first.unlock_saved("log", &device).unwrap().title(),
        "Полевой журнал"
    );

    let mut raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let sealed = &mut raw["spaces"]["first"]["notes"][0]["sealed"];
    let (_, plain) = Envelope::parse(sealed.as_str().unwrap().as_bytes(), NOTE)
        .unwrap()
        .unlock(NOTE_PASSWORD, "log")
        .unwrap();
    *sealed = Key::new("new-note-password")
        .unwrap()
        .seal(NOTE, "log", &plain)
        .unwrap()
        .into();
    fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    let fresh = Store::open_auto(&path, &device).unwrap().store;
    assert!(matches!(fresh.unlock_saved("log", &device), Err(STALE)));
    let updated = fresh.unlock("log", "new-note-password").unwrap();
    fresh.remember_note(&updated, &device).unwrap();
    assert!(fresh.unlock_saved("log", &device).is_ok());
}

#[test]
#[ignore = "requires an unlocked OS credential store"]
fn saved_workspace_rejects_replaced_key_and_detached_history() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Videron.space");
    copy("encrypted/Videron.space", &path);
    let device = Device::in_profile(dir.path());
    let store = Store::open(&path, Some(FILE_PASSWORD)).unwrap().store;
    let note = store.unlock("log", NOTE_PASSWORD).unwrap();
    let _cleanup = Cleanup(
        &device,
        vec![
            store.current_file_target().unwrap(),
            store.note_target("log").unwrap(),
        ],
    );
    store.remember_file(&device).unwrap();
    store.remember_note(&note, &device).unwrap();

    let (key, plain) = Envelope::parse(&fs::read(&path).unwrap(), SPACE)
        .unwrap()
        .unlock(FILE_PASSWORD, "")
        .unwrap();
    let rotated = Key::new("new-file-password")
        .unwrap()
        .seal(SPACE, "", &plain)
        .unwrap();
    fs::write(&path, rotated).unwrap();
    assert!(matches!(Store::open_auto(&path, &device), Err(STALE)));
    assert!(store.remember_file(&device).is_err());
    assert!(store.remember_note(&note, &device).is_err());
    let mut payload: Value = serde_json::from_slice(&plain).unwrap();
    payload
        .as_object_mut()
        .unwrap()
        .shift_remove("_videronSync")
        .unwrap();
    let detached = key
        .seal(SPACE, "", &serde_json::to_vec(&payload).unwrap())
        .unwrap();
    fs::write(&path, detached).unwrap();
    assert!(matches!(Store::open_saved(&path, &device), Err(STALE)));
    let opened = Store::open(&path, Some(FILE_PASSWORD)).unwrap().store;
    assert!(matches!(opened.unlock_saved("log", &device), Err(STALE)));
}

#[cfg(feature = "server")]
#[test]
#[ignore = "requires an unlocked OS credential store"]
fn deleting_a_working_copy_forgets_only_its_workspace_and_note_keys() {
    use videron_map::{profile::Profile, sync_server::project::remove_local};
    let root = tempdir().unwrap();
    let dir = root.path();
    let folder = dir.join("workspace");
    fs::create_dir(&folder).unwrap();
    let mut profile = Profile::load_in(dir).unwrap();
    let personal = profile.personal().to_owned();
    Store::create_personal(&personal).unwrap();
    let main = folder.join("Videron.space");
    let file = Store::create_workspace(&main, "Test", Some(FILE_PASSWORD)).unwrap();
    let file = file
        .store
        .create_note("Draft", "Body", None, 0., 0.)
        .unwrap();
    let id = file.file.maps[0].scene.nodes[0].id.clone();
    let store = file
        .store
        .protect_note(&id, NOTE_PASSWORD, &Layout::capture(&file.file.maps))
        .unwrap()
        .store;
    let note = store.unlock(&id, NOTE_PASSWORD).unwrap();
    profile.activate(store.path(), true).unwrap();
    let second = dir.join("another.space");
    fs::copy(&main, &second).unwrap();
    let other = Store::open(&second, Some(FILE_PASSWORD)).unwrap().store;
    let device = Device::in_profile(dir);
    let primary = store.current_file_target().unwrap();
    let protected = store.note_target(&id).unwrap();
    let remaining = other.current_file_target().unwrap();
    let _cleanup = Cleanup(
        &device,
        vec![primary.clone(), protected.clone(), remaining.clone()],
    );
    store.remember_file(&device).unwrap();
    store.remember_note(&note, &device).unwrap();
    other.remember_file(&device).unwrap();
    assert!(device.enabled(&primary).unwrap() && device.enabled(&protected).unwrap());
    profile.activate(&personal, false).unwrap();
    remove_local(&mut profile, &store, None).unwrap();
    assert!(store.forget_copy_access(&device));
    let restarted = Device::in_profile(dir);
    assert!(!restarted.enabled(&primary).unwrap());
    assert!(!restarted.enabled(&protected).unwrap());
    assert!(restarted.enabled(&remaining).unwrap());
    assert!(Store::open_saved(&second, &restarted).is_ok());
}
