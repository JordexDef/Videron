// Find rows again after every gesture. Folder membership, hover and the
// order of siblings can change while a history step is on the stack.
fn batch_row(h: WindowRef, cx: &mut AsyncApp, id: &str, list: bool) -> (f32, f32) {
    draw(h, cx);
    h.update(cx, |v, _, _| {
        let nav = &v.explorer;
        let (rows, scroll, height) = if list {
            assert!(v.listing());
            (&nav.entries, &nav.list_scroll, 48.)
        } else {
            assert!(nav.tree);
            (&nav.rows, &nav.scroll, 31.)
        };
        let row = rows
            .iter()
            .position(|row| {
                let page = &v.maps[FOLDERS + row.page];
                match row.note {
                    Some(i) => page.scene.nodes[i].id == id,
                    None => row.is_folder() && page.id == id,
                }
            })
            .unwrap_or_else(|| panic!("missing visible row {id}, list={list}"));
        let state = scroll.0.borrow();
        let bounds = state.base_handle.bounds();
        let origin = bounds.origin + state.base_handle.offset();
        let x = f32::from(bounds.left()) + 112.;
        let y = f32::from(origin.y) + height * (row as f32 + 0.5);
        assert!(bounds.contains(&point(px(x), px(y))), "offscreen row {id}");
        (x, y)
    })
    .unwrap()
}

