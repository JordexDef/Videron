//! Use the same on-disk documents, overlay and undo receipt as the map.
use super::*;
use std::fs;

fn sample(root: &Path) -> OpenFile {
    let path = root.join("Videron.space");
    let body = json!([
        {"type":"paragraph","runs":[{"text":"Heading","bold":true}]},
        {"type":"image","src":"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="},
        {"type":"attachment","name":"raw.bin","data":"AAH/"},
        {"type":"drawing","board":{"version":2,"elements":[
            {"id":"table","type":"table","cells":{"A1":"42","B1":"=A1*2"}},
            {"id":"frame","type":"rect","x":16,"y":50,"w":100,"h":60}
        ]}}
    ]);
    let notes = json!([
        {"id":"a","title":"Text","body":body,"bodyVersion":1,"links":["b","e"],"tags":["tag"],
            "appearance":{"color":"#4040ff","shape":"square"},"pinned":true,"opens":23,
            "custom":{"opaque":1},"x":0,"y":0},
        {"id":"b","title":"Sketch","type":"canvas","body":[],"links":["a"],"tags":[],
            "board":{"version":2,"elements":[{"type":"path","points":[[10,12],[0,30]]}]},"x":100,"y":50},
        {"id":"c","title":"Quick","type":"quick","links":[],"tags":[],"x":200,"y":0,
            "body":[{"id":"first","type":"paragraph","created":125,"runs":[{"text":"Captured"}]}]},
        {"id":"d","title":"Rows","type":"data","dataLanguage":"csv","dataText":"A,B\r\n1,2\r\n",
            "dataHasHeader":true,"links":[],"tags":[],"body":[],"x":300,"y":50},
        {"id":"e","title":"Outside","body":[],"links":["a"],"tags":[],"x":400,"y":0}
    ]);
    let doc = json!({"format":"videron.space","version":1,"space":{
        "name":"Scratch","areas":[{"id":"folder","name":"Destination"}],"notes":notes
    }});
    fs::write(&path, doc.to_string()).unwrap();
    Store::open(&path, None).unwrap()
}

#[test]
fn paste_all_kinds_captures_full_content_and_remaps_only_internal_links() {
    let dir = tempfile::tempdir().unwrap();
    let mut source = sample(dir.path());
    let nodes = &source.file.maps[0].scene.nodes;
    let original = source.store.note("a").unwrap().clone();
    let copies = source.store.copy_notes(&nodes[..4], |_| None).unwrap();
    assert_eq!(copies.count(), 4);
    // Change the source between Ctrl+C and Ctrl+V. The pasted body, title
    // and links should still be those of the original snapshot.
    source.store.edit_note("a", "Revised", &[]).unwrap();
    source.store.set_link("a", "b", false).unwrap();
    source
        .store
        .flush(&Layout::capture(&source.file.maps))
        .unwrap();
    let paste = source
        .store
        .prepare_paste(copies, "folder".into(), p(-250., 25.), |_| None)
        .unwrap();
    let (done, undo) = source.store.paste_notes(paste).unwrap();
    assert_eq!(undo.pasted_into(), Some("folder"));
    assert_eq!(undo.note_count(), 4);
    assert!(done.store.can_undo_import(&undo));

    let reopened = Store::open(source.store.path(), None).unwrap();
    assert!(!reopened.store.can_undo_import(&undo));
    let added = &reopened.file.maps[1].scene.nodes;
    assert_eq!(added.len(), 4);
    for (old, new) in nodes.iter().zip(added) {
        assert_ne!(old.id, new.id);
        assert_eq!(old.title, new.title);
        assert_eq!(old.appearance, new.appearance);
        let offset_error = (old.pos - nodes[0].pos) - (new.pos - added[0].pos);
        assert!(offset_error.norm2() < 0.001 * 0.001);
        let rec = reopened.store.note(&new.id).unwrap();
        assert_eq!(rec["areaId"], "folder");
        assert_eq!(rec["pinned"], false);
        assert_eq!(rec["opens"], 0);
        let expected = if old.id == "a" {
            &original
        } else {
            source.store.note(&old.id).unwrap()
        };
        for k in [
            "type",
            "custom",
            "body",
            "tags",
            "board",
            "dataLanguage",
            "dataText",
            "dataHasHeader",
        ] {
            assert_eq!(rec[k], expected[k], "{k}");
        }
    }
    let text = reopened.store.editor_note(&added[0].id).unwrap();
    assert_eq!(text["links"], json!([added[1].id, "e"]));
    assert_eq!(
        reopened.store.editor_note(&added[1].id).unwrap()["links"],
        json!([added[0].id])
    );
    assert_eq!(reopened.store.note("e").unwrap()["links"], json!(["a"]));
    assert!(reopened.store.editor_note(&added[2].id).is_some());
    assert!(reopened.store.data_note(&added[3].id).is_some());

    let undone = done.store.undo_import(&undo).unwrap();
    assert_eq!(undone.store.current_space().notes, 5);
    assert!(undone.file.maps[1].scene.nodes.is_empty());
    assert_eq!(undone.store.editor_note("a").unwrap()["title"], "Revised");
    assert_eq!(undone.store.note("a").unwrap()["links"], json!(["e"]));
    assert!(!undone.store.can_undo_import(&undo));
}

