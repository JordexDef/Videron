// Click the per-element controls painted by GPUI. Deleting the sheet is a
// different action from removing the entire drawing with the block handle.
async fn sheet_mixed_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(stage.ends_with("-dark"));
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    let reopen = stage.starts_with("sheet-mixed-reopen-");
    let source = "direct-remove-1-0";
    let chart = "direct-remove-1-1";
    let check_remaining = |cx: &mut AsyncApp| {
        let body = editor_doc(h, cx);
        let items = body[1]["board"]["elements"].as_array().unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0]["id"], "locked");
        assert_eq!(items[0]["locked"], true);
        assert_eq!(items[1]["cells"]["A1"], "=#REF!+1");
        assert_eq!(items[2]["tableId"], "bill");
        FILTER_TARGETS.with(|buttons| buttons.borrow_mut().clear());
        h.update(cx, |_, _, cx| cx.notify()).unwrap();
        draw(h, cx);
        FILTER_TARGETS.with(|buttons| {
            let buttons = buttons.borrow();
            assert!(
                !buttons.contains_key(source),
                "locked chart must not have a remove button"
            );
            assert!(
                buttons.contains_key(chart),
                "the second table keeps its own control"
            );
        });
    };
    visit_undo_note(h, cx, "mixed");
    if !reopen {
        let original = editor_doc(h, cx);
        click_filter(h, cx, source);
        check_remaining(cx);
        press(h, cx, "ctrl-z");
        assert_eq!(
            editor_doc(h, cx),
            original,
            "one undo restores the source, chart and peer"
        );
        press(h, cx, "ctrl-y");
        wait_for(h, cx, "save direct peers", |v| v.io.auto.saved()).await;
    }
    check_remaining(cx);
    if reopen {
        filter_snapshot(h, cx, stage);
    }

    visit_undo_note(h, cx, "restored");
    let original = editor_doc(h, cx);
    assert_eq!(original.len(), 3);
    assert_eq!(original[1]["board"]["elements"][1]["tableId"], "source");
    if !reopen {
        // First check the chart-only command and restore it. The next click
        // removes the last table together with the linked chart.
        click_filter(h, cx, chart);
        let only_table = editor_doc(h, cx);
        let items = only_table[1]["board"]["elements"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], "source");
        press(h, cx, "ctrl-z");
        assert_eq!(editor_doc(h, cx), original);
        click_filter(h, cx, source);
        assert_eq!(
            editor_doc(h, cx),
            vec![original[0].clone(), original[2].clone()]
        );
        wait_for(h, cx, "save removed direct block", |v| v.io.auto.saved()).await;
        press(h, cx, "ctrl-z");
        assert_eq!(
            editor_doc(h, cx),
            original,
            "undo restores the drawing between paragraphs"
        );
        wait_for(h, cx, "save restored direct block", |v| v.io.auto.saved()).await;
        filter_snapshot(h, cx, stage);
    } else {
        // The restored chart must be a live direct control after startup.
        click_filter(h, cx, chart);
        assert_eq!(
            editor_doc(h, cx)[1]["board"]["elements"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        press(h, cx, "ctrl-z");
        assert_eq!(editor_doc(h, cx), original);
        wait_for(h, cx, "undo chart removal after reopening", |v| {
            v.io.auto.saved()
        })
        .await;
    }

    // Leave another copy deleted so the parent can check both durable states
    // in the same profile, before and after a fresh GPUI process.
    visit_undo_note(h, cx, "deleted");
    if !reopen {
        click_filter(h, cx, source);
        wait_for(h, cx, "save final direct block removal", |v| {
            v.io.auto.saved()
        })
        .await;
    }
    assert_eq!(
        editor_doc(h, cx),
        vec![original[0].clone(), original[2].clone()]
    );
}
