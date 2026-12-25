//! Inputs come from the Go compatibility tests, including their synthetic
//! passwords. Nothing in these tests reads a user profile.
use base64::prelude::*;
use serde_json::{Value, json};
use videron_map::vault::{
    Envelope, INVALID, Key, NOTE, PASSWORD, PROJECT, SPACE, SYNC, UNSUPPORTED, WEAK,
};

// This independent Argon2 + AES-GCM vector is also exercised by
// internal/vault/crypto_test.go in the Go client.
const INDEPENDENT: &str = r#"{"vault":"videron.note","version":1,"kdf":"argon2id","memoryKiB":65536,"iterations":3,"parallelism":4,"cipher":"aes-256-gcm","salt":"AAECAwQFBgcICQoLDA0ODw==","data":"AAECAwQFBgcICQoLjmlTll8OC5svFSIpM1hf2a5SGcGSVZGMvyC0N12u2tnLOB3aWVHNnuvVHpFF89mnXNWsmmsDZa2ZW1hpheSy"}"#;

#[test]
fn independent_note_matches_exact_bytes_and_id() {
    assert_eq!(
        Envelope::parse(INDEPENDENT.as_bytes(), PROJECT).unwrap_err(),
        INVALID
    );
    let envelope = Envelope::parse(INDEPENDENT.as_bytes(), NOTE).unwrap();
    let (key, plain) = envelope.unlock("format-test-only", "format-note").unwrap();
    assert_eq!(
        plain.as_slice(),
        br#"{"id":"format-note","title":"Interoperability"}"#
    );
    assert_eq!(envelope.open(&key, "other-note").unwrap_err(), PASSWORD);
    assert_eq!(
        envelope
            .unlock("wrong password", "format-note")
            .unwrap_err(),
        PASSWORD
    );
    assert_eq!(format!("{key:?}"), "Key { .. }");
    assert_eq!(format!("{envelope:?}"), "Envelope { .. }");
}

