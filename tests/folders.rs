use std::collections::{BTreeMap, BTreeSet};

use videron_map::{Pos, Scene, folders, p};

#[test]
fn folders_keep_native_positions_counts_and_original_note_ids() {
    let maps = folders::demo();
    assert_eq!(maps.len(), 4);
    assert_eq!(maps[0].title, "Пример карты");
    assert_eq!(maps[0].markers.len(), 3);
    assert_eq!(maps[0].scene.nodes.len(), 4);
    assert_eq!(maps[0].scene.nodes[0].pos, p(-65., -124.));
    assert!(maps[0].scene.nodes.iter().all(|n| n.group.is_none()));
    let expected = [
        (
            "visual",
            "Визуальный язык",
            11,
            p(-245.41585, -51.90167),
            p(-245., -50.),
        ),
        (
            "research",
            "Исследования",
            7,
            p(221.66486, -81.03323),
            p(225., -80.),
        ),
        (
            "ideas",
            "Лаборатория идей",
            5,
            p(40.9954, 121.6547),
            p(47., 137.),
        ),
    ];
    for (marker, (id, title, count, anchor, center)) in maps[0].markers.iter().zip(expected) {
        let map = &maps[marker.target];
        assert_eq!(marker.title, title);
        assert_eq!(map.title, title);
        assert_eq!(marker.count, count);
        assert_eq!(map.scene.nodes.len(), count);
        assert!(
            map.scene
                .nodes
                .iter()
                .all(|n| n.group.as_deref() == Some(id))
        );
        assert!((marker.pos - anchor).norm2() < 1e-6);
        assert_eq!(map.scene.nodes[0].pos, center);
        assert!(map.scene.nodes[0].pinned);
    }
    let flat = Scene::demo();
    let mut ids = BTreeSet::new();
    for n in maps.iter().flat_map(|m| &m.scene.nodes) {
        assert!(ids.insert(&n.id));
        let original = flat.nodes.iter().find(|f| f.id == n.id).unwrap();
        assert_eq!(n.title, original.title);
        assert_eq!(n.plain, original.plain);
        assert_eq!(n.shape, original.shape);
        assert_eq!(n.r, original.r);
    }
    assert_eq!(ids.len(), flat.nodes.len());
}

#[test]
fn local_tag_sets_manual_edges_and_cross_folder_direction_survive_projection() {
    fn pair(a: &str, b: &str) -> (String, String) {
        (a.min(b).to_owned(), a.max(b).to_owned())
    }
    fn links(scene: &Scene) -> BTreeMap<(String, String), bool> {
        scene
            .links
            .iter()
            .map(|e| (pair(&scene.nodes[e.a].id, &scene.nodes[e.b].id), e.manual))
            .collect()
    }
    fn tags(scene: &Scene) -> BTreeSet<Vec<&str>> {
        scene
            .tag_sets
            .iter()
            .map(|set| set.iter().map(|&i| scene.nodes[i].id.as_str()).collect())
            .collect()
    }
    let maps = folders::demo();
    let flat = Scene::demo();
    let mut projected = BTreeMap::new();
    let mut projected_tags = BTreeSet::new();
    for map in &maps {
        projected_tags.extend(tags(&map.scene));
        projected.extend(links(&map.scene));
    }
    assert_eq!(projected_tags, tags(&flat));
    assert_eq!(projected.len(), 39);
    let cross: Vec<_> = maps
        .iter()
        .enumerate()
        .flat_map(|(index, m)| m.outgoing.iter().map(move |link| (index, link)))
        .collect();
    assert_eq!(cross.len(), 1);
    let (source, bridge) = cross[0];
    assert_eq!(source, 2);
    assert_eq!(bridge.target, 1);
    assert_eq!(bridge.from, "demo-1-0");
    assert_eq!(bridge.to, "demo-0-0");
    projected.insert(pair(&bridge.from, &bridge.to), true);
    assert_eq!(projected, links(&flat));
}

