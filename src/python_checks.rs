// Real interpreter, only fixed scripts in disposable profiles. Never run
// the incoming note or any script selected from a personal workspace.
const SERIES_QUERY: &str = "Метеонаблюдения";

// The imported data note survives a complete application restart. Even
// interpreter discovery would create a process and fail these assertions.
async fn python_reopen_checks(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    use videron_map::python_run::check_process_counts;
    assert_eq!(check_process_counts(), (0, 0));
    let target = h
        .update(cx, |v, w, cx| {
            assert!(v.editors.current.is_none());
            v.focus.focus(w, cx);
            let center = v.scene().nodes.iter().find(|n| n.id == "d").unwrap().pos;
            v.scene_mut().camera.center = center;
            v.scene_mut().camera.zoom = 1.;
            v.scene_mut().finish_layout();
            cx.notify();
            v.center(w)
        })
        .unwrap();
    quick_move(h, cx, target);
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            let keystroke = Keystroke::parse("space").unwrap();
            w.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: keystroke.clone(),
                    is_held: false,
                    prefer_character_input: false,
                }),
                cx,
            );
            w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        })
        .unwrap();
    draw(h, cx);
    h.read_with(cx, |v, _| {
        assert_eq!(v.explorer.look.selected().map(|x| x.0), Some("d"));
        assert!(v.editors.current.is_none());
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("python-preview-{theme}"));
    assert_eq!(check_process_counts(), (0, 0), "preview launched Python");

    let open = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, cx| {
            assert_eq!(v.preview_id(), Some("d"));
            let e = v.editors.current.as_ref().unwrap().read(cx);
            assert_eq!(e.data.as_ref().unwrap().read(cx).language, "python");
        })
        .unwrap();
        assert!(data_text(h, cx).contains(SERIES_QUERY));
        assert_eq!(terminal_state(h, cx), (None, String::new(), false, false));
        assert_eq!(check_process_counts(), (0, 0), "opening launched Python");
    };
    click_filter(h, cx, "look-open");
    wait_for(h, cx, "Python preview to data editor", |v| {
        v.preview_id() == Some("d")
    })
    .await;
    data_idle(h, cx).await;
    open(cx);
    camera_action(h, cx, Action::Close);
    press(h, cx, "ctrl-k");
    global_query(h, cx, SERIES_QUERY, &["d"]).await;
    assert_eq!(check_process_counts(), (0, 0), "search launched Python");
    press(h, cx, "enter");
    wait_for(h, cx, "reopen Python search result", |v| {
        v.preview_id() == Some("d")
    })
    .await;
    data_idle(h, cx).await;
    open(cx);
    let pane = data_pane(h, cx);
    pane.read_with(cx, |p, _| {
        let range = p.check_position().0;
        assert_eq!(p.buffer.slice(range), SERIES_QUERY);
    });
    filter_snapshot(h, cx, &format!("python-reopen-{theme}"));
    assert_eq!(check_process_counts(), (0, 0));
}

