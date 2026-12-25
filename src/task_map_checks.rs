// Window-level navigation over a private fixture. All input goes through
// the normal GPUI handlers. Scroll the list independently of its cursor.
async fn task_map_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use crate::workspace_tasks::Filter;
    active(h, cx, "Личное").await;
    let theme = stage.strip_prefix("task-map-").unwrap();
    let [atlas, shores] = h
        .update(cx, |v, _, cx| {
            v.dark = Some(theme == "dark");
            v.library.reveal = None;
            cx.notify();
            ["atlas", "shores"]
                .map(|id| FOLDERS + v.maps[FOLDERS..].iter().position(|m| m.id == id).unwrap())
        })
        .unwrap();
    let inbox = |cx: &mut AsyncApp, filter, len, cursor, note: &str| {
        draw(h, cx);
        draw(h, cx);
        h.read_with(cx, |v, _| {
            assert!(v.tasks.open && v.search.check_clean() && v.map_search.is_none());
            let (f, id, handle) = v.tasks.check_list();
            assert_eq!(
                (f, v.tasks.len(), v.tasks.cursor, id),
                (filter, len, cursor, note)
            );
            handle.0.borrow().base_handle.offset().y
        })
        .unwrap()
    };
    let press_tasks = |cx: &mut AsyncApp| press(h, cx, "ctrl-shift-k");
    press(h, cx, "ctrl-3");
    press_tasks(cx);
    inbox(cx, Filter::All, 43, 0, "plan");
    // A held Escape after returning from search must not close the inbox too.
    press(h, cx, "tab");
    press(h, cx, "ctrl-k");
    press(h, cx, "escape");
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: Keystroke::parse("escape").unwrap(),
                    is_held: true,
                    prefer_character_input: false,
                }),
                cx,
            )
        })
        .unwrap();
    inbox(cx, Filter::All, 43, 0, "plan");
    h.read_with(cx, |v, _| assert!(v.tasks.check_new_selected()))
        .unwrap();
    press(h, cx, "tab");
    // All tasks on the board correspond to one map target.
    press(h, cx, "left");
    inbox(cx, Filter::Canvas, 3, 0, "board");
    press(h, cx, "ctrl-enter");
    highlighted_map(h, cx, FOLDERS, 1).await;
    visible_map_hits(h, cx, &[("board", true)]);
    click_filter(h, cx, "map-results");
    inbox(cx, Filter::Canvas, 3, 0, "board");
    click_filter(h, cx, "tasks-notes");
    press(h, cx, "pagedown");
    press(h, cx, "end");
    press(h, cx, "pageup");
    let cursor = h.read_with(cx, |v, _| v.tasks.cursor).unwrap();
    assert!(cursor > 20 && cursor < 39);
    inbox(cx, Filter::Notes, 40, cursor, "supplies");
    // The selected row is intentionally outside the wheel viewport.
    h.update(cx, |v, _, cx| {
        v.tasks
            .check_list()
            .2
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.), px(-573.5)));
        cx.notify();
    })
    .unwrap();
    let offset = inbox(cx, Filter::Notes, 40, cursor, "supplies");
    assert!(offset < px(-550.) && offset > px(-600.));
    press(h, cx, "ctrl-л");
    global_query(h, cx, "Прогноз ветра", &["weather"]).await;
    press(h, cx, "escape");
    assert_eq!(inbox(cx, Filter::Notes, 40, cursor, "supplies"), offset);
    // Global search from the inbox may also find notes without a task.
    press(h, cx, "ctrl-k");
    global_query(h, cx, "Прогноз ветра", &["weather"]).await;
    press(h, cx, "ctrl-enter");
    highlighted_map(h, cx, FOLDERS, 1).await;
    visible_map_hits(h, cx, &[("weather", true)]);
    click_filter(h, cx, "map-results");
    assert_eq!(global_hits(h, cx).await, ["weather"]);
    set_global_query(h, cx, "Глубины бухты");
    press(h, cx, "ctrl-enter");
    highlighted_map(h, cx, shores, 1).await;
    visible_map_hits(h, cx, &[("coast", true)]);
    press(h, cx, "escape");
    assert_eq!(inbox(cx, Filter::Notes, 40, cursor, "supplies"), offset);
    h.read_with(cx, |v, _| {
        assert!(v.listing() && v.explorer.scope == collection::Scope::All)
    })
    .unwrap();
    click_filter(h, cx, "tasks-map");
    highlighted_map(h, cx, FOLDERS, 3).await;
    press(h, cx, "escape");
    assert_eq!(inbox(cx, Filter::Notes, 40, cursor, "supplies"), offset);
    press(h, cx, "end");

    // Both styles must route back to the same paragraph, not to the start
    // of the note. Cancellation removes it from the inbox until reopened.
    let task = |cx: &mut AsyncApp, style: &str, state: Option<&str>| {
        h.read_with(cx, |v, cx| {
            assert_eq!(v.preview_id(), Some("beacon"));
            let e = v.editors.current.as_ref().unwrap().read(cx);
            assert_eq!(e.doc.text(0), "До смены вахты");
            assert_eq!(e.doc.text(1), "Проверить огни маяка");
            assert_eq!(e.doc.body[1]["listStyle"], style);
            assert_eq!(e.doc.body[1]["taskState"].as_str(), state);
        })
        .unwrap();
    };
    let from_inbox = |cx: &mut AsyncApp, style: &str| {
        inbox(cx, Filter::Notes, 40, 39, "beacon");
        press(h, cx, "enter");
        h.read_with(cx, |v, cx| {
            assert!(v.from_tasks() && !v.tasks.open);
            let e = v.editors.current.as_ref().unwrap().read(cx);
            assert_eq!((e.doc.caret.row, e.doc.caret.byte), (1, 0));
        })
        .unwrap();
        task(cx, style, None);
    };
    from_inbox(cx, "task");
    click_filter(h, cx, "styles");
    press(h, cx, "end");
    press(h, cx, "enter");
    task(cx, "task-choice", None);
    press(h, cx, "escape");
    from_inbox(cx, "task-choice");
    click_filter(h, cx, "cancel-task-1");
    task(cx, "task-choice", Some("cancelled"));
    filter_snapshot(h, cx, &format!("task-cancelled-{theme}"));
    press(h, cx, "escape");
    inbox(cx, Filter::Notes, 39, 38, "supplies");
    press(h, cx, "escape");
    wait_for(h, cx, "saved cancellation", |v| v.io.auto.saved()).await;
    h.update(cx, |v, w, cx| {
        v.open_target("beacon", w, cx).unwrap();
    })
    .unwrap();
    draw(h, cx);
    task(cx, "task-choice", Some("cancelled"));
    click_filter(h, cx, "cancel-task-1");
    task(cx, "task-choice", None);
    press(h, cx, "ctrl-end");
    click_filter(h, cx, "styles");
    press(h, cx, "end");
    press(h, cx, "up");
    press(h, cx, "enter");
    task(cx, "task", None);
    camera_action(h, cx, Action::Close);
    press(h, cx, "ctrl-3");
    press_tasks(cx);
    press(h, cx, "end");
    from_inbox(cx, "task");
    filter_snapshot(h, cx, &format!("task-return-{theme}"));
    press(h, cx, "escape");

    let bottom = inbox(cx, Filter::Notes, 40, 39, "beacon");
    assert!(bottom < px(-1300.));
    filter_snapshot(h, cx, &format!("task-inbox-{theme}"));
    click_filter(h, cx, "tasks-map");
    highlighted_map(h, cx, FOLDERS, 3).await;
    visible_map_hits(
        h,
        cx,
        &[
            ("plan", true),
            ("supplies", true),
            ("weather", false),
            ("board", false),
        ],
    );
    h.read_with(cx, |v, _| {
        assert!(v.map_search_folder(atlas) && v.map_search_folder(shores));
        assert!(v.task_map_active() && !v.tasks.open && v.tasks.len() == 0);
        assert!(v.explorer.selection.is_empty() && v.scene().count() == 0);
    })
    .unwrap();
    filter_snapshot(h, cx, stage);
    // The remaining map is interactive, and the task projection survives an editor.
    transition_double(h, cx, "weather");
    h.update(cx, |v, _, _| v.transition.clear()).unwrap();
    press(h, cx, "escape");
    highlighted_map(h, cx, FOLDERS, 3).await;
    click_filter(h, cx, "map-prev");
    highlighted_map(h, cx, shores, 3).await;
    visible_map_hits(h, cx, &[("beacon", true)]);
    press(h, cx, "enter");
    wait_for(h, cx, "open task on nested map", |v| {
        v.preview_id() == Some("beacon") && v.editors.current.is_some()
    })
    .await;
    press(h, cx, "ctrl-end");
    press(h, cx, "ctrl-enter");
    task(cx, "task", Some("done"));
    press(h, cx, "escape");
    wait_for(h, cx, "completed task no longer highlighted", |v| {
        v.map_search_count() == 2 && v.preview.is_none()
    })
    .await;
    h.read_with(cx, |v, _| {
        assert!(!v.map_search_folder(atlas) && !v.map_search_folder(shores))
    })
    .unwrap();
    press(h, cx, "escape");
    let after = inbox(cx, Filter::Notes, 39, 38, "supplies");
    assert!(
        (f32::from(after - bottom) - 60.).abs() < 1.1,
        "{after:?}, {bottom:?}"
    );
    press(h, cx, "escape");
    h.read_with(cx, |v, _| {
        assert!(v.listing() && v.explorer.scope == collection::Scope::All && !v.tasks.open)
    })
    .unwrap();
    wait_for(h, cx, "saved task change", |v| v.io.auto.saved()).await;
}
