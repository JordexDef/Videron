use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use videron_map::{
    legacy_content::{Block, Document, Kind},
    legacy_history::History,
    legacy_workspace,
};

fn hash(bytes: impl AsRef<[u8]>) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn first_total(doc: &Document) -> &str {
    doc.blocks
        .iter()
        .find_map(|block| {
            let Block::Drawing(drawing) = block else {
                return None;
            };
            drawing.items.iter().find_map(|item| {
                let Kind::Table(table) = &item.kind else {
                    return None;
                };
                Some(table.cell(3, 1).text.as_str())
            })
        })
        .unwrap()
}

#[test]
fn go_revisions_keep_note_order_images_tables_drawings_and_attachments() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/journal/Videron.space");
    let source = fs::read_to_string(&path).unwrap();
    let mut current: Value = serde_json::from_str(&source).unwrap();
    current["space"]
        .as_object_mut()
        .unwrap()
        .remove("_videronSync");
    let history = History::from_document(&path, &source).unwrap().unwrap();
    let list = history.list().unwrap();
    assert_eq!(list.warning, None);
    assert_eq!(list.revisions.len(), 3);
    let png = [
        "4c52b99c8485acd66b52774d816b0956a8956860a5bc465c0a052e5c0c2b3501",
        "b5d526c7cfe0658260dd589b0ff24cccac51adbff25925cbe9a8eead71d518ed",
        "1d1d431a87bddff26a8e2cc517b4d6406e5456254902155831a0d65cdc42a786",
    ];
    for (depth, r) in list.revisions.iter().enumerate() {
        assert_eq!((r.notes, r.depth), (2, depth));
        if depth < 2 {
            assert_eq!(r.parents, [list.revisions[depth + 1].id.clone()]);
        } else {
            assert!(r.parents.is_empty());
        }
        let text = history.read(r).unwrap();
        let data: Value = serde_json::from_str(&text).unwrap();
        if depth == 0 {
            assert_eq!(data, current["space"]);
        }
        assert!(data.get("_videronSync").is_none());
        let nodes = legacy_workspace::read(&text).unwrap();
        let notes = &nodes.maps[0].scene.nodes;
        assert_eq!(
            [notes[0].id.as_str(), notes[1].id.as_str()],
            ["log", "scheme"]
        );
        let journal = nodes.documents["log"].open();
        let canvas = nodes.documents["scheme"].open();
        for doc in [&journal, &canvas] {
            assert!(doc.files[0].image);
            assert_eq!(hash(&doc.files[0].data), png[depth]);
        }
        let total = 18 - depth * 3;
        assert!(notes[0].plain.contains(&format!("{total} км")));
        assert_eq!(first_total(&journal), total.to_string());
        assert_eq!(first_total(&canvas), (10 - depth).to_string());
        let Block::Drawing(strokes) = &journal.blocks[4] else {
            panic!("missing drawing")
        };
        assert_eq!(strokes.items.len(), 5);
        assert_eq!(journal.files[1].name, "route.csv");
        assert_eq!(
            journal.files[1].data.as_ref(),
            format!("Участок,км\nМаяк,4\nБухта,{}\n", total - 4).as_bytes()
        );
    }
    assert_eq!(fs::read_to_string(path).unwrap(), source);
}

// Synthetic isolated archives for invalid inputs and branched history.
struct Archive {
    root: PathBuf,
    graph: PathBuf,
    lineage: String,
}

impl Archive {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "videron-history-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let lineage = hash("journal");
        let graph = root.join(".videron-sync").join(&lineage);
        for kind in ["objects", "revisions"] {
            fs::create_dir_all(graph.join(kind)).unwrap();
        }
        Self {
            root,
            graph,
            lineage,
        }
    }
    fn put(&self, kind: &str, data: Value) -> String {
        let raw = data.to_string();
        let id = hash(format!("{}/{kind}/{raw}", self.lineage));
        fs::write(self.graph.join(kind).join(format!("{id}.json")), raw).unwrap();
        id
    }
    fn entry(&self, name: &str, parents: &[String]) -> String {
        let title = self.put("objects", json!({"value":name}));
        let empty = self.put("objects", json!({"value":null}));
        self.put(
            "revisions",
            json!({"parents":parents,"lists":{"areas":[],"notes":[]},
            "values":{"name":title,"selection":empty}}),
        )
    }
    fn open(&self, id: &str) -> History {
        let source=json!({"format":"videron.space","version":1,"space":{"name":"Журнал","areas":[],"notes":[],
            "_videronSync":{"head":id,"lineage":self.lineage}}}).to_string();
        let path = self.root.join("Videron.space");
        fs::write(&path, &source).unwrap();
        History::from_document(&path, &source).unwrap().unwrap()
    }
    fn item(&self, archive: Value) -> (History, String) {
        let id = self.put("objects", archive);
        let head = self.put(
            "revisions",
            json!({"parents":null,"lists":{"areas":[],"notes":[]},
            "values":{"name":id}}),
        );
        (self.open(&head), id)
    }
}