#[test]
fn fit_includes_markers_without_notes_and_preserves_a_childs_camera() {
    let mut maps = folders::demo();
    let viewport = p(880., 460.);
    let root = &mut maps[0];
    root.scene.nodes.clear();
    root.scene.links.clear();
    for (marker, at) in
        root.markers
            .iter_mut()
            .zip([p(-2000., 100.), p(100., 3000.), p(1500., -4000.)])
    {
        marker.pos = at;
    }
    root.fit(viewport);
    for marker in &root.markers {
        let at = root.scene.camera.screen(marker.pos);
        assert!(at.x.abs() + 30. <= viewport.x / 2.);
        assert!(at.y.abs() + 50. <= viewport.y / 2.);
    }
    assert_eq!(maps[1].scene.camera.center, Pos::default());
    maps[1].fit(viewport);
    assert!((maps[1].scene.camera.center - p(-245., -50.)).norm2() < 100.);
}

#[test]
fn a_drag_and_undo_stay_on_their_own_map() {
    let mut maps = folders::demo();
    let before = maps[1].scene.nodes[0].pos;
    let original_other = maps[2].scene.nodes[0].pos;
    maps[1].scene.press(before, false, false);
    maps[1].scene.release(before + p(100., 70.));
    assert!(maps[1].scene.can_undo());
    assert!(!maps[2].scene.can_undo());
    maps[2].scene.history(false);
    assert_eq!(maps[2].scene.nodes[0].pos, original_other);
    assert_ne!(maps[1].scene.nodes[0].pos, before);
    maps[1].scene.history(false);
    assert_eq!(maps[1].scene.nodes[0].pos, before);
}

#[test]
fn cross_link_becomes_local_and_keeps_its_direction_on_return() {
    let graph = folders::Projection::demo();
    let mut maps = folders::demo();
    let link = maps[2].outgoing[0].clone();
    let original = maps
        .iter()
        .map(|m| (m.scene.links.clone(), m.scene.tag_sets.clone()))
        .collect::<Vec<_>>();
    maps[2].scene.camera.center = p(1., 9.);
    let camera = maps[2].scene.camera;
    let mut node = maps[2].scene.nodes.remove(0);
    node.plain = "Changed while moving".into();
    node.selected = true;
    maps[1].scene.nodes.push(node);
    graph.rebuild(&mut maps);
    assert_eq!(maps[0].markers[0].count, 12);
    assert_eq!(maps[0].markers[1].count, 6);
    assert!(maps.iter().all(|m| m.outgoing.is_empty()));
    let visual = &maps[1].scene;
    assert!(
        visual
            .links
            .iter()
            .any(|e| e.manual && e.a == 0 && e.b == 11)
    );
    assert_eq!(visual.nodes[11].group.as_deref(), Some("visual"));
    assert!(visual.nodes[11].selected);
    assert_eq!(maps[2].scene.camera, camera);
    let node = maps[1].scene.nodes.pop().unwrap();
    maps[2].scene.nodes.insert(0, node);
    graph.rebuild(&mut maps);
    assert_eq!(maps[2].outgoing, [link]);
    assert_eq!(maps[2].scene.nodes[0].group.as_deref(), Some("research"));
    assert_eq!(maps[2].scene.nodes[0].plain, "Changed while moving");
    assert_eq!(maps[0].markers[0].count, 11);
    assert_eq!(maps[0].markers[1].count, 7);
    for (m, (links, tags)) in maps.iter().zip(original) {
        assert_eq!(m.scene.links, links);
        assert_eq!(m.scene.tag_sets, tags);
    }
}

