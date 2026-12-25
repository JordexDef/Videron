use super::*;
use crate::p;

fn open(doc: Value) -> (tempfile::TempDir, OpenFile) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.json");
    std::fs::write(&path, doc.to_string()).unwrap();
    (dir, Store::open(&path, None).unwrap())
}

#[test]
fn metadata_is_an_allowlist_and_quick_is_only_openable() {
    let (_dir, opened) = open(json!({
        "areas":[{"id":"shelf","name":"Shelf","color":"#888888","folderPath":"hidden"}],
        "notes":[
            {"id":"one","title":"First","type":"canvas","plain":"hidden",
             "appearance":{"shape":"square","color":"#ABCDEF","extension":"hidden"},
             "areaId":"shelf","tags":["#One","one",""],"links":["hidden","two","two","missing"],
             "x":11,"y":22,"weight":5,"opens":3,"pinned":true},
            {"id":"hidden","sealed":null},
            {"id":"two","title":"Second","type":"quick","opens":-1,"weight":-5,"plain":"hidden"},
            {"id":"data","type":"data","dataText":"hidden","dataLanguage":"json"}
        ]
    }));
    let store = &opened.store;
    let data = store.extension_snapshot(&opened.file.maps).unwrap();
    assert_eq!(
        data["areas"],
        json!([{"id":"shelf","name":"Shelf","color":"#888888","parentId":null}])
    );
    assert_eq!(
        data["notes"][0],
        json!({
            "id":"one","title":"First","type":"canvas","appearance":{"shape":"square","icon":null,"color":"#abcdef"},
            "areaId":"shelf","tags":["one"],"links":["two"],"x":11,"y":22,"weight":5,"opens":3,"pinned":true
        })
    );
    assert_eq!(data["notes"][1]["type"], "text");
    assert_eq!(data["notes"][1]["opens"], 0);
    assert_eq!(data["notes"][1]["weight"], 0);
    assert_eq!(data["notes"][2]["type"], "data");
    assert!(!data.to_string().contains("hidden"));
    assert!(store.extension_visible("two"));
    assert_eq!(store.extension_note_type("two"), None);
    assert!(store.extension_read("two").is_err());
    assert!(store.extension_append_body("two", "x").is_err());
}

#[test]
fn snapshots_include_unsaved_edits_moves_renames_and_deletions() {
    let (_dir, mut opened) = open(json!({
        "version":3,"active":"a","spaces":{
            "a":{"areas":[{"id":"sub","name":"Before"}],"notes":[
                {"id":"n","title":"Old","links":["gone"]},{"id":"gone"}]},
            "b":{"notes":[{"id":"other"}],"areas":[]}
        }
    }));
    let maps = &mut opened.file.maps;
    let store = &mut opened.store;
    let mut node = maps[0].scene.nodes.remove(0);
    node.pos = p(-22., 3.);
    node.appearance.color = Some(0x33aaff);
    node.pinned = true;
    maps[1].scene.nodes.push(node);
    maps[1].title = "Renamed".into();
    maps[0].scene.nodes.clear();
    store.set_deleted(&["gone".to_owned()], true).unwrap();
    store
        .edit_note(
            "n",
            "Draft",
            &[json!({"type":"paragraph","runs":[{"text":"#New"}]})],
        )
        .unwrap();
    let data = store.extension_snapshot(maps).unwrap();
    assert_eq!(items(&data["notes"]).len(), 1);
    assert_eq!(data["areas"][0]["name"], "Renamed");
    let note = &data["notes"][0];
    assert_eq!(note["title"], "Draft");
    assert_eq!(note["tags"], json!(["new"]));
    assert_eq!(note["areaId"], "sub");
    assert_eq!(note["appearance"]["color"], "#33aaff");
    assert_eq!(note["x"].as_f64(), Some(-22.));
    assert_eq!(note["y"].as_f64(), Some(3.));
    assert_eq!(note["pinned"], true);
    assert_eq!(note["links"], json!([]));
    assert_eq!(store.extension_read("n").unwrap()["text"], "#New");
    assert!(store.extension_read("other").is_err());
    assert!(store.extension_read("gone").is_err());
}

#[test]
fn credentials_and_private_records_are_unavailable_even_with_plain_caches() {
    let (_dir, opened) = open(json!({"areas":[],"notes":[
        {"id":"ok","links":["sealed","locked","vault","pw","cred","nested","run","path"]},
        {"id":"sealed","sealed":"hidden","title":"hidden"},
        {"id":"locked","locked":true,"title":"hidden"},
        {"id":"vault","vault":{},"plain":"hidden"},
        {"id":"pw","password":"hidden"},
        {"id":"cred","tags":["hidden"],"plain":"hidden","body":[{"type":"credentials"}]},
        {"id":"nested","type":"canvas","plain":"hidden","board":{"elements":[
            {"type":"text","text":"hidden","body":[{"type":"credentials","entries":[{"password":"hidden"}]}]}]}},
        {"id":"run","plain":"hidden","body":[{"type":"paragraph","runs":[{"text":"hidden","sealed":true}]}]},
        {"id":"path","body":[{"type":"paragraph","runs":[{"text":"hidden","folderPath":"hidden"}]}]}
    ]}));
    let store = &opened.store;
    for id in [
        "sealed", "locked", "vault", "pw", "cred", "nested", "run", "path", "missing",
    ] {
        assert!(!store.extension_visible(id));
        assert_eq!(store.extension_note_type(id), None);
        assert!(store.extension_read(id).is_err());
        assert!(store.extension_append_body(id, "x").is_err());
    }
    let data = store.extension_snapshot(&opened.file.maps).unwrap();
    assert_eq!(items(&data["notes"]).len(), 1);
    assert_eq!(data["notes"][0]["links"], json!([]));
    assert!(!data.to_string().contains("hidden"));
}

