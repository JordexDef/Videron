async fn editor_links(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    visit_undo_note(h, cx, "album");
    h.update(cx, |v, w, cx| {
        v.editors
            .current
            .as_ref()
            .unwrap()
            .read(cx)
            .focus
            .clone()
            .focus(w, cx)
    })
    .unwrap();
    let original = editor_doc(h, cx);
    let path = original[0]["runs"][0]["folderPath"].as_str().unwrap();
    let state = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .check_folder_link()
        })
        .unwrap()
    };
    let fields = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, cx| {
            let editor = v.editors.current.as_ref().unwrap().read(cx);
            assert!(editor.check_link_open());
            editor.check_find().map(|f| f.read(cx).value())
        })
        .unwrap()
    };
    let set_url = |cx: &mut AsyncApp, text: &str| {
        h.update(cx, |v, w, cx| {
            let [address, _] = v.editors.current.as_ref().unwrap().read(cx).check_find();
            address.update(cx, |f, cx| {
                f.replace_text_in_range(Some(0..usize::MAX), text, w, cx)
            });
        })
        .unwrap();
        draw(h, cx);
    };
    let point_at = |cx: &mut AsyncApp, byte: usize| {
        let pt = h
            .read_with(cx, |v, cx| {
                v.editors
                    .current
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .prose_point(0, byte)
            })
            .unwrap();
        (f32::from(pt.x), f32::from(pt.y))
    };
    let missing = async |cx: &mut AsyncApp| {
        for _ in 0..400 {
            if state(cx).1 == Some("Папка не найдена") {
                draw(h, cx);
                return;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        panic!("no folder failure in editor: {:?}", state(cx));
    };
    press(h, cx, "ctrl-home");
    press(h, cx, "right");
    press(h, cx, "ctrl-k");
    assert_eq!(fields(cx), [path.to_owned(), "Мой каталог".to_owned()]);
    set_url(cx, "../private");
    press(h, cx, "enter");
    assert!(state(cx).0);
    assert_eq!(editor_doc(h, cx), original);
    filter_snapshot(h, cx, stage);
    set_url(cx, "https://example.test/reports");
    assert!(!state(cx).0);
    press(h, cx, "enter");
    let edited = editor_doc(h, cx);
    assert_eq!(edited[0]["runs"][0]["bold"], true);
    assert_eq!(edited[0]["runs"][1]["italic"], true);
    for run in edited[0]["runs"].as_array().unwrap() {
        assert_eq!(run["href"], "https://example.test/reports");
        assert!(run.get("folderPath").is_none());
    }
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);

    press(h, cx, "ctrl-home");
    press(h, cx, "ctrl-k");
    click_filter(h, cx, "remove-link");
    let plain = editor_doc(h, cx);
    assert_eq!(plain[0]["runs"][0]["bold"], true);
    for run in plain[0]["runs"].as_array().unwrap() {
        assert!(run.get("folderPath").is_none() && run.get("href").is_none());
    }
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    press(h, cx, "ctrl-home");
    press(h, cx, "enter");
    missing(cx).await;
    assert_eq!(editor_doc(h, cx), original);
    press(h, cx, "ctrl-k");
    press(h, cx, "escape");
    let from = point_at(cx, 0);
    let to = point_at(cx, "Мой".len());
    drag(h, cx, from, to);
    assert_eq!(state(cx).1, None);
    press(h, cx, "ctrl-k");
    assert_eq!(fields(cx)[1], "Мой");
    press(h, cx, "escape");
    press(h, cx, "ctrl-home");
    let (x, y) = point_at(cx, "Мой к".len());
    click(h, cx, x, y);
    missing(cx).await;
    assert_eq!(editor_doc(h, cx), original);

    press(h, cx, "ctrl-a");
    press(h, cx, "ctrl-k");
    assert_eq!(fields(cx), [String::new(), String::new()]);
    set_url(cx, "mailto:team@example.test");
    press(h, cx, "enter");
    let multi = editor_doc(h, cx);
    assert_eq!(multi[0]["runs"][1]["text"], "каталог");
    assert_eq!(multi[0]["runs"][1]["href"], "mailto:team@example.test");
    assert_eq!(multi[1]["runs"][0]["href"], "mailto:team@example.test");
    assert_eq!(multi[1]["runs"][0]["text"], "Заметки к отчёту");
    assert_eq!(multi[1]["runs"][0]["color"], "#11AA33");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);

    press(h, cx, "ctrl-end");
    press(h, cx, "ctrl-k");
    set_url(cx, "http://example.test");
    press(h, cx, "enter");
    assert_eq!(
        editor_doc(h, cx)[2]["runs"][0]["text"],
        "http://example.test"
    );
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    press(h, cx, "ctrl-end");
    press(h, cx, "ctrl-k");
    set_url(cx, path);
    press(h, cx, "enter");
    let with_folder = editor_doc(h, cx);
    assert_eq!(with_folder[2]["runs"][0]["text"], "Отчёты за май");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    press(h, cx, "ctrl-shift-z");
    assert_eq!(editor_doc(h, cx), with_folder);
    wait_for(h, cx, "link autosave", |v| v.io.auto.saved()).await;
}
