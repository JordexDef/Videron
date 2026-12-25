//! Synthetic old documents only. No desktop profile or folder access.
use serde_json::{Value, json};
use videron_map::{
    board::{Command, DropAt},
    directory::Directory,
    folders::FolderMap,
    legacy_workspace::{Loaded, read},
    p,
};

fn load(value: Value) -> Loaded {
    read(&value.to_string()).unwrap()
}

fn note<'a>(map: &'a FolderMap, id: &str) -> &'a videron_map::Node {
    map.scene.nodes.iter().find(|n| n.id == id).unwrap()
}

#[test]
fn raw_workspace_without_areas_opens_even_before_the_first_note() {
    let empty = load(json!({"notes":[],"areas":[]}));
    assert_eq!(empty.maps.len(), 1);
    assert!(empty.maps[0].scene.nodes.is_empty());
    assert!(!empty.board.can_undo());
    let loaded = load(json!({"areas":[],"notes":[{
        "id":"a","title":"Single","body":[],"links":[],"tags":[],"plain":"Legacy",
        "x":-11.75,"y":88,"pinned":true
    }]}));
    assert_eq!(loaded.maps.len(), 1);
    let root = &loaded.maps[0];
    assert!(root.id.is_empty() && root.markers.is_empty() && root.grids.is_empty());
    let n = note(root, "a");
    assert_eq!((n.title.as_str(), n.plain.as_str()), ("Single", "Legacy"));
    assert_eq!(n.pos, p(-11.75, 88.));
    assert!(n.pinned && n.group.is_none());
}

#[test]
fn missing_or_duplicate_identities_are_rejected_across_the_whole_workspace() {
    for bad in [
        json!({"areas":[],"notes":[{"title":"Missing"}]}),
        json!({"areas":[],"notes":[{"id":""}]}),
        json!({"areas":[{"id":"f"}],"notes":[{"id":"a"},{"id":"a","areaId":"f"}]}),
        json!({"areas":[{"name":"Missing"}],"notes":[]}),
        json!({"areas":[{"id":""}],"notes":[]}),
        json!({"areas":[{"id":"f"},{"id":"f","grid":{"rows":2,"cols":2}}],"notes":[]}),
    ] {
        assert!(read(&bad.to_string()).is_err(), "{bad}");
    }
}

#[test]
fn library_opens_only_the_active_inline_space_and_requires_a_known_version() {
    let workspace = json!({"areas":[],"notes":[{"id":"a","title":"Active"}]});
    for version in 1..=3 {
        let doc = json!({"version":version,"active":"personal","spaces":{
            "personal":workspace,
            "demo":{"areas":[],"notes":[{"id":"a","title":"Other"}]}
        }});
        let loaded = read(&format!("\u{feff}{doc}")).unwrap();
        assert_eq!(loaded.maps[0].scene.nodes.len(), 1);
        assert_eq!(note(&loaded.maps[0], "a").title, "Active");
    }
    for bad in [
        json!({"version":4,"active":"personal","spaces":{"personal":workspace}}),
        json!({"version":3,"active":"missing","spaces":{"personal":workspace}}),
        json!({"format":"videron.space","version":2,"space":workspace}),
        json!({"format":"other","version":1,"space":workspace}),
    ] {
        assert!(read(&bad.to_string()).is_err());
    }
}

#[test]
fn rejects_linked_folders_and_encrypted_documents_without_echoing_details() {
    let fake = json!({"notes":[{"id":"a","title":"private"}],"areas":[]});
    let reference = json!({"name":"A","folder":"private/example","encrypted":false});
    let library =
        json!({"version":3,"active":"linked","spaces":{"linked":reference,"personal":fake}});
    let error = read(&library.to_string()).err().unwrap();
    assert!(error.contains("ссылка на папку") && !error.contains("private"));
    for protected in [
        json!({"vault":"videron.space","version":1,"data":"private"}),
        json!({"format":"videron.space","version":1,"vault":"private","space":fake}),
        json!({"format":"videron.space","version":1,"space":{"vault":"private","notes":[],"areas":[]}}),
        json!({"version":3,"active":"a","spaces":{"a":{"encrypted":true,"name":"private","notes":[],"areas":[]}}}),
    ] {
        let error = read(&protected.to_string()).err().unwrap();
        assert!(error.contains("зашифрован") && !error.contains("private"));
    }
}