#[test]
fn moved_marker_and_new_subfolder_get_current_owners_and_counts() {
    use videron_map::folders::{FolderMap, Marker};
    let graph = folders::Projection::demo();
    let mut maps = folders::demo();
    let child = maps.len();
    maps.push(FolderMap {
        id: "nested".into(),
        title: "Subfolder".into(),
        ..Default::default()
    });
    maps[3].markers.push(Marker {
        pinned: false,
        pos: p(25., 34.),
        title: "Subfolder".into(),
        target: child,
        count: 0,
    });
    let folder = maps[0].markers.remove(0);
    maps[child].markers.push(folder);
    let node = maps[0].scene.nodes.remove(1);
    maps[child].scene.nodes.push(node);
    graph.rebuild(&mut maps);
    assert_eq!(maps[0].markers[1].count, 6);
    assert_eq!(maps[3].markers[0].count, 2);
    assert_eq!(maps[child].markers[0].count, 11);
    assert_eq!(maps[child].scene.nodes[0].group.as_deref(), Some("nested"));
    assert!(maps[0].scene.links.is_empty());
    assert_eq!(maps[0].outgoing.len(), 1);
    assert_eq!(maps[0].outgoing[0].target, child);
    assert_eq!(maps[0].outgoing[0].from, "demo-loose-0");
    assert_eq!(maps[0].outgoing[0].to, "demo-loose-1");
    let node = maps[child].scene.nodes.pop().unwrap();
    maps[0].scene.nodes.push(node);
    graph.rebuild(&mut maps);
    assert_eq!(maps[3].markers[0].count, 1);
    assert!(maps[0].outgoing.is_empty());
    assert!(maps[0].scene.nodes.last().unwrap().group.is_none());
    assert!(
        maps[0]
            .scene
            .links
            .iter()
            .any(|e| e.manual && e.a == 0 && e.b == 3)
    );
}

#[test]
fn reorder_and_missing_endpoints_never_redirect_manual_links_or_tags() {
    fn tags(scene: &Scene) -> Vec<Vec<String>> {
        scene
            .tag_sets
            .iter()
            .map(|group| group.iter().map(|&i| scene.nodes[i].id.clone()).collect())
            .collect()
    }
    let mut maps = folders::demo();
    let graph = folders::Projection::demo();
    let original_tags = tags(&maps[2].scene);
    maps[0].scene.nodes.reverse();
    maps[2].scene.nodes.rotate_right(3);
    graph.rebuild(&mut maps);
    graph.rebuild(&mut maps);
    assert_eq!(maps[0].scene.links.len(), 1);
    assert_eq!(maps[0].scene.links[0].a, 2);
    assert_eq!(maps[0].scene.links[0].b, 3);
    assert_eq!(original_tags, tags(&maps[2].scene));
    assert_eq!(maps[2].outgoing.len(), 1);
    let removed = maps[1].scene.nodes.remove(0);
    graph.rebuild(&mut maps);
    assert!(maps.iter().all(|m| m.outgoing.is_empty()));
    assert!(
        tags(&maps[1].scene)
            .iter()
            .flatten()
            .all(|id| id != &removed.id)
    );
    assert!(maps[1].scene.links.iter().all(|e| e.a < 10 && e.b < 10));
    maps[1].scene.nodes.push(removed);
    graph.rebuild(&mut maps);
    assert_eq!(maps[2].outgoing.len(), 1);
    assert_eq!(maps[2].outgoing[0].to, "demo-0-0");
}

#[test]
fn fit_includes_an_empty_grid_on_a_blank_map() {
    let mut map = folders::FolderMap::default();
    let center = p(-1200., 500.);
    let grid = videron_map::grid::Grid::new(1, center, 8, 7);
    let half = p(grid.step.x * 4., grid.step.y * 3.5);
    map.grids.push(grid);
    let viewport = p(900., 620.);
    map.fit(viewport);
    assert_eq!(map.scene.camera.center, center);
    let edge = map.scene.camera.screen(center + half);
    assert!(edge.x < viewport.x * 0.5 && edge.y < viewport.y * 0.5);
}

#[test]
fn fit_reserves_the_frame_margin_for_the_entire_selection() {
    let mut maps = folders::demo();
    let map = &mut maps[3];
    map.frames.push(videron_map::board::FrameGroup {
        id: 9,
        ink: vec![],
        members: map.scene.nodes.iter().map(|n| n.id.clone()).collect(),
    });
    let (a, b) = map.frames[0].bounds(&map.scene.nodes).unwrap();
    let viewport = p(220., 200.);
    map.fit(viewport);
    assert!((map.scene.camera.center - (a + b) * 0.5).norm2() < 1e-6);
    let far = map.scene.camera.screen(b);
    assert!(far.x <= viewport.x * 0.39 + 0.001 && far.y <= viewport.y * 0.36 + 0.001);
}
