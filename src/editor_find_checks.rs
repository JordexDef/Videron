// Exercise the real editor and its input fields, including keyboard dispatch
// while focus is still inside the find panel.
async fn editor_find_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let theme = if stage.ends_with("-dark") {
        "dark"
    } else {
        "light"
    };
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(theme == "dark");
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    visit_undo_note(h, cx, "album");
    let original = editor_doc(h, cx);
    if stage.starts_with("editor-find-reopen-") {
        assert_eq!(original[1]["runs"][3]["text"], "Снимок 02");
        assert_eq!(original[3]["runs"][2]["italic"], true);
        assert_eq!(original[4]["text"], "print(\"Снимок 04\")");
        press(h, cx, "ctrl-z");
        assert_eq!(editor_doc(h, cx), original, "no undo after restart");
        return;
    }

    let fields = |cx: &mut AsyncApp, query: &str, replacement: &str| {
        h.update(cx, |v, w, cx| {
            let inputs = v.editors.current.as_ref().unwrap().read(cx).check_find();
            for (input, value) in inputs.iter().zip([query, replacement]) {
                input.update(cx, |field, cx| {
                    field.replace_text_in_range(Some(0..usize::MAX), value, w, cx)
                });
            }
        })
        .unwrap();
        draw(h, cx);
    };
    let pending = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, cx| {
            v.editors.current.as_ref().unwrap().read(cx).find_pending()
        })
        .unwrap()
    };
    let results = async |cx: &mut AsyncApp| {
        crate::editor::Editor::wait_find(h, cx).await;
        draw(h, cx);
        h.read_with(cx, |v, cx| {
            v.editors
                .current
                .as_ref()
                .unwrap()
                .read(cx)
                .check_find_results()
        })
        .unwrap()
    };
    press(h, cx, "ctrl-home");
    press(h, cx, "ctrl-f");
    if stage.starts_with("editor-find-dense-") {
        fields(cx, "Item", "Shot");
        assert!(pending(cx), "a large literal must yield to the UI");
        assert_eq!(results(cx).await, (10_000, false));
        fields(cx, "Item 9999", "Shot");
        assert!(pending(cx));
        press(h, cx, "f3");
        press(h, cx, "ctrl-alt-enter");
        assert_eq!(
            editor_doc(h, cx),
            original,
            "pending results are not targets"
        );
        h.read_with(cx, |v, cx| {
            assert_eq!(
                v.editors.current.as_ref().unwrap().read(cx).doc.caret.row,
                0
            );
        })
        .unwrap();
        fields(cx, "Item", "Shot");
        fields(cx, r"Item ([0-9]{4})", "Shot $1");
        press(h, cx, "alt-r");
        assert_eq!(results(cx).await, (10_000, false));
        let check = |cx: &mut AsyncApp, row| {
            draw(h, cx);
            draw(h, cx);
            h.read_with(cx, |v, cx| {
                let ed = v.editors.current.as_ref().unwrap().read(cx);
                assert_eq!(ed.doc.caret.row, row);
                assert!(
                    ed.visible_check(),
                    "dense result outside viewport at row {row}"
                );
            })
            .unwrap();
        };
        press(h, cx, "shift-enter");
        check(cx, 40);
        press(h, cx, "enter");
        check(cx, 1);
        press(h, cx, "ctrl-h");
        press(h, cx, "enter");
        assert!(pending(cx));
        assert_eq!(results(cx).await, (9_999, false));
        h.read_with(cx, |v, cx| {
            let ed = v.editors.current.as_ref().unwrap().read(cx);
            assert_eq!(ed.doc.selected(), "Item 0001", "advance once after rescan");
        })
        .unwrap();
        press(h, cx, "ctrl-z");
        assert_eq!(results(cx).await, (10_000, false));
        assert_eq!(editor_doc(h, cx), original);
        press(h, cx, "ctrl-alt-enter");
        assert_eq!(results(cx).await, (0, false));
        assert!(
            editor_doc(h, cx)[40]["text"]
                .as_str()
                .unwrap()
                .contains("Shot 9999")
        );
        press(h, cx, "ctrl-z");
        assert_eq!(editor_doc(h, cx), original);
        assert_eq!(results(cx).await, (10_000, false));
        wait_for(h, cx, "dense note before lock", |v| v.io.auto.saved()).await;
        fields(cx, "Item 0001", "");
        assert!(pending(cx));
        let editor = h
            .read_with(cx, |v, _| v.editors.current.clone().unwrap())
            .unwrap();
        cx.update(|cx| session::lock_all(cx));
        wait_for(h, cx, "local search on lock", |v| {
            v.access.frozen.is_some() && v.io.store.is_none()
        })
        .await;
        cx.update(|cx| assert!(editor.read(cx).check_find_closed()));
        return;
    }
    press(h, cx, "escape");
    h.update(cx, |v, _, cx| {
        use crate::editor_doc::Pos;
        v.editors.current.as_ref().unwrap().update(cx, |ed, cx| {
            ed.doc.select(
                Pos {
                    row: 3,
                    byte: "Проверить кадр".len(),
                },
                Pos {
                    row: 1,
                    byte: "В альбом войдут кадр 01 и ".len(),
                },
            );
            cx.notify();
        });
    })
    .unwrap();
    press(h, cx, "ctrl-h");
    fields(cx, "кадр", "снимок");
    click_filter(h, cx, "find-word");
    click_filter(h, cx, "find-scope");
    assert_eq!(results(cx).await, (2, false));
    filter_snapshot(h, cx, &format!("editor-scope-{theme}"));
    press(h, cx, "ctrl-alt-enter");
    let mut scoped = original.clone();
    scoped[1]["runs"][3]["text"] = "снимок 02".into();
    scoped[3]["runs"][1]["text"] = "снимок ".into();
    assert_eq!(editor_doc(h, cx), scoped);
    fields(cx, "снимок", "кадр");
    assert_eq!(
        results(cx).await,
        (2, false),
        "scope follows the longer replacement"
    );
    press(h, cx, "escape");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    press(h, cx, "ctrl-home");
    press(h, cx, "ctrl-f");
    fields(cx, "кадр", "план");
    assert!(!pending(cx), "a small literal stays synchronous");
    assert_eq!(results(cx).await, (6, false));
    click_filter(h, cx, "find-word");
    assert_eq!(results(cx).await, (4, false)); // exclude «раскадровке» and «кадр_03»
    click_filter(h, cx, "find-case");
    assert_eq!(results(cx).await, (2, false));
    press(h, cx, "alt-с");
    assert_eq!(results(cx).await, (4, false));
    press(h, cx, "alt-ц");
    assert_eq!(results(cx).await, (6, false));
    press(h, cx, "alt-w");
    assert_eq!(results(cx).await, (4, false));
    press(h, cx, "enter");
    press(h, cx, "ctrl-h");
    press(h, cx, "enter");
    let mut once = original.clone();
    once[1]["runs"][1]["text"] = "план 01".into();
    assert_eq!(editor_doc(h, cx), once);
    assert_eq!(results(cx).await, (3, false));
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    assert_eq!(results(cx).await, (4, false));

    click_filter(h, cx, "find-preserve");
    filter_snapshot(h, cx, &format!("editor-case-{theme}"));
    press(h, cx, "ctrl-alt-enter");
    let mut cased = original.clone();
    cased[1]["runs"][1]["text"] = "план 01".into();
    cased[1]["runs"][3]["text"] = "План 02".into();
    cased[3]["runs"][1]["text"] = "план ".into();
    cased[4]["text"] = "print(\"План 04\")".into();
    assert_eq!(editor_doc(h, cx), cased);
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    click_filter(h, cx, "find-preserve");
    let read = |cx: &mut AsyncApp, i: usize| {
        h.read_with(cx, |v, cx| {
            v.editors.current.as_ref().unwrap().read(cx).check_find()[i]
                .read(cx)
                .value()
        })
        .unwrap()
    };
    fields(cx, "черновик", "сцена");
    press(h, cx, "ctrl-h");
    press(h, cx, "up");
    assert_eq!(read(cx, 1), "план");
    press(h, cx, "down");
    assert_eq!(read(cx, 1), "сцена");
    press(h, cx, "ctrl-f");
    press(h, cx, "up");
    assert_eq!(read(cx, 0), "кадр");
    assert_eq!(results(cx).await, (4, false));
    click_filter(h, cx, "find-toggle-replace");
    press(h, cx, "ctrl-alt-enter");
    assert_eq!(editor_doc(h, cx), original, "hidden replacement cannot run");
    press(h, cx, "ctrl-h");
    press(h, cx, "up");
    assert_eq!(read(cx, 1), "план");
    // A bad edit must invalidate the previous hits before Ctrl+Alt+Enter.
    click_filter(h, cx, "find-regex");
    assert!(pending(cx), "even a small regex belongs to the worker");
    fields(cx, "кадр (", "Снимок $1");
    assert_eq!(results(cx).await, (0, true));
    press(h, cx, "ctrl-alt-enter");
    assert_eq!(editor_doc(h, cx), original);
    filter_snapshot(h, cx, &format!("editor-find-error-{theme}"));
    press(h, cx, "alt-к");
    assert_eq!(results(cx).await, (0, false));
    press(h, cx, "alt-r");
    assert_eq!(results(cx).await, (0, true));
    press(h, cx, "alt-w");
    fields(cx, "^", "→ ");
    assert_eq!(results(cx).await, (5, false));
    press(h, cx, "ctrl-alt-enter");
    assert_eq!(editor_doc(h, cx)[0]["runs"][0]["text"], "→ На побережье");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    press(h, cx, "alt-w");
    fields(cx, r"кадр (\d+)", "Снимок $1");
    assert_eq!(results(cx).await, (4, false));
    press(h, cx, "f3");
    filter_snapshot(h, cx, &format!("editor-find-{theme}"));

    // The third match spans different runs. The literal keeps its blue
    // colour and the captured digits must remain italic.
    click_filter(h, cx, "find-replace-all");
    let changed = editor_doc(h, cx);
    assert_eq!(changed[3]["runs"][1]["text"], "Снимок ");
    assert_eq!(changed[3]["runs"][1]["color"], "#458dd8");
    assert_eq!(changed[3]["runs"][2], original[3]["runs"][2]);
    assert_eq!(results(cx).await, (0, false));
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    assert_eq!(results(cx).await, (4, false));
    press(h, cx, "ctrl-y");
    assert_eq!(editor_doc(h, cx), changed);
    press(h, cx, "ctrl-z");
    assert_eq!(results(cx).await, (4, false));
    press(h, cx, "ctrl-alt-enter");
    assert_eq!(editor_doc(h, cx), changed);
    // A subsequent edit inside a field takes back its own undo shortcut.
    press(h, cx, "ctrl-h");
    fields(cx, r"кадр (\d+)", "План $1");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), changed);
    h.read_with(cx, |v, cx| {
        let [_, field] = v.editors.current.as_ref().unwrap().read(cx).check_find();
        assert_eq!(field.read(cx).as_str(), "Снимок $1");
    })
    .unwrap();
    press(h, cx, "escape");
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    press(h, cx, "ctrl-shift-z");
    assert_eq!(editor_doc(h, cx), changed);
    wait_for(h, cx, "editor find autosave", |v| v.io.auto.saved()).await;
}