impl Drop for Archive {
    fn drop(&mut self) {
        if self.root.parent() == Some(std::env::temp_dir().as_path()) {
            fs::remove_dir_all(&self.root).unwrap();
        }
    }
}

#[test]
fn merge_both_branches_once_and_only_ancestors() {
    let a = Archive::new();
    let first = a.entry("Есть", &[]);
    let mut branches = [
        a.entry("Слева", std::slice::from_ref(&first)),
        a.entry("Справа", std::slice::from_ref(&first)),
    ];
    branches.sort();
    let head = a.entry("Вместе", &branches);
    let _orphan = a.entry("Не входит в историю", &[]);
    let history = a.open(&head);
    let list = history.list().unwrap();
    assert_eq!(list.warning, None);
    assert_eq!(
        list.revisions.iter().map(|r| r.depth).collect::<Vec<_>>(),
        [0, 1, 1, 2]
    );
    assert_eq!(list.revisions[0].parents, branches);
    assert_eq!(list.revisions[3].id, first);
    let json: Value = serde_json::from_str(&history.read(&list.revisions[3]).unwrap()).unwrap();
    assert_eq!(json.get("selection"), Some(&Value::Null));
    assert_eq!(json["name"], "Есть");

    let missing = a
        .graph
        .join("revisions")
        .join(format!("{}.json", branches[0]));
    fs::remove_file(missing).unwrap();
    let partial = history.list().unwrap();
    assert!(partial.warning.is_some());
    assert_eq!(partial.revisions.len(), 3);
    assert_eq!(partial.revisions[2].id, first);
    assert!(history.read(&list.revisions[1]).is_err());
    assert!(history.read(&list.revisions[2]).is_ok());
}

