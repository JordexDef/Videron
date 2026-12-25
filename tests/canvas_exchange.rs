use serde_json::{Value, json};
use videron_map::canvas_exchange::{export, import};

const PNG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

fn board() -> Value {
    json!({"version":2,"background":"#181818","elements":[
        {"id":"shape","type":"rect","x":0,"y":0,"w":100,"h":60,"rounded":true,"angle":0,"groupIds":["ab"],"label":"Start","labelColor":"#abcdef","fill":"#654321","strokeStyle":"dashed"},
        {"id":"edge","type":"arrow","x":100,"y":0,"w":120,"h":60,"points":[[0,0.5],[0.2,0],[0.6,1],[1,0.2]],"smoothPoints":[1],"startBinding":{"id":"shape","u":1,"v":0.5,"site":3}},
        {"id":"task","type":"text","x":-10,"y":80,"w":250,"h":120,"frameBackground":"none","frameBorder":"#454545","body":[
            {"type":"paragraph","listStyle":"task-choice","taskState":"cancelled","runs":[{"bold":true,"text":"Skip"}]},
            {"type":"paragraph","listStyle":"task","taskState":"done","runs":[{"text":"Work","folderPath":"D:/private/Work"}]},
            {"type":"paragraph","listStyle":"task","runs":[{"text":"Todo"}]}
        ]},
        {"id":"sheet","type":"table","x":340,"y":80,"w":400,"h":260,"name":"Data","rows":6,"cols":4,"headerRows":[0],"cells":{"A1":"4","A2":"=A1*2"}},
        {"id":"chart","type":"chart","x":840,"y":80,"w":320,"h":240,"tableId":"sheet","range":"A1:A2","chartType":"line"},
        {"id":"img","type":"image","x":-50,"y":-80,"w":40,"h":40,"src":PNG,"alt":"Icon"},
        {"id":"draw","type":"pen","x":-90,"y":-10,"w":80,"h":50,"points":[[1,0],[0.5,1],[0,0.3]],"strokeProfile":"freehand","pressures":[0.4,0.9,0.7]}
    ]})
}
fn encoded(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).unwrap()
}