#[test]
fn single_paste_is_repeatable_but_undo_never_discards_later_edits() {
    let dir = tempfile::tempdir().unwrap();
    let file = sample(dir.path());
    let snapshot = file
        .store
        .copy_notes([&file.file.maps[0].scene.nodes[0]], |_| None)
        .unwrap();
    let insert = |s: &Store, x| {
        let paste = s
            .prepare_paste(snapshot.clone(), String::new(), p(x, 101.), |_| None)
            .unwrap();
        s.paste_notes(paste).unwrap()
    };
    let (first, original) = insert(&file.store, 501.);
    let (mut second, current) = insert(&first.store, 601.);
    let a = &first.file.maps[0].scene.nodes.last().unwrap().id;
    let b = second.file.maps[0].scene.nodes.last().unwrap();
    assert_ne!(*a, b.id);
    assert_eq!(b.pos, p(601., 101.));
    assert!(second.store.undo_import(&original).is_err());
    assert!(second.store.can_undo_import(&current));
    second.store.rename(&b.id, None, "Edited").unwrap();
    assert!(second.store.undo_import(&current).is_err());
    second
        .store
        .flush(&Layout::capture(&second.file.maps))
        .unwrap();
    assert!(second.store.undo_import(&current).is_err());
    let checked = Store::open(file.store.path(), None).unwrap();
    assert_eq!(checked.store.public_title(a), Some("Text"));
    assert_eq!(checked.store.public_title(&b.id), Some("Edited"));
}

#[test]
fn wrong_destination_or_stale_writer_rejects_the_whole_paste() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    let file = sample(left.path());
    let foreign = sample(right.path());
    let nodes = &file.file.maps[0].scene.nodes;
    assert!(file.store.copy_notes(&nodes[..0], |_| None).is_err());
    assert!(
        file.store
            .copy_notes([&nodes[1], &nodes[1]], |_| None)
            .is_err()
    );
    let copies = file.store.copy_notes(&nodes[..2], |_| None).unwrap();
    let prepare = |store: &Store, folder: &str| {
        store.prepare_paste(copies.clone(), folder.to_owned(), Pos::default(), |_| None)
    };
    let before = fs::read(file.store.path()).unwrap();
    assert!(prepare(&foreign.store, "").is_err());
    assert!(
        foreign
            .store
            .paste_notes(prepare(&file.store, "").unwrap())
            .is_err()
    );
    assert_eq!(fs::read(foreign.store.path()).unwrap(), before);
    assert!(
        file.store
            .paste_notes(prepare(&file.store, "deleted").unwrap())
            .is_err()
    );
    assert_eq!(fs::read(file.store.path()).unwrap(), before);
    let queued = prepare(&file.store, "").unwrap();
    let writer = Store::open(file.store.path(), None).unwrap();
    writer
        .store
        .create_note("Concurrent", "", None, 0., 0.)
        .unwrap();
    let changed = fs::read(file.store.path()).unwrap();
    assert_ne!(changed, before);
    assert!(file.store.paste_notes(queued).is_err());
    assert_eq!(fs::read(file.store.path()).unwrap(), changed);
}

