use super::*;
use crate::{
    storage::TaskInput,
    vault::{self, Envelope},
};
use serde_json::Value;
use std::{cell::Cell, fs, path::Path};

const PASSWORD: &str = "temporary-mcp-workspace";

fn fixture(dir: &Path, password: Option<&str>) -> (OpenFile, String) {
    let file = Store::create_workspace(&dir.join("Videron.space"), "Agent", password)
        .unwrap()
        .store
        .create_note("Original", "Keep my draft.", None, 15., 20.)
        .unwrap();
    let root = file.file.maps[0].scene.nodes[0].id.clone();
    (file, root)
}

fn create() -> TaskEdit {
    TaskEdit::Create(vec![TaskInput {
        key: "build".into(),
        title: "Compile".into(),
        description: "Build the binary.\nVerify it.".into(),
        weight: 3.,
    }])
}

fn update() -> TaskEdit {
    TaskEdit::Update {
        key: "build".into(),
        status: Some("done".into()),
        weight: Some(1.5),
        result: Some("Compiled locally".into()),
    }
}

fn plan(file: &OpenFile, root: &str, edit: &TaskEdit) -> TaskPlan {
    file.store
        .plan_agent_tasks(Layout::capture(&file.file.maps), root, edit)
        .unwrap()
        .unwrap()
}

fn add(file: &OpenFile, root: &str) -> OpenFile {
    let TaskSaved::Added(updated) = plan(file, root, &create()).commit(&|| Ok(())).unwrap() else {
        panic!("new children require a new map")
    };
    *updated
}

fn revisions(file: &OpenFile) -> Vec<Value> {
    let history = file.history.as_ref().unwrap().as_ref().unwrap();
    let list = history.list().unwrap();
    assert_eq!(list.warning, None);
    list.revisions
        .iter()
        .map(|r| serde_json::from_str(&history.read(r).unwrap()).unwrap())
        .collect()
}

