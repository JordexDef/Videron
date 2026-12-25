use super::*;
use core::prelude::v1::test;
use videron_map::folders::Marker;

fn marker(target: usize, pos: Pos) -> Marker {
    Marker {
        target,
        pos,
        title: String::new(),
        count: 0,
        pinned: false,
    }
}

fn pair() -> (FolderMap, Marks) {
    let mut map = FolderMap {
        scene: Scene::stress(2),
        ..Default::default()
    };
    let mut marks = Marks::default();
    for (i, n) in map.scene.nodes.iter_mut().enumerate() {
        n.r = 20.;
        n.pos = p(410., 160.) * if i == 0 { -1. } else { 1. };
        marks.nodes.insert((FOLDERS, i), i);
    }
    (map, marks)
}

#[test]
fn preserve_the_central_86_by_72_percent_including_note_edges() {
    let (mut map, marks) = pair();
    let view = p(1000., 500.);
    let frame = |map: &FolderMap| marks.frame(FOLDERS, map, None, view).unwrap();
    assert_eq!(frame(&map), map.scene.camera);
    map.scene.nodes[1].r += 1.;
    assert!(frame(&map).zoom < 1.);
    map.scene.camera = Camera {
        center: p(43., -17.),
        zoom: 0.69,
    };
    assert_eq!(frame(&map), map.scene.camera);
    map.scene.camera.center.x = -1500.;
    let recentered = frame(&map);
    assert_eq!(recentered.zoom, 0.69);
    assert!(recentered.center.norm2() < 1.);
}

#[test]
fn focusing_one_match_centres_its_seat_and_keeps_a_closer_zoom() {
    let (mut map, marks) = pair();
    let grid = videron_map::grid::Grid::new(13, p(400., 130.), 100, 100);
    let seat = grid.position(9999);
    map.scene.nodes[1].pos = seat;
    for (before, after) in [(0.04, 1.), (1., 1.), (2.1, 2.1)] {
        map.scene.camera.zoom = before;
        let target = marks.frame(FOLDERS, &map, Some(1), p(900., 540.)).unwrap();
        assert_eq!(
            target,
            Camera {
                center: seat,
                zoom: after
            }
        );
        assert_eq!(map.scene.count(), 0);
    }
}

#[test]
fn fit_mixed_results_with_full_and_compact_folder_icons_and_control_margins() {
    let (mut map, mut marks) = pair();
    marks.nodes.remove(&(FOLDERS, 1));
    marks.folders.insert(FOLDERS + 1, 1);
    map.scene.nodes[0].pos = p(-100., -50.);
    map.scene.camera.zoom = 2.4;
    let view = p(720., 350.);
    for (at, compact) in [(p(480., 130.), false), (p(2200., 480.), true)] {
        map.markers = vec![marker(1, at)];
        let camera = marks.frame(FOLDERS, &map, None, view).unwrap();
        let (origin, size, small) = navigation::visible_tile(camera, view, at).unwrap();
        assert_eq!(small, compact);
        let ring = p(navigation::RING, navigation::RING);
        let note = &map.scene.nodes[0];
        let r = p(note.r, note.r);
        for edge in [
            origin - ring,
            origin + size + ring,
            view * 0.5 + camera.screen(note.pos - r),
            view * 0.5 + camera.screen(note.pos + r),
        ] {
            assert!((32. ..=view.x - 32.).contains(&edge.x), "{edge:?}");
            assert!((53.99..=view.y - 53.99).contains(&edge.y), "{edge:?}");
        }
    }
}

#[test]
fn branch_totals_count_each_public_note_once_and_find_the_deepest_common_folder() {
    // The branch at 1 contains a direct hit and hits in two children. Add
    // the children before the parent to exercise incremental path discovery.
    let mut maps: Vec<_> = (0..FOLDERS + 6)
        .map(|i| {
            let mut scene = Scene::stress(1);
            scene.nodes[0].id = format!("node-{i}");
            FolderMap {
                scene,
                ..Default::default()
            }
        })
        .collect();
    maps[FOLDERS].markers.push(marker(1, Pos::default()));
    maps[FOLDERS + 1].markers = vec![marker(2, Pos::default()), marker(3, Pos::default())];
    maps[FOLDERS + 2].markers.push(marker(4, Pos::default()));
    maps[FOLDERS + 4].scene.nodes[0].locked = true;
    let directory = Directory::new(&maps[FOLDERS..]);
    let hits = [2, 3, 1, 2, 4, 5]
        .into_iter()
        .map(|offset| {
            let page = FOLDERS + offset;
            Hit::map_target(page, 0, &serde_json::json!({"id":format!("node-{page}")})).unwrap()
        })
        .collect();
    let marks = Marks::new(Arc::new(hits), &maps, &directory);
    assert_eq!(marks.common, FOLDERS + 1);
    assert_eq!(marks.nodes.len(), 3);
    assert_eq!(
        marks.folders,
        HashMap::from([
            (FOLDERS, 3),
            (FOLDERS + 1, 3),
            (FOLDERS + 2, 1),
            (FOLDERS + 3, 1),
        ])
    );
}