#[test]
fn missing_changed_or_encrypted_records_are_not_presented_as_history() {
    let a = Archive::new();
    let (history, id) = a.item(json!({"value":"Север"}));
    let entry = history.list().unwrap().revisions.remove(0);
    let object = a.graph.join("objects").join(format!("{id}.json"));
    fs::write(&object, br#"{"value":"changed"}"#).unwrap();
    assert!(history.read(&entry).is_err());
    fs::remove_file(&object).unwrap();
    assert!(history.read(&entry).is_err());
    // Listing needs only the manifest, not the note payload.
    assert!(history.list().is_ok());
    let manifest = a.graph.join("revisions").join(format!("{}.json", entry.id));
    fs::write(
        &manifest,
        br#"{"vault":"videron.space.sync","data":"locked"}"#,
    )
    .unwrap();
    assert!(history.list().unwrap_err().contains("зашифрована"));
    assert!(history.read(&entry).is_err());
    fs::write(&manifest, br#"{"parents":null,"values":{},"lists":{}}"#).unwrap();
    assert!(history.list().is_err());
    fs::write(
        a.root.join("Videron.space"),
        br#"{"vault":"videron.space"}"#,
    )
    .unwrap();
    assert!(history.read(&entry).unwrap_err().contains("изменился"));
}

#[test]
fn malformed_chunks_or_injected_json_never_become_workspace_fields() {
    let a = Archive::new();
    let chunk = a.put("objects", json!("Привет"));
    let bad = a.put("objects", json!({"obj":4}));
    for archive in [
        json!({"refs":[chunk],"text":["", ""],"size":1}),
        json!({"refs":[chunk],"text":["", ""],"size":4294967296u64}),
        json!({"refs":[chunk],"text":[""],"size":14}),
        json!({"refs":[chunk],"text":["",",\"q\":0"],"size":20}),
        json!({"refs":[bad],"text":["", ""],"size":9}),
        json!({"refs":["../elsewhere"],"text":["", ""],"size":9}),
        json!({"refs":[chunk],"text":["", ""],"size":14,"value":null}),
    ] {
        let (history, _) = a.item(archive);
        let entry = history.list().unwrap().revisions.remove(0);
        assert!(history.read(&entry).is_err());
    }
}

#[test]
fn sync_metadata_never_supplies_paths_and_rejects_bad_parents() {
    let path = Path::new("Videron.space");
    let new = json!({"_videronSync":{"lineage":hash("x")}});
    assert!(
        History::from_document(path, &new.to_string())
            .unwrap()
            .is_none()
    );
    assert!(History::from_document(path, &json!({"vault":null}).to_string()).is_err());
    for id in [
        "../folder".to_owned(),
        "D:\\folder".to_owned(),
        "A".repeat(64),
        "z".repeat(64),
    ] {
        let document = json!({"_videronSync":{"lineage":id,"head":hash("x")}});
        assert!(History::from_document(path, &document.to_string()).is_err());
    }
    let a = Archive::new();
    let mut parents = [hash("a"), hash("b")];
    parents.sort();
    parents.reverse();
    let rev = a.entry("bad", &parents);
    assert!(a.open(&rev).list().is_err());
    let rev = a.entry("bad", &[hash("a"), hash("a")]);
    assert!(a.open(&rev).list().is_err());
}

#[test]
fn reject_redirected_archive_directory() {
    let a = Archive::new();
    let rev = a.entry("Оригинал", &[]);
    let history = a.open(&rev);
    let graph = a.root.join(".videron-sync");
    let moved = a.root.join("moved");
    fs::rename(&graph, &moved).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&moved, &graph).unwrap();
    #[cfg(windows)]
    if let Err(e) = std::os::windows::fs::symlink_dir(&moved, &graph) {
        // Windows without developer mode can deny symlink creation.
        if e.raw_os_error() == Some(1314) {
            return;
        }
        panic!("{e}");
    }
    assert!(history.list().is_err());
}

#[test]
fn diff_uses_note_record_multisets_without_opening_note_files() {
    let a = Archive::new();
    let x = hash("one");
    let y = hash("two");
    let z = hash("three");
    let title = hash("name");
    let mut parents = vec![];
    for notes in [
        json!([]),
        json!([x, x]),
        json!([x, y, z]),
        json!([x, z]),
        json!([y, x]),
        json!([x, y]),
    ] {
        let id = a.put(
            "revisions",
            json!({"parents":parents,"lists":{"areas":[],"notes":notes},"values":{"name":title}}),
        );
        parents = vec![id];
    }
    let history = a.open(&parents[0]);
    let list = history.list().unwrap();
    assert_eq!(
        list.revisions
            .iter()
            .map(|r| r.different)
            .collect::<Vec<_>>(),
        [0, 0, 1, 1, 1, 2]
    );
}

#[test]
fn earlier_plaintext_of_a_now_locked_note_stays_hidden() {
    let a = Archive::new();
    let title = a.put("objects", json!({"value":"Старый проект"}));
    let note = a.put(
        "objects",
        json!({"value":{"id":"a","x":42,"y":100,"title":"sensitive",
        "plain":"sensitive","body":[{"type":"image","src":"sensitive"}]}}),
    );
    let public = a.put("objects", json!({"value":{"id":"b","title":"Публичная"}}));
    let earlier = a.put(
        "revisions",
        json!({"parents":null,"values":{"name":title},
        "lists":{"areas":[],"notes":[note,public]}}),
    );
    let locked = a.put("objects", json!({"value":{"id":"a","sealed":"locked"}}));
    let head = a.put(
        "revisions",
        json!({"parents":[earlier],"values":{"name":title},
        "lists":{"areas":[],"notes":[locked,public]}}),
    );
    let json=json!({"name":"Сегодня","notes":[{"id":"a","sealed":"locked"},{"id":"b","title":"Публичная"}],
        "_videronSync":{"head":head,"lineage":a.lineage}}).to_string();
    let path = a.root.join("Videron.space");
    fs::write(&path, &json).unwrap();
    let history = History::from_document(&path, &json).unwrap().unwrap();
    let list = history.list().unwrap();
    let text = history.read(&list.revisions[1]).unwrap();
    assert!(!text.contains("sensitive"));
    let workspace = legacy_workspace::read(&text).unwrap();
    let notes = &workspace.maps[0].scene.nodes;
    assert_eq!(notes[0].pos.x, 42.);
    assert_eq!(notes[0].title, "Зашифрованная заметка");
    assert!(!workspace.documents.contains_key("a"));
    assert_eq!(notes[1].title, "Публичная");
    let mut other = list.revisions[1].clone();
    other.id = list.revisions[0].id.clone();
    assert!(history.read(&other).is_err());
}