#[test]
fn encrypted_create_and_update_reopen_with_sealed_history_and_retry_is_a_noop() {
    let dir = tempfile::tempdir().unwrap();
    let (mut original, root) = fixture(dir.path(), Some(PASSWORD));
    let path = original.store.path().to_owned();
    original
        .store
        .rename(&root, None, "Unflushed title")
        .unwrap();
    original.file.maps[0].scene.nodes[0].pos.x += 20.;
    let mut created = add(&original, &root);
    let tasks = created.store.mcp_tasks(&root).unwrap();
    assert_eq!(tasks.len(), 1);
    let id = tasks[0]["id"].as_str().unwrap();
    assert_eq!(tasks[0]["status"], "pending");
    assert_eq!(tasks[0]["description"], "Build the binary.\nVerify it.");
    assert_eq!(created.store.public_title(&root), Some("Unflushed title"));
    assert_eq!(created.store.note(&root).unwrap()["x"].as_f64(), Some(35.));
    created.store.rename(id, None, "User title").unwrap();
    let saved = plan(&created, &root, &update()).commit(&|| Ok(())).unwrap();
    assert!(matches!(&saved, TaskSaved::Updated(_, Some(Ok(_)))));
    assert_eq!(saved.store().public_title(id), Some("User title"));
    assert!(Store::open(&path, None).is_err());
    let reopened = Store::open(&path, Some(PASSWORD)).unwrap();
    assert!(reopened.store.encrypted());
    let tasks = reopened.store.mcp_tasks(&root).unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["title"], "User title");
    assert_eq!(tasks[0]["result"], "Compiled locally");
    assert_eq!(tasks[0]["status"], "done");
    assert_eq!(tasks[0]["weight"], 1.5);
    assert_eq!(tasks[0]["id"], id);
    assert_eq!(
        reopened.store.note(&root).unwrap()["plain"],
        "Keep my draft."
    );
    let before = fs::read(&path).unwrap();
    Envelope::parse(&before, vault::SPACE).unwrap();
    for edit in [create(), update()] {
        assert!(
            reopened
                .store
                .plan_agent_tasks(Layout::capture(&reopened.file.maps), &root, &edit)
                .unwrap()
                .is_none()
        );
    }
    assert_eq!(fs::read(&path).unwrap(), before);
    let snapshots = revisions(&reopened);
    assert_eq!(snapshots.len(), 4); // base, idea, creation, update
    let child = |i: usize| {
        snapshots[i]["notes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(child(0)["agentTask"]["status"], "done");
    assert_eq!(child(1)["agentTask"]["status"], "pending");
    assert_eq!(child(1)["title"], "Compile");
    assert_eq!(snapshots[2]["notes"].as_array().unwrap().len(), 1);
    let graph = dir
        .path()
        .join(".videron-sync")
        .join(reopened.store.lineage().unwrap());
    for kind in ["objects", "revisions"] {
        for entry in fs::read_dir(graph.join(kind)).unwrap() {
            Envelope::parse(&fs::read(entry.unwrap().path()).unwrap(), vault::SYNC).unwrap();
        }
    }
}

// Revoke only after the replacement file was flushed and the disk digest
// verified. Earlier checks, including history staging, must all succeed.
fn pending_temp(dir: &Path) -> bool {
    fs::read_dir(dir).unwrap().any(|entry| {
        let name = entry.unwrap().file_name();
        let name = name.to_string_lossy();
        name.starts_with(".videron-") && name.ends_with(".tmp")
    })
}

#[test]
fn revoking_at_publication_leaves_both_main_file_and_visible_history_intact() {
    let dir = tempfile::tempdir().unwrap();
    let (mut current, root) = fixture(dir.path(), None);
    for edit in [create(), update()] {
        if matches!(&edit, TaskEdit::Update { .. }) {
            current = add(&current, &root);
        }
        let file = &current;
        let before = fs::read(file.store.path()).unwrap();
        let history = revisions(file);
        let revoked = Cell::new(false);
        let attempt = plan(file, &root, &edit).commit(&|| {
            if pending_temp(dir.path()) {
                revoked.set(true);
                return Err("revoked");
            }
            Ok(())
        });
        assert!(revoked.get() && attempt.is_err());
        assert!(!pending_temp(dir.path()));
        assert_eq!(fs::read(file.store.path()).unwrap(), before);
        let reopened = Store::open(file.store.path(), None).unwrap();
        assert_eq!(revisions(&reopened), history);
        assert_eq!(
            reopened.store.mcp_tasks(&root).unwrap(),
            file.store.mcp_tasks(&root).unwrap()
        );
    }
}

#[test]
fn stale_agent_plan_does_not_replace_another_clients_edit() {
    let dir = tempfile::tempdir().unwrap();
    let (original, root) = fixture(dir.path(), None);
    let created = add(&original, &root);
    let stale = plan(&created, &root, &update());
    let path = created.store.path();
    let mut other = Store::open(path, None).unwrap();
    other.store.rename(&root, None, "Second client").unwrap();
    other
        .store
        .save(&Layout::capture(&other.file.maps))
        .unwrap();
    let newer = fs::read(path).unwrap();
    assert!(stale.commit(&|| Ok(())).is_err());
    assert_eq!(fs::read(path).unwrap(), newer);
    let reopened = Store::open(path, None).unwrap();
    assert_eq!(reopened.store.public_title(&root), Some("Second client"));
    assert_eq!(
        reopened.store.mcp_tasks(&root).unwrap()[0]["status"],
        "pending"
    );
}

#[test]
fn separately_protected_child_cannot_be_updated_or_duplicated() {
    let dir = tempfile::tempdir().unwrap();
    let (original, root) = fixture(dir.path(), None);
    let created = add(&original, &root);
    let tasks = created.store.mcp_tasks(&root).unwrap();
    let id = tasks[0]["id"].as_str().unwrap();
    let protected = created
        .store
        .protect_note(id, PASSWORD, &Layout::capture(&created.file.maps))
        .unwrap();
    assert!(protected.store.mcp_tasks(&root).unwrap().is_empty());
    let before = fs::read(protected.store.path()).unwrap();
    for edit in [create(), update()] {
        assert!(
            protected
                .store
                .plan_agent_tasks(Layout::capture(&protected.file.maps), &root, &edit)
                .is_err()
        );
    }
    assert_eq!(fs::read(protected.store.path()).unwrap(), before);
}