fn terminal_state(h: WindowRef, cx: &mut AsyncApp) -> (Option<i32>, String, bool, bool) {
    let pane = data_pane(h, cx);
    h.read_with(cx, |_, cx| pane.read(cx).python_check(cx))
        .unwrap()
}
async fn terminal_wait(h: WindowRef, cx: &mut AsyncApp, needle: &str, code: Option<i32>) {
    for _ in 0..400 {
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
        draw(h, cx);
        let (exit, out, ..) = terminal_state(h, cx);
        if out.contains(needle) && exit == code {
            return;
        }
        if exit.is_some() && exit != code {
            break;
        }
    }
    let (exit, out, ..) = terminal_state(h, cx);
    panic!(
        "Python waiting for {needle:?}, expected {code:?}, got {exit:?}, output: {:?}",
        out.chars().rev().take(200).collect::<Vec<_>>()
    );
}
fn terminal_type(h: WindowRef, cx: &mut AsyncApp, text: &str) {
    click_filter(h, cx, "terminal-input");
    let pane = data_pane(h, cx);
    h.update(cx, |_, w, cx| {
        let field = pane.read(cx).python_input(cx);
        field.update(cx, |v, cx| {
            assert!(v.focus_handle(cx).is_focused(w));
            v.replace_text_in_range(None, text, w, cx);
        });
    })
    .unwrap();
    draw(h, cx);
}
async fn python_checks(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    use videron_map::python_run::check_process_counts;
    const SOURCE: &str = r#"from statistics import mean

values = [12, 14, 19, 17, 18]
print("Измерений:", len(values))
print("Среднее:", mean(values))
name = input("Название серии: ")
print(f"{name} · диапазон {min(values)}–{max(values)}")
"#;
    click_filter(h, cx, "quick-create-menu");
    click_filter(h, cx, "python-new");
    wait_for(h, cx, "new Python note", |v| v.scene().nodes.len() == 2).await;
    draw(h, cx);
    let pane = data_pane(h, cx);
    h.update(cx, |_, w, cx| {
        assert_eq!(pane.read(cx).language, "python");
        pane.update(cx, |v, cx| v.python_focus(w, cx));
    })
    .unwrap();
    data_type(h, cx, None, SOURCE);
    assert_eq!(data_text(h, cx), SOURCE);
    assert_eq!(check_process_counts(), (0, 0));
    press(h, cx, "ctrl-enter");
    terminal_wait(h, cx, "Название серии:", None).await;
    let (requests, children) = check_process_counts();
    assert_eq!(requests, 1);
    assert!(children >= 2, "expected the Python probe and interpreter");
    assert!(terminal_state(h, cx).1.contains("Среднее: 16"));
    terminal_type(h, cx, "Север");
    filter_snapshot(h, cx, &format!("python-input-{theme}"));
    press(h, cx, "enter");
    terminal_wait(h, cx, "Север · диапазон 12–19", Some(0)).await;
    filter_snapshot(h, cx, &format!("python-finished-{theme}"));
    click_filter(h, cx, "terminal-clear");
    assert!(terminal_state(h, cx).1.is_empty());
    assert_eq!(data_text(h, cx), SOURCE);
    click_filter(h, cx, "terminal-close");
    assert_eq!(terminal_state(h, cx).0, None);
    press(h, cx, "ctrl-a");
    const FAIL: &str = "for i in range(60): print(f'Шаг {i}')\ninput('Продолжить? ')\nraise ValueError('Нет данных')\n";
    data_type(h, cx, None, FAIL);
    click_filter(h, cx, "python-run");
    terminal_wait(h, cx, "Продолжить?", None).await;
    let position = FILTER_TARGETS.with(|buttons| buttons.borrow()["terminal-output"].center());
    AnyWindowHandle::from(h)
        .update(cx, |_, w, cx| {
            w.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    position,
                    delta: ScrollDelta::Pixels(point(px(0.), px(120.))),
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
    draw(h, cx);
    assert!(terminal_state(h, cx).2);
    click_filter(h, cx, "terminal-tail");
    assert!(!terminal_state(h, cx).2);
    terminal_type(h, cx, "да");
    click_filter(h, cx, "terminal-send");
    terminal_wait(h, cx, "ValueError: Нет данных", Some(1)).await;
    assert!(terminal_state(h, cx).1.contains("line 3"));
    filter_snapshot(h, cx, &format!("python-error-{theme}"));
    click_filter(h, cx, "terminal-close");
    press(h, cx, "ctrl-z");
    assert_eq!(data_text(h, cx), SOURCE);
    click_filter(h, cx, "python-run");
    terminal_wait(h, cx, "Название серии:", None).await;
    click_filter(h, cx, "terminal-stop");
    terminal_wait(h, cx, "Название серии:", Some(-1)).await;
    assert_eq!(data_text(h, cx), SOURCE);
    click_filter(h, cx, "python-run");
    terminal_wait(h, cx, "Название серии:", None).await;
    // Undo restored the previous full selection. Escape should collapse
    // that selection first. Exercise the same action as the Back button.
    press(h, cx, "escape");
    assert_eq!(terminal_state(h, cx).0, None);
    h.update(cx, |v, w, cx| v.act(Action::Close, w, cx))
        .unwrap();
    draw(h, cx);
    assert!(h.read_with(cx, |v, _| v.preview_id().is_none()).unwrap());
    assert!(
        h.read_with(cx, |_, cx| pane.read(cx).python_check(cx).1.is_empty())
            .unwrap()
    );
    // Format changes expose the command. Neither selecting Python nor
    // importing a Python file should execute the source.
    let prior = check_process_counts();
    visit_undo_note(h, cx, "d");
    click_filter(h, cx, "data-lang");
    click_filter(h, cx, "data-format-python");
    assert_eq!(terminal_state(h, cx), (None, String::new(), false, false));
    click_filter(h, cx, "data-lang");
    click_filter(h, cx, "data-format-text");
    let second = data_pane(h, cx);
    let imported = format!("# {SERIES_QUERY}\n{SOURCE}");
    h.update(cx, |v, _, cx| {
        let file = v
            .library
            .profile
            .as_ref()
            .unwrap()
            .personal()
            .parent()
            .unwrap()
            .join("series.py");
        std::fs::write(&file, &imported).unwrap();
        second.update(cx, |v, cx| v.check_file(file, cx));
    })
    .unwrap();
    data_idle(h, cx).await;
    assert_eq!(data_text(h, cx), imported);
    assert_eq!(
        h.read_with(cx, |_, cx| second.read(cx).language.clone())
            .unwrap(),
        "python"
    );
    assert_eq!(terminal_state(h, cx), (None, String::new(), false, false));
    assert_eq!(check_process_counts(), prior, "import launched Python");
    click_filter(h, cx, "python-run");
    terminal_wait(h, cx, "Название серии:", None).await;
    assert!(check_process_counts().1 >= prior.1 + 2);
    click_filter(h, cx, "data-lang");
    click_filter(h, cx, "data-format-text");
    assert_eq!(terminal_state(h, cx), (None, String::new(), false, false));
    press(h, cx, "ctrl-z");
    press(h, cx, "ctrl-a");
    data_type(h, cx, None, "print('🌙' * 520000)\nprint('END')\n");
    click_filter(h, cx, "python-run");
    terminal_wait(h, cx, "END", Some(0)).await;
    let (_, out, _, truncated) = terminal_state(h, cx);
    assert!(truncated && out.len() <= 1 << 20 && !out.contains('�'));
    click_filter(h, cx, "terminal-close");
    press(h, cx, "ctrl-z");
    assert_eq!(data_text(h, cx), imported);
    wait_for(h, cx, "scripts saved", |v| !v.io.auto.dirty()).await;
}