#[test]
fn sealed_notes_and_credential_mirrors_are_not_previewed_in_folders_or_on_grids() {
    let data = load(json!({
        "areas":[{"id":"f","name":"Folder"},{"id":"g","parentId":"f","grid":{"rows":1,"cols":1}}],
        "notes":[
            {"id":"a","areaId":"f","sealed":null,"title":"Do not show","mapLabel":"hidden","plain":"private","tags":["private"]},
            {"id":"b","areaId":"g","slot":0,"sealed":"ciphertext","title":"hidden","type":"data","dataText":"private","tags":["private"]},
            {"id":"c","areaId":"f","title":"Public","body":[{"type":"credentials","entries":[{"password":"private"}]}],"plain":"private"}
        ]
    }));
    let folder = &data.maps[1];
    assert_eq!(folder.scene.nodes.len(), 3);
    assert_eq!(folder.grids[0].slots[0].as_deref(), Some("b"));
    for id in ["a", "b"] {
        assert_eq!(note(folder, id).title, "Зашифрованная заметка");
    }
    assert!(folder.scene.nodes.iter().all(|n| n.plain.is_empty()));
    assert!(folder.scene.tag_sets.is_empty() && folder.scene.links.is_empty());
}

#[test]
fn empty_folders_and_broken_parents_stay_reachable_in_file_order() {
    let data = load(json!({"areas":[
        {"id":"child","name":"Empty","parentId":"parent","anchor":{"x":14,"y":-85}},
        {"id":"parent","name":"Parent","parentId":"missing","anchor":{"x":90,"y":11}},
        {"id":"one","name":"Loop","parentId":"two"},
        {"id":"two","name":"Other","parentId":"one"}
    ],"notes":[{"id":"loose","areaId":"missing"},{"id":"nested","areaId":"one"}]}));
    let maps = &data.maps;
    assert_eq!(
        maps.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        ["", "child", "parent", "one", "two"]
    );
    let dir = Directory::new(maps);
    assert_eq!(dir.path(1), [0, 2, 1]);
    assert_eq!(dir.path(3), [0, 4, 3]);
    let parent = maps[0].markers.iter().find(|m| m.target == 2).unwrap();
    assert_eq!(parent.pos, p(90., 11.));
    assert_eq!(parent.count, 1);
    assert_eq!(maps[2].markers[0].pos, p(14., -85.));
    assert_eq!(maps[2].markers[0].count, 0);
    assert_eq!(maps[0].scene.nodes[0].id, "loose");
    assert_eq!(note(&maps[3], "nested").group.as_deref(), Some("one"));
}

#[test]
fn nested_grids_share_the_nearest_folder_and_reserve_uncontested_seats_first() {
    let data = load(json!({"areas":[
        {"id":"parent","name":"Parent"},
        {"id":"outer","parentId":"parent","name":"Stage","grid":{
            "x":111,"y":-23,"rows":2,"cols":2,"spacing":76,"rowSpacing":44,"stages":["A","B"]}},
        {"id":"inner","parentId":"outer","name":"Slots","grid":{"x":500,"y":10,"rows":1,"cols":1}}
    ],"notes":[
        {"id":"busy","areaId":"inner","slot":0,"x":1,"y":1},
        {"id":"spill","areaId":"inner","slot":0},
        {"id":"first","areaId":"outer","slot":0},
        {"id":"last","areaId":"outer","slot":3,"appearance":{"radius":70}}
    ]}));
    assert_eq!(data.maps.len(), 2);
    assert!(data.maps[0].grids.is_empty());
    let map = &data.maps[1];
    assert_eq!(map.grids.len(), 2);
    let outer = map.grids.iter().find(|g| g.title == "Stage").unwrap();
    assert_eq!(outer.stages, ["A", "B"]);
    assert_eq!(
        outer.slots.iter().map(Option::as_deref).collect::<Vec<_>>(),
        [Some("first"), Some("spill"), None, Some("last")]
    );
    assert_eq!(note(map, "busy").pos, p(500., 10.));
    assert_eq!(note(map, "first").pos, p(111., -23.));
    assert_eq!(note(map, "spill").pos, p(187., -23.));
    let last = note(map, "last");
    assert_eq!(last.pos, p(187., 21.));
    assert_eq!(last.r, 70.);
    assert_eq!(map.scene.radius(last), outer.radius_limit());
}