#[test]
fn released_047_workspace_catalog_and_nested_note_reopen_after_edit() {
    let read = |raw: &[u8], scope: &str| {
        let envelope = Envelope::parse(raw, scope).unwrap();
        let (key, plain) = envelope.unlock("workspace-fixture-only", "").unwrap();
        (key, serde_json::from_slice::<Value>(&plain).unwrap())
    };
    let (project_key, mut project) = read(
        include_bytes!("../fixtures/protected/v047/library.json"),
        PROJECT,
    );
    let (space_key, mut space) = read(
        include_bytes!("../fixtures/protected/v047/Videron.space"),
        SPACE,
    );
    // The folder file also carries its synchronization lineage.
    let lineage = space["_videronSync"]["lineage"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(lineage.len(), 64);
    for field in ["name", "areas", "notes"] {
        assert_eq!(project["spaces"]["personal"][field], space[field]);
    }
    let wrapper = &space["notes"][0];
    assert_eq!(wrapper["id"], "compat-note");
    let envelope = Envelope::parse(wrapper["sealed"].as_str().unwrap().as_bytes(), NOTE).unwrap();
    let (note_key, original) = envelope
        .unlock("document-fixture-only", "compat-note")
        .unwrap();
    assert_eq!(
        original.as_slice(),
        br#"{"id":"compat-note","title":"Release 0.47","plain":"Meeting notes","body":[{"type":"paragraph","runs":[{"text":"Meeting notes"}]}],"tags":[],"links":[]}"#
    );
    let edited = std::str::from_utf8(&original)
        .unwrap()
        .replace("Meeting notes", "Встреча № 12");
    let sealed = note_key
        .seal(NOTE, "compat-note", edited.as_bytes())
        .unwrap();
    space["notes"][0]["sealed"] = json!(sealed);
    project["spaces"]["personal"]["notes"][0]["sealed"] = json!(sealed);
    for (scope, key, object) in [(PROJECT, project_key, project), (SPACE, space_key, space)] {
        let record = key.seal(scope, "", object.to_string().as_bytes()).unwrap();
        assert!(!record.contains("Встреча"));
        let (_, mut copy) = read(record.as_bytes(), scope);
        if scope == PROJECT {
            copy = copy["spaces"]["personal"].take();
            assert!(copy.get("_videronSync").is_none());
        } else {
            assert_eq!(copy["_videronSync"]["lineage"], lineage);
        }
        let restored = Envelope::parse(
            copy["notes"][0]["sealed"].as_str().unwrap().as_bytes(),
            NOTE,
        )
        .unwrap();
        assert_eq!(
            restored.open(&note_key, "compat-note").unwrap().as_slice(),
            edited.as_bytes()
        );
    }
}

#[test]
fn fixed_profile_and_closed_schema_are_checked_before_deriving_a_key() {
    for (field, new_value) in [
        ("version", json!(2)),
        ("memoryKiB", json!(u32::MAX)),
        ("iterations", json!(1)),
        ("parallelism", json!(1)),
        ("cipher", json!("unknown")),
        ("kdf", json!("unknown")),
    ] {
        let mut wire = serde_json::from_str::<Value>(INDEPENDENT).unwrap();
        wire[field] = new_value;
        assert_eq!(
            Envelope::parse(wire.to_string().as_bytes(), NOTE).unwrap_err(),
            UNSUPPORTED
        );
    }
    let fields = serde_json::from_str::<Value>(INDEPENDENT).unwrap();
    let positional = fields.as_object().unwrap().values().collect::<Vec<_>>();
    for raw in [
        INDEPENDENT.replace("\"version\":1", "\"version\":1,\"version\":1"),
        INDEPENDENT.replace("\"version\":1", r#""version":1,"\u0076ersion":1"#),
        INDEPENDENT.replace("\"salt\":", "\"salt\":null,\"salt\":"),
        INDEPENDENT.replace("\"data\":", "\"Data\":"),
        INDEPENDENT.replace("\"data\":", "\"unknown\":true,\"data\":"),
        INDEPENDENT.replace("\"kdf\":\"argon2id\",", ""),
        INDEPENDENT.replace("AAECAwQFBgcICQoLDA0ODw==", "AA=="),
        INDEPENDENT.replace("AAECAwQFBgcICQoLDA0ODw==", "?"),
        format!("{INDEPENDENT} {{}}"),
        json!(positional).to_string(),
    ] {
        assert_eq!(Envelope::parse(raw.as_bytes(), NOTE).unwrap_err(), INVALID);
    }
    assert_eq!(
        Envelope::parse(INDEPENDENT.as_bytes(), SPACE).unwrap_err(),
        INVALID
    );
}

#[test]
fn each_save_gets_a_new_nonce_and_authenticates_the_complete_record() {
    assert_eq!(Key::new("Ёжик 😀!").unwrap_err(), WEAK);
    let password = " 123456😀";
    let key = Key::new(password).unwrap();
    let other = Key::new(password).unwrap();
    let id = "lineage/objects/object-id";
    let bytes = b"\x00\x01\xff\xfe\x00payload";
    let mut previous = Vec::new();
    for (scope, id) in [(SYNC, id), (SPACE, ""), (PROJECT, ""), (NOTE, "note-1")] {
        for payload in [&bytes[..], &bytes[..], &[]] {
            let record = key.seal(scope, id, payload).unwrap();
            let envelope = Envelope::parse(record.as_bytes(), scope).unwrap();
            assert_eq!(envelope.open(&key, id).unwrap().as_slice(), payload);
            assert_eq!(envelope.open(&other, id).unwrap_err(), PASSWORD);
            let mut wire: Value = serde_json::from_str(&record).unwrap();
            let raw = BASE64_STANDARD
                .decode(wire["data"].as_str().unwrap())
                .unwrap();
            assert_eq!(raw.len(), 12 + payload.len() + 16);
            assert!(!previous.contains(&raw[..12].to_vec()));
            previous.push(raw[..12].to_vec());
            for pos in [0, 12, raw.len() - 1] {
                let mut damaged = raw.clone();
                damaged[pos] ^= 1;
                wire["data"] = json!(BASE64_STANDARD.encode(damaged));
                let bad = Envelope::parse(wire.to_string().as_bytes(), scope).unwrap();
                assert_eq!(bad.open(&key, id).unwrap_err(), PASSWORD);
            }
            wire["data"] = json!(BASE64_STANDARD.encode([0; 27]));
            assert_eq!(
                Envelope::parse(wire.to_string().as_bytes(), scope).unwrap_err(),
                INVALID
            );
        }
    }
    let record = key.seal(SPACE, "", bytes).unwrap();
    let copied = record.replace(SPACE, PROJECT);
    assert_eq!(
        Envelope::parse(copied.as_bytes(), PROJECT)
            .unwrap()
            .open(&key, "")
            .unwrap_err(),
        PASSWORD
    );
    assert_eq!(
        Envelope::parse(record.as_bytes(), SPACE)
            .unwrap()
            .unlock(password, "")
            .unwrap()
            .1
            .as_slice(),
        bytes
    );
}

#[test]
fn existing_workspace_preserves_the_independent_go_note_in_every_revision() {
    use videron_map::{save_layout::Layout, storage::Store};
    let root = tempfile::tempdir().unwrap();
    let profile = tempfile::tempdir().unwrap();
    let path = root.path().join("Videron.space");
    // Start with the note sealed by Go 0.47 in an otherwise open folder.
    let old = Envelope::parse(
        include_bytes!("../fixtures/protected/v047/Videron.space"),
        SPACE,
    )
    .unwrap();
    let (_, bytes) = old.unlock("workspace-fixture-only", "").unwrap();
    let mut doc: Value = serde_json::from_slice(&bytes).unwrap();
    doc["_videronSync"] = json!({"lineage":"b".repeat(64)});
    std::fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    let mut start = Store::open(&path, None).unwrap();
    start
        .store
        .save(&Layout::capture(&start.file.maps))
        .unwrap();
    let edited = start
        .store
        .create_note("A second note", "public in source", None, 0., 0.)
        .unwrap();
    let password = "new workspace fixture";
    let (_, pending) = edited
        .store
        .prepare_protection(password)
        .unwrap()
        .commit(profile.path())
        .unwrap();
    assert!(!pending);
    let joined = Store::open(&path, Some(password)).unwrap();
    let id = "compat-note";
    assert!(joined.store.protected(id));
    assert!(joined.store.unlock(id, password).is_err());
    let note = joined.store.unlock(id, "document-fixture-only").unwrap();
    assert_eq!(note.title(), "Release 0.47");
    // The stored document retains the exact nested envelope. The preview
    // deliberately substitutes a redacted stub even for an unlocked space.
    let protected_file = std::fs::read(&path).unwrap();
    let outer = Envelope::parse(&protected_file, SPACE).unwrap();
    let (_, clear) = outer.unlock(password, "").unwrap();
    let inner: Value = serde_json::from_slice(&clear).unwrap();
    let saved = inner["notes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == id)
        .unwrap();
    assert_eq!(saved["sealed"], doc["notes"][0]["sealed"]);
    let history = joined.history.unwrap().unwrap();
    let list = history.list().unwrap();
    assert_eq!(list.warning, None);
    assert_eq!(list.revisions.len(), 2);
    for rev in &list.revisions {
        let version: Value = serde_json::from_str(&history.read(rev).unwrap()).unwrap();
        let wrapper = version["notes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap();
        assert_eq!(wrapper["sealed"], true);
        assert!(wrapper.get("plain").is_none());
        assert!(wrapper.get("title").is_none());
        assert!(!wrapper.to_string().contains("Meeting notes"));
    }
}
