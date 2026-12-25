use videron_map::{HistoryResult, Pos, Scene, p};
fn positions(s: &Scene) -> Vec<Pos> {
    s.nodes.iter().map(|n| n.pos).collect()
}
fn move_selected(s: &mut Scene, index: usize, delta: Pos) {
    let start = s.camera.screen(s.nodes[index].pos);
    s.press(start, false, false);
    s.release(start + delta);
}
fn settle(s: &mut Scene) {
    for _ in 0..800 {
        if !s.tick(1. / 60.) {
            return;
        }
    }
    panic!("layout did not settle");
}

#[test]
fn reordered_nodes_are_resolved_by_id() {
    let mut s = Scene::stress(4);
    let from = s.nodes[0].pos;
    let by = p(22., 0.);
    move_selected(&mut s, 0, by);
    s.nodes.swap(0, 3);
    let untouched = s.nodes[0].pos;
    assert_eq!(
        s.history(false),
        HistoryResult {
            applied: 1,
            skipped: 0
        }
    );
    assert_eq!(s.nodes[3].pos, from);
    s.nodes.reverse();
    assert_eq!(s.history(true).applied, 1);
    assert_eq!(s.nodes[0].pos, from + by);
    assert_eq!(s.nodes[3].pos, untouched);
}

#[test]
fn remote_move_and_deleted_member_are_skipped_on_undo_and_redo() {
    let mut s = Scene::stress(4);
    s.select_all(true);
    let before = positions(&s);
    move_selected(&mut s, 0, p(21., 17.));
    let after = positions(&s);
    let remote = p(-900., 44.);
    s.nodes[2].pos = remote;
    s.nodes.remove(1);
    s.nodes[0].plain = "edited on a different device".to_owned();
    assert_eq!(
        s.history(false),
        HistoryResult {
            applied: 2,
            skipped: 2
        }
    );
    assert_eq!(positions(&s), [before[0], remote, before[3]]);
    assert_eq!(s.nodes[0].plain, "edited on a different device");
    s.nodes[1].pos = before[2];
    s.nodes[0].pos = remote;
    assert_eq!(
        s.history(true),
        HistoryResult {
            applied: 1,
            skipped: 1
        }
    );
    assert_eq!(positions(&s), [remote, before[2], after[3]]);
    assert_eq!(s.history(false).applied, 1);
}

#[test]
fn missing_note_cannot_target_a_new_note_in_its_slot() {
    let mut s = Scene::stress(1);
    move_selected(&mut s, 0, p(20., 0.));
    s.nodes[0].id = "replacement".into();
    assert_eq!(
        s.history(false),
        HistoryResult {
            applied: 0,
            skipped: 1
        }
    );
    assert_eq!(s.nodes[0].pos, p(20., 0.));
    assert!(!s.can_redo());
}

#[test]
fn interrupted_drag_respects_an_external_write_and_reordering() {
    let mut s = Scene::stress(4);
    s.select_all(true);
    let before = positions(&s);
    s.press(before[0], false, false);
    s.drag(before[0] + p(23., 26.));
    s.nodes.reverse();
    let external = p(20., 27.);
    s.nodes[1].pos = external;
    s.drag(before[0] + p(-31., 18.));
    s.cancel();
    assert_eq!(positions(&s), [before[3], external, before[1], before[0]]);
    assert!(!s.can_undo());
}

#[test]
fn a_label_grab_keeps_the_pointer_offset() {
    let mut s = Scene::stress(1);
    let on_label = p(15., 44.);
    assert!(s.hit(on_label).is_none());
    s.press_on(on_label, false, false, Some(0));
    s.release(on_label + p(20., 5.));
    assert_eq!(s.nodes[0].pos, p(20., 5.));
    assert_eq!(s.count(), 1);
}

#[test]
fn pin_changes_only_the_flag_and_remains_guarded() {
    let mut s = Scene::stress(2);
    s.select_all(true);
    s.toggle_pins();
    assert!(s.nodes.iter().all(|n| n.pinned));
    s.nodes[1].pinned = false;
    s.nodes[0].pos = p(456., 23.);
    assert_eq!(
        s.history(false),
        HistoryResult {
            applied: 1,
            skipped: 1
        }
    );
    assert_eq!(s.nodes[0].pos, p(456., 23.));
    s.history(true);
    assert!(s.nodes[0].pinned && !s.nodes[1].pinned);
}

#[test]
fn one_undo_includes_the_motion_of_unselected_neighbours() {
    let mut s = Scene::stress(4);
    s.set_automatic(true);
    settle(&mut s);
    let previous = positions(&s);
    move_selected(&mut s, 0, p(-200., 0.));
    settle(&mut s);
    let after = positions(&s);
    assert_ne!(&after[1..], &previous[1..]);
    assert!(!s.settling());
    assert!(s.history(false).applied > 1);
    assert_eq!(positions(&s), previous);
    assert!(!s.tick(1. / 60.));
    s.history(true);
    assert_eq!(positions(&s), after);
}

#[test]
fn undo_before_layout_stops_and_does_not_restart_the_clock() {
    let mut s = Scene::stress(4);
    let before = positions(&s);
    s.set_automatic(true);
    assert!(s.tick(1. / 60.));
    assert_ne!(positions(&s), before);
    s.history(false);
    assert_eq!(positions(&s), before);
    assert!(!s.can_undo());
    assert!(!s.tick(1. / 60.));
    assert!(s.can_redo());
}

#[test]
fn remote_position_during_motion_is_not_incorporated_in_local_undo() {
    let mut s = Scene::stress(4);
    let before = positions(&s);
    s.set_automatic(true);
    assert!(s.tick(1. / 60.));
    s.nodes[1].pos = p(1050., 33.);
    assert!(!s.tick(1. / 60.));
    assert_eq!(s.history(false).skipped, 1);
    assert_eq!(
        positions(&s),
        [before[0], p(1050., 33.), before[2], before[3]]
    );
}

#[test]
fn pinned_nodes_stay_put_only_in_automatic_mode() {
    let mut s = Scene::stress(4);
    let first = s.nodes[0].pos;
    s.nodes[0].pinned = true;
    s.set_automatic(true);
    settle(&mut s);
    move_selected(&mut s, 0, p(111., 53.));
    assert_eq!(s.nodes[0].pos, first);
    s.set_automatic(false);
    move_selected(&mut s, 0, p(111., 53.));
    assert_eq!(s.nodes[0].pos, first + p(111., 53.));
}