#[test]
fn imported_links_and_tags_rebuild_on_transfer_and_return_in_one_undo() {
    let Loaded {
        mut maps,
        mut board,
        ..
    } = load(json!({"areas":[{"id":"f","name":"Folder"}],"notes":[
        {"id":"a","x":-99,"y":78,"links":["a","b","b","missing"],"tags":["#Meet","#MEET","#"]},
        {"id":"b","areaId":"f"},{"id":"c","areaId":"f","tags":["meet"]}
    ]}));
    let original = maps[0].outgoing.clone();
    assert_eq!(original.len(), 1);
    assert_eq!(
        (
            original[0].from.as_str(),
            original[0].to.as_str(),
            original[0].target
        ),
        ("a", "b", 1)
    );
    assert!(maps[1].scene.links.is_empty());
    maps[0].scene.nodes[0].selected = true;
    board
        .run(
            &mut maps,
            0,
            Command::Move {
                target: DropAt::Folder(1),
                leader: Some("a".into()),
            },
        )
        .unwrap();
    assert!(maps[0].outgoing.is_empty());
    assert_eq!(maps[0].markers[0].count, 3);
    let scene = &maps[1].scene;
    assert_eq!(scene.links.len(), 2);
    assert_eq!(scene.tag_sets.len(), 1);
    assert_eq!(scene.tag_sets[0].len(), 2);
    for (other, manual) in [("b", true), ("c", false)] {
        assert!(scene.links.iter().any(|e| {
            let pair = [scene.nodes[e.a].id.as_str(), scene.nodes[e.b].id.as_str()];
            pair.contains(&"a") && pair.contains(&other) && e.manual == manual
        }));
    }
    board.history(&mut maps, false).unwrap();
    assert!(!board.can_undo());
    assert_eq!(maps[0].outgoing, original);
    assert!(maps[1].scene.links.is_empty());
    assert_eq!(maps[0].markers[0].count, 2);
    assert_eq!(note(&maps[0], "a").pos, p(-99., 78.));
}

#[test]
fn releasing_from_nested_legacy_grids_returns_to_the_nearest_free_folder_or_root() {
    for with_parent in [false, true] {
        let mut areas = vec![];
        if with_parent {
            areas.push(json!({"id":"parent","name":"Folder"}));
        }
        areas.extend([
            json!({"id":"outer","parentId":with_parent.then_some("parent"),
                "name":"Outer","grid":{"x":111,"y":0,"rows":1,"cols":2}}),
            json!({"id":"inner","parentId":"outer","name":"Inner",
                "grid":{"x":500,"y":10,"rows":1,"cols":1}}),
        ]);
        let Loaded {
            mut board,
            mut maps,
            ..
        } = load(json!({"areas":areas,"notes":[
            {"id":"busy","areaId":"inner","slot":0},
            {"id":"other","areaId":"outer","slot":1}
        ]}));
        let page = usize::from(with_parent);
        let before = videron_map::save_layout::Layout::capture(&maps);
        let delta = p(125., 90.);
        let at = note(&maps[page], "busy").pos;
        let outer = maps[page]
            .grids
            .iter()
            .find(|g| g.title == "Outer")
            .unwrap()
            .slots
            .clone();
        maps[page]
            .scene
            .nodes
            .iter_mut()
            .find(|n| n.id == "busy")
            .unwrap()
            .selected = true;
        board
            .run(
                &mut maps,
                page,
                Command::Move {
                    target: DropAt::Free(delta),
                    leader: Some("busy".into()),
                },
            )
            .unwrap();
        assert_eq!(note(&maps[page], "busy").pos, at + delta);
        assert_eq!(
            maps[page]
                .grids
                .iter()
                .find(|g| g.title == "Outer")
                .unwrap()
                .slots,
            outer
        );
        assert!(
            maps[page]
                .grids
                .iter()
                .find(|g| g.title == "Inner")
                .unwrap()
                .slots[0]
                .is_none()
        );
        board.history(&mut maps, false).unwrap();
        assert!(before == videron_map::save_layout::Layout::capture(&maps));
        assert!(!board.can_undo());
    }
}
