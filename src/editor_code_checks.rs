// Capture only the text passed to the injected writer. Tests never change or
// inspect the user's clipboard. Exercise click targets at their painted bounds.
async fn editor_code_controls(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    let dark = stage.ends_with("-dark");
    let locale = if dark { "ru" } else { "en" };
    h.update(cx, |v, _, cx| {
        v.dark = Some(dark);
        v.library.reveal = None;
        v.library.language.start(locale.to_owned());
        v.library.language.bind();
        cx.notify();
    })
    .unwrap();
    visit_undo_note(h, cx, "code");
    let original = editor_doc(h, cx);
    let source = original[1]["text"].as_str().unwrap();
    let ed = h
        .read_with(cx, |v, _| v.editors.current.clone().unwrap())
        .unwrap();
    let copied = Rc::new(RefCell::new(String::new()));
    let fail = Rc::new(std::cell::Cell::new(true));
    ed.update(cx, |e, _| {
        let (copied, fail) = (copied.clone(), fail.clone());
        e.check_login_writer(move |value| {
            if fail.get() {
                return false;
            }
            *copied.borrow_mut() = value.to_owned();
            true
        });
        assert_eq!(e.word_count(), 5);
        assert_eq!(
            e.word_label(locale).as_ref(),
            if dark { "5 сл." } else { "5 words" }
        );
    });
    click_filter(h, cx, "code-format-1");
    assert_eq!(editor_doc(h, cx), original);
    ed.read_with(cx, |e, _| {
        assert_eq!(e.doc.caret.row, 1);
        assert_eq!(e.doc.caret.byte, source.find('}').unwrap());
        assert_eq!(e.doc.caret, e.doc.anchor);
        let alert = e.code_alert().unwrap();
        assert_eq!(
            alert.as_ref(),
            if dark {
                "Ошибка JSON · строка 2, столбец 19"
            } else {
                "JSON error · line 2, column 19"
            }
        );
    });
    filter_snapshot(h, cx, &format!("{stage}-error"));
    h.update(cx, |_, w, cx| {
        ed.update(cx, |e, cx| e.replace_text_in_range(None, " 42", w, cx));
    })
    .unwrap();
    draw(h, cx);
    ed.read_with(cx, |e, _| {
        assert!(e.code_feedback.is_none());
        assert_eq!(e.word_count(), 6);
    });
    click_filter(h, cx, "code-min-1");
    let compact = r#"[{"ключ":"🚀","x":42}]"#;
    assert_eq!(editor_doc(h, cx)[1]["text"], compact);
    assert_eq!(ed.read_with(cx, |e, _| e.word_count()), 3);
    click_filter(h, cx, "code-copy-1");
    assert!(copied.borrow().is_empty());
    assert_eq!(
        ed.read_with(cx, |e, _| e.code_alert().unwrap()).as_ref(),
        if dark {
            "Не удалось скопировать"
        } else {
            "Could not copy"
        }
    );
    fail.set(false);
    click_filter(h, cx, "code-copy-1");
    assert_eq!(copied.borrow().as_str(), compact);
    ed.read_with(cx, |e, _| {
        assert!(e.code_alert().is_none());
        assert!(matches!(
            e.code_feedback.as_ref(),
            Some(crate::editor_code::Feedback::Copied { row: 1, .. })
        ));
    });
    filter_snapshot(h, cx, &format!("{stage}-copied"));
    press(h, cx, "ctrl-z");
    assert_eq!(ed.read_with(cx, |e, _| e.word_count()), 6);
    assert!(ed.read_with(cx, |e, _| e.code_feedback.is_none()));
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), original);
    assert_eq!(ed.read_with(cx, |e, _| e.word_count()), 5);
    for (offset, key, row) in [(0, "left", 0), (1, "right", 1), (source.len(),"right",2)] {
        h.update(cx,|_,w,cx|ed.update(cx,|e,cx|{
            e.focus.focus(w,cx);
            e.doc.caret.row = 1;
            e.doc.caret.byte = offset;
            e.doc.anchor = e.doc.caret;
            cx.notify();
        })).unwrap();
        draw(h,cx);
        if offset == 1 {
            press(h,cx,"tab");
            assert_eq!(editor_doc(h,cx)[1]["text"], format!("[\t{}", &source[1..]));
            press(h,cx,"ctrl-z");
            assert_eq!(editor_doc(h,cx),original);
        }
        press(h,cx,key);
        assert_eq!(ed.read_with(cx,|e,_|e.doc.caret.row),row);
    }

    // The local code selection must not swallow a full-note copy from a
    // neighbouring paragraph. Use the same injected writer as the buttons.
    let expected = videron_map::storage::editor_plain(&original);
    press(h, cx, "ctrl-a");
    filter_snapshot(h, cx, &format!("{stage}-all"));
    press(h, cx, "ctrl-c");
    assert_eq!(*copied.borrow(), expected);
    press(h, cx, "ctrl-x");
    press(h, cx, "delete");
    press(h, cx, "escape");
    assert_eq!(editor_doc(h, cx), original);

    // First Ctrl+A selects only the code, a repeat includes the whole note.
    press(h, cx, "left");
    press(h, cx, "ctrl-a");
    assert_eq!(ed.read_with(cx, |e, _| e.doc.selected()), source);
    copied.borrow_mut().clear();
    press(h, cx, "ctrl-a");
    press(h, cx, "ctrl-c");
    assert_eq!(*copied.borrow(), expected);
    press(h, cx, "escape");
    assert_eq!(editor_doc(h, cx), original);
}
