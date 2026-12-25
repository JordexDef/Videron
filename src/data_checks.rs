// Real window, real keyboard routing, temporary library only.
fn data_pane(h: WindowRef, cx: &mut AsyncApp) -> Entity<data_editor::Pane> {
    h.read_with(cx, |v, cx| {
        v.editors
            .current
            .as_ref()
            .unwrap()
            .read(cx)
            .data
            .clone()
            .unwrap()
    })
    .unwrap()
}
fn data_text(h: WindowRef, cx: &mut AsyncApp) -> String {
    let pane = data_pane(h, cx);
    h.read_with(cx, |_, cx| pane.read(cx).buffer.text())
        .unwrap()
}
fn data_type(h: WindowRef, cx: &mut AsyncApp, field: Option<bool>, text: &str) {
    let pane = data_pane(h, cx);
    h.update(cx, |_, w, cx| {
        if let Some(rep) = field {
            let input = pane.read(cx).check_input(rep);
            input.update(cx, |f, cx| {
                f.focus_and_select(w, cx);
                f.replace_text_in_range(None, text, w, cx)
            });
        } else {
            pane.update(cx, |v, cx| v.replace_text_in_range(None, text, w, cx))
        }
    })
    .unwrap();
    draw(h, cx);
}
async fn data_idle(h: WindowRef, cx: &mut AsyncApp) {
    let pane = data_pane(h, cx);
    for _ in 0..250 {
        cx.background_executor()
            .timer(Duration::from_millis(12))
            .await;
        draw(h, cx);
        if h.read_with(cx, |_, cx| pane.read(cx).check_idle()).unwrap() {
            return;
        }
    }
    panic!("data task did not finish")
}
async fn data_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let theme = if stage.ends_with("light") {
        "light"
    } else {
        "dark"
    };
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(theme == "dark");
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    if stage.starts_with("data-editor-mixed-") {
        visit_undo_note(h, cx, "d");
        press(h, cx, "ctrl-end");
        data_type(h, cx, None, "Ж");
        data_type(h, cx, None, "я");
        assert_eq!(data_text(h, cx), "Z\rB\r\nC\nDЖя");
        press(h, cx, "ctrl-z");
        assert_eq!(data_text(h, cx), "Z\rB\r\nC\nD");
        press(h, cx, "ctrl-y");
        assert_eq!(data_text(h, cx), "Z\rB\r\nC\nDЖя");
        press(h, cx, "left");
        press(h, cx, "right");
        data_type(h, cx, None, "!");
        press(h, cx, "ctrl-z");
        assert_eq!(data_text(h, cx), "Z\rB\r\nC\nDЖя");
        wait_for(h, cx, "save mixed endings", |v| !v.io.auto.dirty()).await;
        return;
    }
    if stage.starts_with("data-editor-python-reopen-") {
        return python_reopen_checks(h, cx, theme).await;
    }
    if stage.starts_with("data-editor-python-missing-") {
        visit_undo_note(h, cx, "d");
        click_filter(h, cx, "data-lang");
        click_filter(h, cx, "data-format-python");
        click_filter(h, cx, "python-run");
        terminal_wait(h, cx, "PATH", Some(-2)).await;
        click_filter(h, cx, "terminal-close");
        wait_for(h, cx, "saved", |v| !v.io.auto.dirty()).await;
        return;
    }
    if stage.starts_with("data-editor-python-") {
        return python_checks(h, cx, theme).await;
    }
    if stage.starts_with("data-editor-grid-") {
        return delimited_checks(h, cx, stage).await;
    }
    if stage.starts_with("data-editor-reopen-") {
        press(h, cx, "ctrl-k");
        global_query(h, cx, "остров", &["d"]).await;
        press(h, cx, "enter");
        wait_for(h, cx, "jump", |v| v.preview_id() == Some("d")).await;
        draw(h, cx);
        let pane = data_pane(h, cx);
        h.read_with(cx, |_, cx| {
            let p = pane.read(cx);
            assert_eq!(p.buffer.slice(p.check_position().0), "остров");
        })
        .unwrap();
        return;
    }
    visit_undo_note(h, cx, "d");
    let pane = data_pane(h, cx);
    if stage.ends_with("million") {
        press(h, cx, "ctrl-g");
        data_type(h, cx, Some(false), "1000000");
        press(h, cx, "enter");
        draw(h, cx);
        let (r, count, row) = h
            .read_with(cx, |_, cx| pane.read(cx).check_position())
            .unwrap();
        assert_eq!(row, 999_999);
        assert_eq!(r, 10_999_989..10_999_989);
        assert!((1..80).contains(&count));
        h.update(cx, |_, _, cx| pane.update(cx, |v, cx| v.check_sort(cx)))
            .unwrap();
        press(h, cx, "escape");
        draw(h, cx);
        assert!(h.read_with(cx, |v, _| v.preview_id() == Some("d")).unwrap());
        assert!(h.read_with(cx, |_, cx| pane.read(cx).check_idle()).unwrap());
        let mut frames = Vec::new();
        for row in (0..100).map(|i| (i * 9719) % 1_000_000) {
            h.update(cx, |_, w, cx| {
                pane.update(cx, |v, cx| {
                    let pos = v.buffer.offset(row, 0);
                    assert!(v.jump(pos..pos, w, cx));
                })
            })
            .unwrap();
            let start = std::time::Instant::now();
            draw(h, cx);
            frames.push(start.elapsed().as_micros());
            assert!(
                h.read_with(cx, |_, cx| pane.read(cx).check_position().1)
                    .unwrap()
                    < 80
            );
        }
        frames.sort_unstable();
        let stats = format!(
            "GPUI draw CPU 100 positions in 1M rows (us) p50 {} p95 {} max {}",
            frames[49], frames[94], frames[99]
        );
        std::fs::write("output/data-editor-draw.txt", stats).unwrap();
        h.update(cx, |_, w, cx| {
            pane.update(cx, |v, cx| {
                assert!(v.jump(r, w, cx));
            })
        })
        .unwrap();
        draw(h, cx);
        press(h, cx, "end");
        data_type(h, cx, None, "!");
        filter_snapshot(h, cx, stage);
        wait_for(h, cx, "million rows saved", |v| !v.io.auto.dirty()).await;
        return;
    }
    const ORIGINAL: &str = "item10\r\nitem2\r\nitem2\r\n";
    assert_eq!(data_text(h, cx), ORIGINAL);
    // Put the paste and the scheduled worker in one turn. Even if the sort
    // finished on its thread, the stale result must not overwrite this edit.
    h.update(cx, |_, w, cx| {
        pane.update(cx, |v, cx| {
            v.check_sort(cx);
            v.paste(ClipboardItem::new_string("море🌊\r\n".into()), w, cx);
            assert!(v.check_idle());
        })
    })
    .unwrap();
    data_idle(h, cx).await;
    assert_eq!(data_text(h, cx), format!("море🌊\r\n{ORIGINAL}"));
    press(h, cx, "ctrl-z");
    assert_eq!(data_text(h, cx), ORIGINAL);
    press(h, cx, "delete");
    assert_eq!(data_text(h, cx), &ORIGINAL[1..]);
    press(h, cx, "ctrl-z");
    assert_eq!(
        h.read_with(cx, |_, cx| pane.read(cx).check_position().0)
            .unwrap(),
        0..0
    );
    press(h, cx, "ctrl-a");
    press(h, cx, "tab");
    assert_eq!(data_text(h, cx), "    item10\r\n    item2\r\n    item2\r\n");
    press(h, cx, "shift-tab");
    assert_eq!(data_text(h, cx), ORIGINAL);
    press(h, cx, "ctrl-z");
    assert!(data_text(h, cx).starts_with("    item"));
    press(h, cx, "ctrl-z");
    press(h, cx, "ctrl-home");
    assert_eq!(data_text(h, cx), ORIGINAL);
    click_filter(h, cx, "data-lines");
    click_filter(h, cx, "data-op-0");
    data_idle(h, cx).await;
    assert_eq!(data_text(h, cx), "item2\r\nitem2\r\nitem10\r\n");
    click_filter(h, cx, "data-lines");
    click_filter(h, cx, "data-op-2");
    data_idle(h, cx).await;
    assert_eq!(data_text(h, cx), "item2\r\nitem10\r\n");
    press(h, cx, "ctrl-z");
    press(h, cx, "ctrl-z");
    assert_eq!(data_text(h, cx), ORIGINAL);
    press(h, cx, "ctrl-y");
    assert!(data_text(h, cx).starts_with("item2"));
    press(h, cx, "ctrl-g");
    data_type(h, cx, Some(false), "3:2");
    press(h, cx, "enter");
    draw(h, cx);
    assert_eq!(
        h.read_with(cx, |_, cx| pane.read(cx).check_position().0)
            .unwrap(),
        15..15
    );
    press(h, cx, "ctrl-a");
    const SAMPLE: &str = r#"{
  "route": "Северный маяк",
  "active": true,
  "distance": 185,
  "stops": [
    { "name": "маяк", "time": "09:00" },
    { "name": "залив", "time": "14:30" }
  ],
  "tags": ["море", "лето"]
}"#;
    data_type(h, cx, None, SAMPLE);
    assert_eq!(data_text(h, cx), SAMPLE);
    click_filter(h, cx, "data-lang");
    click_filter(h, cx, "data-format-json");
    press(h, cx, "ctrl-home");
    press(h, cx, "right");
    h.update(cx, |v, _, cx| {
        let path = v
            .library
            .profile
            .as_ref()
            .unwrap()
            .personal()
            .parent()
            .unwrap()
            .join("geo.csv");
        pane.update(cx, |editor, cx| editor.check_file(path, cx));
    })
    .unwrap();
    data_idle(h, cx).await;
    assert_eq!(
        data_text(h, cx),
        format!("{{имя,код\r\nмаяк,4{}", &SAMPLE[1..])
    );
    h.read_with(cx, |_, cx| assert_eq!(pane.read(cx).language, "json"))
        .unwrap();
    press(h, cx, "ctrl-z");
    assert_eq!(data_text(h, cx), SAMPLE);
    press(h, cx, "ctrl-h");
    data_type(h, cx, Some(false), "маяк");
    data_type(h, cx, Some(true), "остров");
    data_idle(h, cx).await;
    filter_snapshot(h, cx, stage);
    click_filter(h, cx, "data-all");
    data_idle(h, cx).await;
    let revised = SAMPLE.replace("маяк", "остров");
    assert_eq!(data_text(h, cx), revised);
    click_filter(h, cx, "data-find-close");
    switch(h, cx, "Работа");
    active(h, cx, "Работа").await;
    switch(h, cx, "Личное");
    active(h, cx, "Личное").await;
    visit_undo_note(h, cx, "d");
    press(h, cx, "ctrl-z");
    assert_eq!(data_text(h, cx), SAMPLE);
    press(h, cx, "ctrl-y");
    assert_eq!(data_text(h, cx), revised);
    click_filter(h, cx, "data-lines");
    filter_snapshot(h, cx, &format!("data-lines-{theme}"));
    press(h, cx, "escape");
    press(h, cx, "escape");
    draw(h, cx);
    click_filter(h, cx, "quick-create-menu");
    click_filter(h, cx, "data-new");
    wait_for(h, cx, "new data", |v| v.scene().nodes.len() == 2).await;
    draw(h, cx);
    let new = data_pane(h, cx);
    h.update(cx, |v, _, cx| {
        let file = v
            .library
            .profile
            .as_ref()
            .unwrap()
            .personal()
            .parent()
            .unwrap()
            .join("geo.csv");
        new.update(cx, |p, cx| p.check_file(file, cx));
    })
    .unwrap();
    data_idle(h, cx).await;
    assert_eq!(data_text(h, cx), "имя,код\r\nмаяк,4");
    press(h, cx, "ctrl-z");
    assert_eq!(data_text(h, cx), "");
    press(h, cx, "ctrl-y");
    wait_for(h, cx, "save", |v| !v.io.auto.dirty()).await;
    // Edits can coalesce, but a CR and a CRLF are still different separators.
    press(h, cx, "ctrl-a");
    data_type(h, cx, None, "A\rB\r\nC\nD");
    data_type(h, cx, None, "!");
    data_type(h, cx, None, "?");
    assert_eq!(data_text(h, cx), "A\rB\r\nC\nD!?");
    press(h, cx, "ctrl-z");
    assert_eq!(data_text(h, cx), "A\rB\r\nC\nD");
    press(h, cx, "ctrl-z");
    assert_eq!(data_text(h, cx), "имя,код\r\nмаяк,4");
    // Switch before the background result has a chance to run on the UI.
    h.update(cx, |v, w, cx| {
        new.update(cx, |v, cx| {
            v.check_sort(cx);
            assert!(!v.check_idle());
        });
        let i = v.maps[FOLDERS]
            .scene
            .nodes
            .iter()
            .position(|n| n.id == "d")
            .unwrap();
        v.act(Action::Browse(Browse::Note(0, i)), w, cx);
    })
    .unwrap();
    // sync_editor deactivates the previous tab on the first frame.
    draw(h, cx);
    assert!(
        h.read_with(cx, |v, cx| v.preview_id() == Some("d")
            && new.read(cx).check_idle())
            .unwrap()
    );
    data_idle(h, cx).await;
    assert_eq!(data_text(h, cx), revised);
    wait_for(h, cx, "switch saved", |v| !v.io.auto.dirty()).await;
}