#[test]
fn reads_rebuild_rich_text_and_canvas_but_use_the_full_data_source() {
    let (_dir, opened) = open(json!({"areas":[],"notes":[
        {"id":"t","title":"Title","plain":"stale","body":[
            {"type":"paragraph","runs":[{"text":"Folder","folderPath":"hidden"}]},
            {"type":"attachment","name":"hidden/file.txt","src":"hidden"}]},
        {"id":"c","type":"canvas","plain":"stale","board":{"elements":[
            {"type":"text","text":"stale","body":[{"type":"heading","runs":[{"text":"Label"}]}]},
            {"type":"rect","label":"Box"}]}},
        {"id":"d","type":"data","plain":"A","dataText":"A\r\n1"},
        {"id":"other","type":"future","plain":"hidden"}
    ]}));
    let store = &opened.store;
    assert_eq!(
        store.extension_read("t").unwrap(),
        json!({
            "id":"t","title":"Title","type":"text","text":"Folder\nfile.txt"
        })
    );
    assert_eq!(store.extension_read("c").unwrap()["text"], "Label\nBox");
    assert_eq!(store.extension_read("d").unwrap()["text"], "A\r\n1");
    assert!(store.extension_read("other").is_err());
    for id in ["c", "d", "other"] {
        assert!(store.extension_append_body(id, "x").is_err());
    }
}

#[test]
fn append_preserves_formatting_and_native_edit_rebuilds_metadata() {
    let blocks = json!([
        {"type":"heading","runs":[{"text":"#Title","bold":true}]},
        {"type":"image","src":"data:image/png;base64,AA=="},
        {"type":"code","text":"#Code"}
    ]);
    let (_dir, mut opened) = open(json!({"areas":[],"notes":[
        {"id":"one","title":"Data","body":blocks,"links":["two"],"extension":{"key":1}},
        {"id":"two","plain":"#Old\nLine 2"},
        {"id":"empty","body":[{"type":"paragraph","runs":[]}]},
        {"id":"styled","body":[{"type":"paragraph","runs":[],"listStyle":"task"}]}
    ]}));
    let store = &mut opened.store;
    let body = store.extension_append_body("one", "#New\r\nNext").unwrap();
    assert_eq!(&body[..3], items(&blocks));
    assert_eq!(
        body[3],
        json!({"type":"paragraph","runs":[{"text":"#New"}]})
    );
    assert_eq!(
        store.extension_append_body("two", "Line 3").unwrap().len(),
        3
    );
    assert_eq!(
        store.extension_append_body("empty", "First").unwrap().len(),
        1
    );
    assert_eq!(
        store
            .extension_append_body("styled", "First")
            .unwrap()
            .len(),
        2
    );
    let layout = Layout::capture(&opened.file.maps);
    assert!(!store.changed(&layout));
    store.edit_note("one", "Data", &body).unwrap();
    store.save(&layout).unwrap();
    let saved = Store::open(store.path(), None).unwrap().store;
    let note = saved.public_note("one").unwrap();
    let plain = "#Title\n\n#Code\n#New\nNext";
    assert_eq!(note["plain"], plain);
    assert_eq!(note["weight"], plain.len() + 300);
    assert_eq!(note["tags"], json!(["title", "new"]));
    assert_eq!(note["links"], json!(["two"]));
    assert_eq!(note["extension"], json!({"key":1}));
}

#[test]
fn create_uses_the_host_position_and_enforces_utf16_and_paragraph_limits() {
    let (_dir, opened) = open(json!({"areas":[{"id":"sub"}],"notes":[{"id":"n"}]}));
    let store = &opened.store;
    let max = "🦉".repeat(128 * 1024);
    let too_long = format!("{max}a");
    let too_many = "\n".repeat(4096);
    for text in [&too_long, &too_many] {
        assert!(store.extension_create("", text, None, 0., 0.).is_err());
        assert!(store.extension_append_body("n", text).is_err());
    }
    assert!(store.extension_append_body("n", "").is_err());
    assert!(store.extension_append_body("n", &max).is_ok());
    assert_eq!(
        store
            .extension_append_body("n", &"\n".repeat(4095))
            .unwrap()
            .len(),
        4096
    );
    assert!(
        store
            .extension_create(&"🦉".repeat(257), "", None, 0., 0.)
            .is_err()
    );
    let title = format!("{} #Plan", "a".repeat(506));
    assert!(store.create_note(&title, "", None, 0., 0.).is_err());
    let created = store
        .extension_create(&title, "<b>#One</b>\r\n\rEnd", Some("sub"), 18., -42.)
        .unwrap();
    let id = &created.file.maps[1].scene.nodes.last().unwrap().id;
    let saved = Store::open(store.path(), None).unwrap().store;
    let note = saved.public_note(id).unwrap();
    assert_eq!(note["title"], title);
    assert_eq!(note["plain"], "<b>#One</b>\n\nEnd");
    assert_eq!(note["body"][1], json!({"type":"paragraph","runs":[]}));
    assert_eq!(note["tags"], json!(["plan", "one"]));
    assert_eq!(note["areaId"], "sub");
    assert_eq!(note["x"].as_f64(), Some(18.));
    assert_eq!(note["y"].as_f64(), Some(-42.));
}

#[test]
fn read_limit_counts_title_and_non_bmp_characters() {
    let (_dir, mut opened) = open(json!({"areas":[],"notes":[
        {"id":"n","title":"🦉","plain":"x".repeat(MAX_READ - 2)}
    ]}));
    assert!(opened.store.extension_read("n").is_ok());
    opened.store.rename("n", None, "🦉A").unwrap();
    assert!(opened.store.extension_read("n").is_err());
}
