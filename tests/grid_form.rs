use serde_json::json;
use videron_map::{
    board::{self, Board, Command, GridPlacement, GridSettings},
    folders::FolderMap,
    grid::Grid,
    legacy_workspace::read,
    p,
    save_layout::Layout,
};

fn settings() -> GridSettings {
    GridSettings {
        title: "  Study  ".into(),
        color: Some(0xb5a4c8),
        cols: 2,
        rows: 2,
        step: p(120., 72.),
    }
}

#[test]
fn explicit_first_cell_wins_over_auto_placement_and_undo_removes_the_entire_grid() {
    let point = p(-17.5, 26.25);
    for fixed in [false, true] {
        let mut maps = [FolderMap::default()];
        maps[0].grids.push(Grid::new(1, point + p(60., 36.), 2, 2));
        let mut board = Board::default();
        let placement = if fixed {
            GridPlacement::FirstSeat(point)
        } else {
            GridPlacement::Near(point + p(60., 36.))
        };
        let result = board
            .run(&mut maps, 0, Command::CreateGrid(placement, settings()))
            .unwrap();
        let created = maps[0].grids[1].clone();
        assert_eq!(created.position(0) == point, fixed);
        assert_eq!(result.grid, Some(created.id));
        assert_ne!(created.id, 1);
        assert_eq!(created.title, "Study");
        assert_eq!(created.color, Some(0xb5a4c8));
        board.history(&mut maps, false).unwrap();
        assert_eq!(maps[0].grids.len(), 1);
        assert!(!board.can_undo());
        board.history(&mut maps, true).unwrap();
        assert_eq!(maps[0].grids[1], created);
    }
}

#[test]
fn grid_settings_are_atomic_for_clipped_seats_color_name_and_spacing() {
    let mut file = json!({
        "areas":[{"id":"f","name":"Folder","color":"#f90","vendor":7},
            {"id":"g","name":"Grid","parentId":"f","color":"#abc",
            "grid":{"cols":3,"rows":2,"x":17.5,"y":44,"spacing":96,"extra":true}}],
        "notes":[{"id":"a","areaId":"g","slot":0},{"id":"b","areaId":"g","slot":5}]
    });
    let mut loaded = read(&file.to_string()).unwrap();
    let maps = &mut loaded.maps;
    let board = &mut loaded.board;
    let before = Layout::capture(maps);
    let initial = maps[1].grids[0].clone();
    assert_eq!(initial.color, Some(0xaabbcc));
    for config in [
        GridSettings {
            rows: 0,
            ..settings()
        },
        GridSettings {
            cols: 101,
            ..settings()
        },
        GridSettings {
            step: p(23., 114.),
            ..settings()
        },
        GridSettings {
            step: p(80., 321.),
            ..settings()
        },
        GridSettings {
            step: p(80., 66.5),
            ..settings()
        },
        GridSettings {
            title: "💡".repeat(41),
            ..settings()
        },
    ] {
        assert!(
            board
                .run(maps, 1, Command::ConfigureGrid(initial.id, config))
                .is_err()
        );
    }
    let too_small = GridSettings {
        rows: 1,
        cols: 1,
        ..settings()
    };
    assert_eq!(
        board.run(maps, 1, Command::ConfigureGrid(initial.id, too_small)),
        Err(board::FULL)
    );
    assert!(!board.can_undo());
    assert_eq!(maps[1].grids[0], initial);
    board
        .run(maps, 1, Command::ConfigureGrid(initial.id, settings()))
        .unwrap();
    let changed = maps[1].grids[0].clone();
    assert_eq!(changed.position(0), initial.position(0));
    assert_eq!(changed.slots[1].as_deref(), Some("b"));
    board.history(maps, false).unwrap();
    assert_eq!(initial, maps[1].grids[0]);
    assert!(before == Layout::capture(maps));
    assert!(!board.can_undo());
    board.history(maps, true).unwrap();
    assert_eq!(changed, maps[1].grids[0]);
    board
        .run(
            maps,
            0,
            Command::EditFolder(1, "  New folder  ".into(), 0xcb9890),
        )
        .unwrap();
    assert_eq!(maps[0].markers[0].title, "New folder");
    board.history(maps, false).unwrap();
    assert_eq!(maps[1].color, Some(0xff9900));
    assert_eq!(maps[1].title, "Folder");
    board.history(maps, true).unwrap();
    before.apply(&Layout::capture(maps), &mut file).unwrap();
    assert_eq!(file["areas"][0]["color"], "#cb9890");
    assert_eq!(file["areas"][0]["vendor"], 7);
    assert_eq!(file["areas"][1]["color"], "#b5a4c8");
    assert_eq!(file["areas"][1]["grid"]["extra"], true);
    let reopened = read(&file.to_string()).unwrap();
    assert_eq!(reopened.maps[1].grids[0], changed);
    assert_eq!(reopened.maps[1].title, "New folder");
    assert_eq!(reopened.maps[1].color, Some(0xcb9890));
    let note = reopened.maps[1]
        .scene
        .nodes
        .iter()
        .find(|n| n.id == "b")
        .unwrap();
    assert_eq!(note.pos, changed.position(1));
    assert_eq!(note.inherited_tint, Some(0xb5a4c8));
}

#[test]
fn unchanged_legacy_swatches_and_staged_columns_survive_a_resize() {
    let mut file = json!({
        "areas":[{"id":"g","color":"#Bac","grid":{"cols":2,"rows":3,"stages":["A","B"]}}],
        "notes":[{"id":"a","areaId":"g","slot":0},{"id":"b","areaId":"g","slot":4}]
    });
    let mut loaded = read(&file.to_string()).unwrap();
    let maps = &mut loaded.maps;
    let before = Layout::capture(maps);
    let initial = maps[0].grids[0].clone();
    for config in [
        GridSettings {
            rows: 1,
            ..settings()
        },
        GridSettings {
            cols: 3,
            ..settings()
        },
    ] {
        assert!(
            loaded
                .board
                .run(maps, 0, Command::ConfigureGrid(initial.id, config))
                .is_err()
        );
        assert_eq!(maps[0].grids[0], initial);
    }
    let config = GridSettings {
        color: initial.color,
        ..settings()
    };
    loaded
        .board
        .run(maps, 0, Command::ConfigureGrid(initial.id, config))
        .unwrap();
    assert_eq!(maps[0].grids[0].slots[2].as_deref(), Some("b"));
    before.apply(&Layout::capture(maps), &mut file).unwrap();
    assert_eq!(file["areas"][0]["color"], "#Bac");
    assert_eq!(file["areas"][0]["grid"]["stages"], json!(["A", "B"]));
}