fn batch_selected(h: WindowRef, cx: &mut AsyncApp, notes: &[&str], folders: &[&str]) {
    use std::collections::BTreeSet;
    h.update(cx, |v, _, _| {
        assert!(v.preview.is_none(), "modified click opened a note");
        let s = &v.explorer.selection;
        let ids = s.notes.iter().map(String::as_str).collect::<BTreeSet<_>>();
        let pages = s
            .folders
            .iter()
            .map(|&i| v.maps[FOLDERS + i].id.as_str())
            .collect::<BTreeSet<_>>();
        assert_eq!(ids, notes.iter().copied().collect::<BTreeSet<_>>());
        assert_eq!(pages, folders.iter().copied().collect::<BTreeSet<_>>());
    })
    .unwrap();
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum BatchLayout {
    Original,
    ListNotes,
    ListDeleted,
    TwoNotes,
    MovedBranch,
    Unpacked,
    Deleted,
}

fn batch_layout(h: WindowRef, cx: &mut AsyncApp, state: BatchLayout) {
    use BatchLayout::*;
    h.update(cx, |v, _, _| {
        let maps = &v.maps[FOLDERS..];
        let store = v.io.store.as_ref().unwrap();
        let page = |id: &str| {
            maps.iter()
                .position(|m| m.id == id)
                .filter(|&i| v.explorer.index.contains(i))
        };
        let atlas = page("atlas");
        let photos = page("photos").unwrap();
        let shelf = page("shelf").unwrap();
        let today = page("today").unwrap();
        assert_eq!(
            atlas.is_none(),
            matches!(state, Unpacked | Deleted),
            "{state:?}"
        );
        if let Some(atlas) = atlas {
            let parent = if state == MovedBranch { today } else { 0 };
            assert_eq!(board::parent(maps, atlas), Some(parent), "{state:?}");
        }
        assert_eq!(board::parent(maps, photos), Some(atlas.unwrap_or(0)));
        let atlas = atlas.unwrap_or(0);
        let b1 = if matches!(state, TwoNotes | MovedBranch) {
            today
        } else {
            shelf
        };
        let a2 = if state == TwoNotes { today } else { atlas };
        let pair = if state == ListNotes { today } else { 0 };
        for (id, owner) in [
            ("leaf", photos),
            ("a1", atlas),
            ("a2", a2),
            ("b1", b1),
            ("b2", shelf),
            ("one", pair),
            ("two", 0),
            ("three", pair),
        ] {
            let present = (state != Deleted || !matches!(id, "a1" | "b1"))
                && (state != ListDeleted || !matches!(id, "one" | "three"));
            assert_eq!(
                store.public_note(id).is_some(),
                present,
                "{state:?} {id} in store"
            );
            let locations: Vec<_> = maps
                .iter()
                .enumerate()
                .flat_map(|(i, m)| {
                    m.scene
                        .nodes
                        .iter()
                        .filter(move |n| n.id == id)
                        .map(move |_| i)
                })
                .collect();
            let expected: Vec<_> = present.then_some(owner).into_iter().collect();
            assert_eq!(locations, expected, "{state:?} {id} in projection");
        }
        for id in ["a1", "b1", "leaf"] {
            assert_eq!(
                store.public_links("one").any(|n| n == id),
                state != ListDeleted && (state != Deleted || id == "leaf")
            );
        }
    })
    .unwrap();
}

async fn tree_batch(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use BatchLayout::*;
    let dark = stage.ends_with("-dark");
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(dark);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    if stage.starts_with("tree-batch-reopen-") {
        batch_layout(h, cx, if dark { Deleted } else { MovedBranch });
        batch_selected(h, cx, &[], &[]);
        return;
    }
    batch_layout(h, cx, Original);
    let browse = |cx: &mut AsyncApp, action| {
        h.update(cx, |v, w, cx| v.act(Action::Browse(action), w, cx))
            .unwrap();
        draw(h, cx);
    };
    let choose = |cx: &mut AsyncApp, id: &str, list, control, shift| {
        let at = batch_row(h, cx, id, list);
        drag_modified(
            h,
            cx,
            at,
            at,
            Modifiers {
                control,
                shift,
                ..Default::default()
            },
        );
    };
    let toggle = |cx: &mut AsyncApp, id: &str| choose(cx, id, false, true, false);
    let transfer = |cx: &mut AsyncApp, from: &str, to: &str| {
        let a = batch_row(h, cx, from, false);
        let b = batch_row(h, cx, to, false);
        drag(h, cx, a, b);
    };
    let folder = |cx: &mut AsyncApp, id: &str| {
        h.update(cx, |v, _, _| {
            v.maps[FOLDERS..].iter().position(|m| m.id == id).unwrap()
        })
        .unwrap()
    };

    // Flat list and tree expose the same selection commands.
    browse(cx, Browse::List(true));
    choose(cx, "one", true, true, false);
    choose(cx, "three", true, false, true);
    batch_selected(h, cx, &["one", "two", "three"], &[]);
    press(h, cx, "shift-up");
    batch_selected(h, cx, &["one", "two"], &[]);
    press(h, cx, "shift-down");
    batch_selected(h, cx, &["one", "two", "three"], &[]);
    choose(cx, "two", true, true, false);
    batch_selected(h, cx, &["one", "three"], &[]);
    let list_scroll = h
        .read_with(cx, |v, _| v.explorer.list_scroll.clone())
        .unwrap();
    for action in [Browse::List(true), Browse::ToggleTree, Browse::ToggleTree] {
        browse(cx, action);
        batch_selected(h, cx, &["one", "three"], &[]);
        h.read_with(cx, |v, _| {
            assert!(std::rc::Rc::ptr_eq(
                &list_scroll.0,
                &v.explorer.list_scroll.0
            ));
        })
        .unwrap();
    }
    if dark {
        capture(h, cx, "tree-batch-list").await;
    }
    let start = batch_row(h, cx, "one", true);
    let target = batch_row(h, cx, "today", true);
    row_drag_layers(h, cx, start, target, "today");
    batch_selected(h, cx, &["one", "three"], &[]);
    drag(h, cx, start, target);
    batch_layout(h, cx, ListNotes);
    click_filter(h, cx, "undo-move");
    batch_layout(h, cx, Original);
    batch_selected(h, cx, &["one", "three"], &[]);
    press(h, cx, "ctrl-y");
    batch_layout(h, cx, ListNotes);
    press(h, cx, "ctrl-z");
    batch_layout(h, cx, Original);
    batch_selected(h, cx, &["one", "three"], &[]);
    press(h, cx, "delete");
    press(h, cx, "enter");
    batch_layout(h, cx, ListDeleted);
    press(h, cx, "ctrl-z");
    batch_layout(h, cx, Original);
    batch_selected(h, cx, &["one", "three"], &[]);
    press(h, cx, "ctrl-y");
    assert!(h.read_with(cx, |v, _| v.io.dialog.is_some()).unwrap());
    batch_layout(h, cx, Original);
    press(h, cx, "escape");
    batch_selected(h, cx, &["one", "three"], &[]);
    batch_layout(h, cx, Original);
    assert!(
        h.update(cx, |v, _, _| v.listing() && v.idx == FOLDERS)
            .unwrap()
    );
    press(h, cx, "escape");
    batch_selected(h, cx, &[], &[]);
    browse(cx, Browse::List(false));
    let atlas = folder(cx, "atlas");
    for id in ["atlas", "photos", "shelf"] {
        let i = folder(cx, id);
        browse(cx, Browse::Fold(i));
    }

    // Shift includes a folder row between the two notes. Ctrl+Shift adds a
    // disjoint range, and folding a branch discards its hidden selection.
    toggle(cx, "a2");
    choose(cx, "b1", false, false, true);
    batch_selected(h, cx, &["a2", "b1"], &["shelf"]);
    toggle(cx, "shelf");
    toggle(cx, "one");
    choose(cx, "three", false, true, true);
    batch_selected(h, cx, &["a2", "b1", "one", "two", "three"], &[]);
    choose(cx, "two", false, true, true);
    batch_selected(h, cx, &["a2", "b1", "one", "two"], &[]);
    choose(cx, "three", false, true, true);
    browse(cx, Browse::Fold(atlas));
    batch_selected(h, cx, &["b1", "one", "two", "three"], &[]);
    browse(cx, Browse::Fold(atlas));
    browse(cx, Browse::ToggleTree);
    batch_selected(h, cx, &[], &[]);
    browse(cx, Browse::ToggleTree);

    toggle(cx, "a2");
    toggle(cx, "b1");
    batch_selected(h, cx, &["a2", "b1"], &[]);
    assert_eq!(h.update(cx, |v, _, _| v.idx).unwrap(), FOLDERS);
    if dark {
        capture(h, cx, "tree-batch-selection").await;
    }
    let picker = |cx: &mut AsyncApp| {
        let (x, y) = h
            .update(cx, |v, w, _| {
                let size = w.viewport_size();
                (
                    (v.sidebar(w) + f32::from(size.width)) * 0.5 - 12.,
                    f32::from(size.height) - 40.,
                )
            })
            .unwrap();
        click(h, cx, x, y);
        draw(h, cx);
        assert!(
            h.update(cx, |v, _, _| v.explorer.selection.choosing)
                .unwrap()
        );
    };
    picker(cx);
    press(h, cx, "down");
    if dark {
        capture(h, cx, "tree-batch-picker").await;
    }
    press(h, cx, "escape");
    assert!(
        !h.update(cx, |v, _, _| v.explorer.selection.choosing)
            .unwrap()
    );
    batch_selected(h, cx, &["a2", "b1"], &[]);
    // «Сегодня» is the last available destination in this fixture.
    picker(cx);
    press(h, cx, "end");
    press(h, cx, "enter");
    batch_layout(h, cx, TwoNotes);
    press(h, cx, "ctrl-z");
    batch_layout(h, cx, Original);
    batch_selected(h, cx, &["a2", "b1"], &[]);
    let marker = h
        .update(cx, |v, w, _| {
            let map = &v.maps[FOLDERS];
            let dest = map
                .markers
                .iter()
                .find(|m| v.maps[FOLDERS + m.target].id == "today")
                .unwrap();
            let at = v.center(w) + map.scene.camera.screen(dest.pos);
            (at.x, at.y)
        })
        .unwrap();
    let from = batch_row(h, cx, "a2", false);
    let today = batch_row(h, cx, "today", false);
    row_drag_layers(h, cx, from, today, "today");
    batch_selected(h, cx, &["a2", "b1"], &[]);
    drag(h, cx, from, marker);
    batch_layout(h, cx, TwoNotes);
    press(h, cx, "ctrl-z");
    batch_layout(h, cx, Original);
    batch_selected(h, cx, &["a2", "b1"], &[]);
    transfer(cx, "a2", "today");
    wait_for(h, cx, "multi-folder move", |v| v.io.auto.saved()).await;
    batch_layout(h, cx, TwoNotes);
    batch_selected(h, cx, &[], &[]);
    press(h, cx, "ctrl-z");
    batch_layout(h, cx, Original);
    batch_selected(h, cx, &["a2", "b1"], &[]);
    press(h, cx, "ctrl-y");
    batch_layout(h, cx, TwoNotes);
    press(h, cx, "ctrl-z");
    batch_layout(h, cx, Original);
    press(h, cx, "escape");

    // An invalid destination must not move any part of the selection.
    toggle(cx, "atlas");
    toggle(cx, "b1");
    transfer(cx, "atlas", "photos");
    batch_layout(h, cx, Original);
    press(h, cx, "escape");

    // Deleting just a folder promotes everything else by one level.
    toggle(cx, "atlas");
    press(h, cx, "delete");
    assert!(h.update(cx, |v, _, _| v.io.dialog.is_some()).unwrap());
    press(h, cx, "enter");
    batch_layout(h, cx, Unpacked);
    browse(cx, Browse::ToggleTree);
    press(h, cx, "ctrl-z");
    assert!(h.update(cx, |v, _, _| v.explorer.tree).unwrap());
    batch_layout(h, cx, Original);
    batch_selected(h, cx, &[], &["atlas"]);
    // Folder-only redo promotes the contents without deleting any notes.
    press(h, cx, "ctrl-y");
    assert!(h.read_with(cx, |v, _| v.io.dialog.is_none()).unwrap());
    batch_layout(h, cx, Unpacked);
    press(h, cx, "ctrl-z");
    batch_layout(h, cx, Original);
    batch_selected(h, cx, &[], &["atlas"]);

    // Only the two explicitly selected notes should disappear.
    toggle(cx, "a1");
    toggle(cx, "b1");
    batch_selected(h, cx, &["a1", "b1"], &["atlas"]);
    press(h, cx, "delete");
    assert!(h.update(cx, |v, _, _| v.io.dialog.is_some()).unwrap());
    if dark {
        capture(h, cx, "tree-batch-delete").await;
    }
    press(h, cx, "escape");
    batch_selected(h, cx, &["a1", "b1"], &["atlas"]);
    batch_layout(h, cx, Original);
    press(h, cx, "delete");
    press(h, cx, "enter");
    wait_for(h, cx, "delete batch", |v| v.io.auto.saved()).await;
    batch_layout(h, cx, Deleted);
    press(h, cx, "ctrl-z");
    batch_layout(h, cx, Original);
    batch_selected(h, cx, &["a1", "b1"], &["atlas"]);
    press(h, cx, "ctrl-y");
    assert!(h.read_with(cx, |v, _| v.io.dialog.is_some()).unwrap());
    batch_layout(h, cx, Original);
    batch_selected(h, cx, &["a1", "b1"], &["atlas"]);
    press(h, cx, "enter");
    batch_layout(h, cx, Deleted);
    press(h, cx, "ctrl-z");
    batch_layout(h, cx, Original);
    press(h, cx, "escape");

    // Moving a parent together with its descendant and leaf must not
    // flatten the subtree or create duplicates at the destination.
    for id in ["atlas", "photos", "leaf", "b1"] {
        toggle(cx, id);
    }
    batch_selected(h, cx, &["leaf", "b1"], &["atlas", "photos"]);
    transfer(cx, "atlas", "today");
    batch_layout(h, cx, MovedBranch);
    press(h, cx, "ctrl-z");
    batch_layout(h, cx, Original);
    batch_selected(h, cx, &["leaf", "b1"], &["atlas", "photos"]);
    if dark {
        press(h, cx, "escape");
        for id in ["atlas", "a1", "b1"] {
            toggle(cx, id);
        }
        press(h, cx, "delete");
        press(h, cx, "enter");
    } else {
        press(h, cx, "ctrl-y");
    }
    wait_for(h, cx, "final tree layout", |v| v.io.auto.saved()).await;
    batch_layout(h, cx, if dark { Deleted } else { MovedBranch });
}
