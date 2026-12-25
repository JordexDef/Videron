use serde_json::json;
use videron_map::{
    legacy_content::{Block, Kind, Source},
    legacy_workspace, p,
};

#[test]
fn no_external_image_or_credential_is_read_as_a_public_attachment() {
    let v = json!({"id":"locked","sealed":null,"body":[{"type":"image","src":"data:image/png;base64,eg=="}]});
    assert!(Source::from_note(v).is_none());
    let v = json!({"body":[
        {"type":"heading","runs":[{"text":"Public"}]},
        {"type":"image","src":"https://example.invalid/track.jpg"},
        {"type":"image","src":"file:///test.png"},
        {"type":"image","src":"data:image/svg+xml;base64,eA=="},
        {"type":"attachment","data":"not base64","name":"broken"},
        {"type":"credentials","name":"hidden","data":"eg=="},
        {"type":"drawing","board":{"elements":[{"type":"image","sealed":{},"src":"data:image/png;base64,eA=="}]}},
        {"type":"attachment","name":"safe.txt","data":"SGk="}
    ]});
    let doc = Source::from_note(v).unwrap().open();
    assert_eq!(doc.files.len(), 1);
    assert_eq!(&*doc.files[0].data, b"Hi");
    assert!(
        doc.blocks[1..7]
            .iter()
            .all(|b| matches!(b, Block::Warning(_)))
    );
    assert!(matches!(doc.blocks[7], Block::File(0)));
}

#[test]
fn attachment_names_are_only_suggestions() {
    let v = json!({"body":[
        {"type":"attachment","name":"../dir\\бюджет\u{202e}.csv","data":"AA=="},
        {"type":"attachment","name":"CON.prn","data":""},
        {"type":"attachment","name":"..","data":"Cg=="},
        {"type":"image","alt":"../../","src":"DATA:IMAGE/png;base64,AQ=="}
    ]});
    let doc = Source::from_note(v).unwrap().open();
    assert_eq!(
        doc.files
            .iter()
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>(),
        ["бюджет.csv", "attachment", "attachment", "image.png"]
    );
    assert_eq!(doc.files[0].data[0], 0);
    assert!(doc.files[1].data.is_empty());
}

#[test]
fn data_is_tied_to_note_id_for_each_supported_library_schema() {
    let scene = json!({"areas":[],"notes":[{"id":"photo","body":[
        {"type":"paragraph","listStyle":"decimal","runs":[{"text":"One"}]},
        {"type":"paragraph","listStyle":"decimal","runs":[{"text":"Two"}]},
        {"type":"image","src":"data:image/png;base64,AQID"},
        {"type":"drawing","strokes":[{"tool":"pen","points":[[-4,3],[8,3]]}]}
    ]}]});
    for schema in 1..=3 {
        let file = json!({"version":schema,"active":"a","spaces":{"a":scene,"b":{"areas":[],"notes":[{"id":"other"}]}}});
        let l = legacy_workspace::read(&file.to_string()).unwrap();
        assert_eq!(l.documents.len(), 1);
        let doc = l.documents["photo"].open();
        assert_eq!(doc.blocks.len(), 3);
        assert!(matches!(&doc.blocks[0],Block::Text{text,..} if text=="1. One\n2. Two"));
        assert_eq!(&*doc.files[0].data, &[1, 2, 3]);
        let Block::Drawing(d) = &doc.blocks[2] else {
            panic!()
        };
        let e = &d.items[0];
        let Kind::Path { points, .. } = &e.kind else {
            panic!()
        };
        assert_eq!(e.at(points[0]), p(-4., 3.));
        assert_eq!(e.at(points[1]), p(8., 3.));
    }
}

#[test]
fn cross_block_formulas_survive_an_intervening_paragraph_and_legacy_drawing() {
    let doc=Source::from_note(json!({"body":[
        {"type":"drawing","board":{"elements":[{"type":"table","name":"Costs","cells":{"A1":"=Units!B1*2"}}]}},
        {"type":"paragraph","runs":[{"text":"Count"}]},
        {"type":"drawing","strokes":[{"tool":"rect","points":[[12,3],[6,9]]}]},
        {"type":"drawing","board":{"elements":[{"type":"table","name":"Units","cells":{"B1":"9"}}]}}
    ]})).unwrap().open();
    let Block::Drawing(d) = &doc.blocks[0] else {
        panic!()
    };
    let Kind::Table(t) = &d.items[0].kind else {
        panic!()
    };
    assert_eq!(t.cell(0, 0).text, "18");
}

#[test]
fn archived_drawings_tables_ids_and_references_survive_editor_save() {
    use videron_map::{save_layout::Layout, storage::Store};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("library.json");
    let original = json!([
        {"type":"drawing","board":{"version":1,"elements":[
            {"type":"table","id":"source","name":"Units","rows":4,"cols":3,
             "cells":{"A1":"3","A2":"7","B1":"=SUM(A1:A2)","B2":"=AVERAGE(A1:A2)"}}
        ]}},
        {"type":"drawing","board":{"version":1,"elements":[
            {"id":"shape","type":"rect","x":10,"y":12,"w":34,"h":60},
            {"id":"label","type":"text","text":"Подпись","x":17,"y":25},
            {"id":"summary","type":"table","name":"Summary","cells":{"A1":"=Units!B1","B1":"=Units!B2"}},
            {"id":"archive-chart","type":"chart","tableId":"summary","range":"A1:B1"}
        ]}},
        {"type":"drawing","strokes":[{"tool":"pen","points":[[-4,3],[8,3]]}]}
    ]);
    for version in 1..=3 {
        let project = json!({"version":version,"active":"a","spaces":{"a":{"areas":[],
            "notes":[{"id":"archive","body":original}]}}});
        std::fs::write(&path, project.to_string()).unwrap();
        let mut file = Store::open(&path, None).unwrap();
        let mut body = file.store.editor_note("archive").unwrap()["body"]
            .as_array()
            .unwrap()
            .clone();
        body.push(json!({"type":"paragraph","runs":[{"text":"After"}]}));
        file.store.edit_note("archive", "Updated", &body).unwrap();
        file.store.save(&Layout::capture(&file.file.maps)).unwrap();
        let reopened = Store::open(&path, None).unwrap();
        let note = reopened.store.editor_note("archive").unwrap();
        assert_eq!(note["body"].as_array().unwrap(), &body);
        let doc = Source::from_note(note.clone()).unwrap().open();
        let Block::Drawing(d) = &doc.blocks[0] else {
            panic!()
        };
        let Kind::Table(t) = &d.items[0].kind else {
            panic!()
        };
        assert_eq!(t.cell(0, 1).number, Some(10.));
        assert_eq!(t.cell(1, 1).number, Some(5.));
        let Block::Drawing(d) = &doc.blocks[1] else {
            panic!()
        };
        assert!(d.items.iter().any(|e| matches!(e.kind, Kind::Rect(_))));
        assert!(d.items.iter().any(|e| matches!(e.kind, Kind::Text)));
        let Kind::Table(t) = &d.items[2].kind else {
            panic!()
        };
        assert_eq!(t.cell(0, 0).number, Some(10.));
        assert_eq!(t.cell(0, 1).number, Some(5.));
        let Kind::Chart(c) = &d.items[3].kind else {
            panic!()
        };
        assert_eq!(c.series[0].1, [Some(10.), Some(5.)]);
        let Block::Drawing(d) = &doc.blocks[2] else {
            panic!()
        };
        let Kind::Path { points, .. } = &d.items[0].kind else {
            panic!()
        };
        assert_eq!(d.items[0].at(points[0]), p(-4., 3.));
    }
}