fn verify(doc: &Value) {
    assert_eq!(doc["version"], 2);
    let list = doc["elements"].as_array().unwrap();
    let item = |id: &str| list.iter().find(|e| e["id"] == id).unwrap();
    assert_eq!(list.len(), 7);
    assert_eq!(item("shape")["label"], "Start");
    assert_eq!(item("shape")["labelColor"], "#abcdef");
    assert_eq!(item("shape")["strokeStyle"], "dashed");
    assert_eq!(item("edge")["startBinding"]["site"], 3);
    assert_eq!(item("edge")["smoothPoints"], json!([1]));
    assert_eq!(item("edge")["points"].as_array().unwrap().len(), 4);
    assert_eq!(item("task")["body"][0]["taskState"], "cancelled");
    assert_eq!(item("task")["body"][1]["taskState"], "done");
    assert_eq!(item("task")["frameBorder"], "#454545");
    assert_eq!(item("sheet")["cells"]["A2"], "=A1*2");
    assert_eq!(item("chart")["tableId"], "sheet");
    assert_eq!(item("img")["src"], PNG);
    assert_eq!(item("draw")["type"], "pen");
    assert_eq!(item("draw")["points"][0][0].as_f64(), Some(1.));
}
#[test]
fn editable_blocks_groups_curves_and_images_survive_scene_exchange() {
    let original = board();
    let raw = export(&original).unwrap();
    assert!(!std::str::from_utf8(&raw).unwrap().contains("private"));
    let scene: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(scene["type"], "excalidraw");
    assert_eq!(
        scene["elements"][3]["originalText"],
        "☒ Skip\n☑ Work\n☐ Todo"
    );
    assert_eq!(scene["elements"][0]["groupIds"], json!(["ab"]));
    assert_eq!(
        scene["elements"][0]["boundElements"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        scene["elements"][4]["customData"]["videronSheet"]["rows"],
        6
    );
    verify(&import(&raw).unwrap());
    assert_eq!(original, board());
}
#[test]
fn external_edits_supersede_the_old_curve_and_rich_text() {
    let mut scene: Value = serde_json::from_slice(&export(&board()).unwrap()).unwrap();
    scene["elements"][2]["points"][1][1] = 25.into();
    scene["elements"][3]["originalText"] = "Changed externally".into();
    scene["elements"][2]["startBinding"] = json!({"elementId":"shape","gap":0,"focus":0});
    let doc = import(&encoded(&scene)).unwrap();
    let list = &doc["elements"];
    assert_eq!(list[1]["startBinding"]["site"], 3);
    assert!(list[1].get("smoothPoints").is_none());
    assert!(list[1]["points"].as_array().unwrap().len() > 4);
    assert!(list[2].get("body").is_none());
    assert_eq!(list[2]["text"], "Changed externally");
}
#[test]
fn refuse_partial_import_and_external_images() {
    use videron_map::canvas_exchange::preview;
    for raw in [
        "null",
        "true",
        "[]",
        "{}",
        r#"{"type":"excalidraw","version":2,"elements":{}}"#,
    ] {
        assert!(preview(raw.as_bytes()).is_err());
    }
    let scene: Value = serde_json::from_slice(&export(&board()).unwrap()).unwrap();
    for url in [
        "file:///D:/private",
        "https://example.org/i.png",
        "data:image/svg+xml;base64,YQ==",
        "data:image/png;base64,?",
        "data:image/png;base64,PHN2ZyB4bWxucz0i",
    ] {
        let mut bad = scene.clone();
        let file = bad["elements"][6]["fileId"].as_str().unwrap().to_owned();
        bad["files"][file]["dataURL"] = url.into();
        assert!(import(&encoded(&bad)).is_err());
        let (cover, partial) = preview(&encoded(&bad)).unwrap();
        assert!(partial);
        assert!(!cover.to_string().contains(url));
    }
    let mut bad = scene.clone();
    bad["elements"][1]["id"] = "shape".into();
    assert!(import(&encoded(&bad)).is_err());
    bad = scene.clone();
    bad["elements"][0]["type"] = "frame".into();
    assert!(import(&encoded(&bad)).is_err());
    bad = scene;
    bad["version"] = 3.into();
    assert!(import(&encoded(&bad)).is_err());
    assert!(import(b"{").is_err());
    let mut secret = board();
    secret["elements"][2]["body"][0]["type"] = "credentials".into();
    assert!(export(&secret).is_err());
}

#[test]
fn links_to_local_folders_share_their_labels_only() {
    let path = "C:\\Private\\Archive";
    let b = json!({"version":1,"elements":[
        {"type":"text","id":"a","x":0,"y":0,"w":80,"h":50,"folderPath":path},
        {"type":"text","id":"b","x":100,"y":0,"w":80,"h":50,"body":[{"type":"paragraph","runs":[{"folderPath":path,"text":path}]}]}
    ]});
    let raw = export(&b).unwrap();
    assert!(!std::str::from_utf8(&raw).unwrap().contains("Private"));
    let doc = import(&raw).unwrap();
    assert_eq!(doc["elements"][0]["text"], "Archive");
    assert_eq!(doc["elements"][1]["body"][0]["runs"][0]["text"], "Archive");
}

/// Optional input for tools/check-excalidraw.cjs. Synthetic notes only.
#[test]
#[ignore = "generates a local scene for the independent Excalidraw serializer"]
fn regenerate_external_editor_fixture() {
    let dir = std::path::Path::new(".local/excal-check");
    std::fs::create_dir_all(dir).unwrap();
    let raw = export(&board()).unwrap();
    assert!(!std::str::from_utf8(&raw).unwrap().contains("private"));
    std::fs::write(dir.join("source.excalidraw"), raw).unwrap();
}

#[test]
fn editor_0181_save_preserves_the_moved_table_and_remaining_blocks() {
    // Real restore() → newElementWith() → serializeAsJSON("local").
    let raw = include_bytes!("../fixtures/excalidraw-v0181.excalidraw");
    let board = import(raw).unwrap();
    let again = import(&export(&board).unwrap()).unwrap();
    for scene in [&board, &again] {
        verify(scene);
        let sheet = scene["elements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == "sheet")
            .unwrap();
        assert_eq!(sheet["x"].as_f64(), Some(377.0));
    }
}