fn assert_no_secrets(bytes: &[u8]) {
    for marker in [
        "copy-private-title",
        "copy-private-account",
        "copy-private-login",
        "copy-private-secret",
    ] {
        assert!(memchr::memmem::find(bytes, marker.as_bytes()).is_none());
    }
}

fn check_disk(path: &Path) {
    for entry in fs::read_dir(path).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            check_disk(&path);
        } else {
            assert_no_secrets(&fs::read(path).unwrap());
        }
    }
}

#[test]
fn private_copies_require_access_again_and_reseal_credentials_for_the_new_id() {
    const PW: &str = "temporary-copy-test-pass";
    let dir = tempfile::tempdir().unwrap();
    let file = sample(dir.path());
    let layout = Layout::capture(&file.file.maps);
    let public = file
        .store
        .copy_notes([&file.file.maps[0].scene.nodes[0]], |_| None)
        .unwrap();
    let queued = file
        .store
        .prepare_paste(public, String::new(), Pos::default(), |_| None)
        .unwrap();
    let mut locked = file.store.protect_note("a", PW, &layout).unwrap();
    assert!(locked.store.paste_notes(queued).is_err());
    let nodes = &locked.file.maps[0].scene.nodes;
    assert!(locked.store.copy_notes(&nodes[..2], |_| None).is_err());
    let mut clear = locked.store.unlock("a", PW).unwrap();
    let stale = clear.access();
    let credentials = json!({"type":"credentials","entries":[
        {"id":"row","resource":"copy-private-account","login":"copy-private-login","password":"copy-private-secret"}
    ]});
    locked
        .store
        .edit_private_note(
            &mut clear,
            "copy-private-title",
            std::slice::from_ref(&credentials),
        )
        .unwrap();
    locked
        .store
        .flush(&Layout::capture(&locked.file.maps))
        .unwrap();
    assert!(
        locked
            .store
            .copy_notes(&nodes[..2], |_| Some(stale.clone()))
            .is_err()
    );
    let copies = locked
        .store
        .copy_notes(&nodes[..2], |_| Some(clear.access()))
        .unwrap();
    assert!(copies.items[0].private);
    for item in &copies.items {
        assert_no_secrets(&item.bytes);
    }
    let prepare = |access: Option<NoteAccess>| {
        locked
            .store
            .prepare_paste(copies.clone(), "folder".into(), Pos::default(), |_| {
                access.clone()
            })
    };
    assert!(prepare(None).is_err());
    assert!(
        prepare(Some(stale))
            .and_then(|p| locked.store.paste_notes(p))
            .is_err()
    );
    let paste = prepare(Some(clear.access())).unwrap();
    let another_session = Store::open(file.store.path(), None).unwrap();
    assert!(another_session.store.paste_notes(paste).is_err());
    let paste = prepare(Some(clear.access())).unwrap();
    let (done, undo) = locked.store.paste_notes(paste).unwrap();
    check_disk(dir.path());
    let opened = Store::open(file.store.path(), None).unwrap();
    let moved = &opened.file.maps[1].scene.nodes;
    assert_eq!(moved.len(), 2);
    let id = moved[0].id.as_str();
    assert!(moved[0].locked && opened.store.protected(id));
    assert!(opened.store.editor_note(id).is_none());
    assert!(opened.store.reopen_note(id, &clear.access()).is_err());
    assert_ne!(
        opened.store.note("a").unwrap()["sealed"],
        opened.store.note(id).unwrap()["sealed"]
    );
    let copy = opened.store.unlock(id, PW).unwrap();
    assert_eq!(copy.id(), id);
    assert_eq!(copy.title(), "copy-private-title");
    let record = copy.editor_note().unwrap();
    assert_eq!(record["body"][0], credentials);
    assert_eq!(record["links"], json!([moved[1].id, "e"]));
    assert_eq!(
        opened.store.note(&moved[1].id).unwrap()["links"],
        json!([id])
    );
    let undone = done.store.undo_import(&undo).unwrap();
    assert!(undone.store.note(id).is_err());
    assert!(undone.store.protected("a"));
    check_disk(dir.path());
}
