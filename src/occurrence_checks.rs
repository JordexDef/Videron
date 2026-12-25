// Sample the fill actually submitted to the window. An address or a caret
// alone would still pass if painting stopped or the content mask clipped it.
struct SearchPaint {
    location: videron_map::full_text::Location,
    rect: Bounds<Pixels>,
    clip: Bounds<Pixels>,
    opacity: f32,
}

thread_local! {
    static SEARCH_PAINT: RefCell<Option<SearchPaint>> = const { RefCell::new(None) };
}

pub(super) fn painted_search_match(
    location: &videron_map::full_text::Location,
    rect: Bounds<Pixels>,
    clip: Bounds<Pixels>,
    opacity: f32,
) {
    SEARCH_PAINT.with(|last| {
        *last.borrow_mut() = Some(SearchPaint {
            location: location.clone(),
            rect,
            clip,
            opacity,
        });
    });
}

fn visible_search_paint(h: WindowRef, cx: &mut AsyncApp) -> SearchPaint {
    SEARCH_PAINT.with(|last| last.borrow_mut().take());
    h.update(cx, |v, _, cx| {
        let ed = v.editors.current.as_ref().unwrap();
        let target = ed.read(cx).expanded_board().unwrap_or_else(|| ed.clone());
        target.update(cx, |_, cx| cx.notify());
    })
    .unwrap();
    draw(h, cx);
    let paint = SEARCH_PAINT
        .with(|last| last.borrow_mut().take())
        .expect("no search fill");
    let rect = paint.rect;
    assert!(paint.opacity > 0. && rect.size.width > px(12.) && rect.size.height > px(6.));
    assert!(
        paint.clip.contains(&rect.origin) && paint.clip.contains(&rect.bottom_right()),
        "search highlight clipped: {rect:?} in {:?}",
        paint.clip
    );
    paint
}

// Exercise results in the real search popup, including its asynchronous
// second page of matches and the return trip through the native editor.
async fn occurrence_at(h: WindowRef, cx: &mut AsyncApp, wanted: usize) {
    wait_for(h, cx, "load search occurrences", |v| {
        v.search.open && v.search.check_occurrences().is_some()
    })
    .await;
    h.read_with(cx, |v, cx| {
        assert_eq!(v.search.check_input().read(cx).as_str(), "маяк");
        assert_eq!(v.search.check_occurrences(), Some((3, wanted)));
    })
    .unwrap();
}

async fn journal_match(h: WindowRef, cx: &mut AsyncApp, row: usize, word: &str) {
    use videron_map::full_text::Target;
    wait_for(h, cx, "open journal at search result", |v| {
        !v.search.open && v.preview_id() == Some("journal")
    })
    .await;
    // The paint after the jump may reposition a windowed row.
    draw(h, cx);
    draw(h, cx);
    let paint = visible_search_paint(h, cx);
    h.read_with(cx, |v, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        let location = ed.check_search_location().expect("highlight missing");
        assert_eq!(paint.location, location);
        assert_eq!(location.field, Target::Block(row));
        assert_eq!(ed.doc.caret.row, row);
        assert_eq!(ed.doc.caret.byte, location.range.start);
        assert_eq!(&ed.doc.text(row)[location.range], word);
        assert!(
            ed.check_reading().0 > 0,
            "still at the beginning of the note"
        );
        assert!(ed.check_search_visible(), "match outside viewport");
    })
    .unwrap();
}

async fn distant_search_matches(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    use videron_map::full_text::Target;
    press(h, cx, "ctrl-k");
    global_query(h, cx, "экватор", &["journal"]).await;
    press(h, cx, "enter");
    journal_match(h, cx, 38, "экватор").await;
    filter_snapshot(h, cx, &format!("search-paragraph-39-{theme}"));

    press(h, cx, "ctrl-shift-f");
    global_query(h, cx, "гидрофон", &["journal"]).await;
    press(h, cx, "enter");
    journal_match(h, cx, 65, "гидрофон").await;
    h.read_with(cx, |v, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert_eq!(ed.doc.body[65]["language"], "json");
        let prefix = &ed.doc.text(65)[..ed.doc.caret.byte];
        assert_eq!(prefix.matches('\n').count() + 1, 163);
        assert_eq!(v.search_return.check_line(), Some(163));
        let (row, within, ..) = ed.check_reading();
        assert_eq!(row, 65);
        assert!(within > 1000, "did not scroll inside the code block");
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("search-json-163-{theme}"));

    // Both the drawing block and the caption within it are below the fold.
    h.update(cx, |v, w, cx| v.open_target("diagram", w, cx).unwrap())
        .unwrap();
    draw(h, cx);
    h.read_with(cx, |v, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert!(ed.scroll.bottom_item() < 40, "drawing already visible");
    })
    .unwrap();
    press(h, cx, "ctrl-shift-f");
    global_query(h, cx, "фарватер", &["diagram"]).await;
    press(h, cx, "ctrl-enter");
    highlighted_map(h, cx, FOLDERS, 1).await;
    visible_map_hits(h, cx, &[("diagram", true)]);
    press(h, cx, "enter");
    wait_for(h, cx, "open drawing via highlighted map", |v| {
        v.preview_id() == Some("diagram")
    })
    .await;
    draw(h, cx);
    draw(h, cx);
    let paint = visible_search_paint(h, cx);
    h.update(cx, |v, w, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        let child = ed
            .expanded_board()
            .expect("did not open the embedded drawing");
        let board = child.read(cx);
        assert!(board.focus.is_focused(w));
        assert_eq!(ed.check_search_location(), Some(paint.location.clone()));
        assert_eq!(board.check_search_location(), Some(paint.location.clone()));
        assert_eq!(
            paint.location.field,
            Target::Canvas {
                block: Some(40),
                element: 1,
                sub: None,
                cell: None,
            }
        );
        let caption = ed.doc.body[40]["board"]["elements"][1]["label"]
            .as_str()
            .unwrap();
        assert_eq!(&caption[paint.location.range], "фарватер");
        let viewport = board.check_surface();
        assert!(
            viewport.contains(&paint.rect.origin) && viewport.contains(&paint.rect.bottom_right())
        );
        assert!(board.check_canvas_screen(p(120., 55.)).y < viewport.top());
        assert!(viewport.contains(&board.check_canvas_screen(p(200., 2455.))));
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("search-caption-{theme}"));
    press(h, cx, "escape");
    draw(h, cx);
    draw(h, cx);
    h.read_with(cx, |v, cx| {
        let ed = v.editors.current.as_ref().unwrap().read(cx);
        assert!(ed.expanded_board().is_none());
        assert!(ed.scroll.offset().y < px(0.));
        // GPUI stores child bounds before the viewport translation.
        let mut drawing = ed.scroll.bounds_for_item(40).unwrap();
        drawing.origin += ed.scroll.offset();
        assert!(drawing.intersects(&ed.scroll.bounds()));
    })
    .unwrap();
    camera_action(h, cx, Action::Close);
    press(h, cx, "escape");
    camera_action(h, cx, Action::Close);
}

async fn occurrence_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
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
    distant_search_matches(h, cx, theme).await;
    press(h, cx, "ctrl-k");
    global_query(h, cx, "маяк", &["journal", "route"]).await;
    click_filter(h, cx, "toggle");
    filtered(h, cx, "type-text", &["journal"]).await;
    click_filter(h, cx, "toggle");

    click_filter(h, cx, "occurrences");
    occurrence_at(h, cx, 0).await;
    press(h, cx, "alt-right");
    occurrence_at(h, cx, 1).await;
    press(h, cx, "alt-left");
    occurrence_at(h, cx, 0).await;
    press(h, cx, "escape");
    assert_eq!(global_hits(h, cx).await, ["journal"]);
    assert!(
        h.read_with(cx, |v, _| v.search.check_occurrences().is_none())
            .unwrap()
    );

    click_filter(h, cx, "occurrences");
    occurrence_at(h, cx, 0).await;
    press(h, cx, "alt-right");
    occurrence_at(h, cx, 1).await;
    filter_snapshot(h, cx, stage);
    press(h, cx, "enter");
    journal_match(h, cx, 150, "маяк").await;
    filter_snapshot(h, cx, &format!("search-jump-{theme}"));

    // Restore both the query and the selected match. A single click on
    // another row must work even when its note is already open.
    press(h, cx, "ctrl-shift-f");
    occurrence_at(h, cx, 1).await;
    click_filter(h, cx, "occurrence-2");
    journal_match(h, cx, 177, "Маяк").await;
    // A fast Enter should reach the selected code block even if the outer
    // list has finished loading but the inner request is still in flight.
    press(h, cx, "ctrl-shift-f");
    press(h, cx, "enter");
    journal_match(h, cx, 177, "Маяк").await;
    click_filter(h, cx, "return-search");
    occurrence_at(h, cx, 2).await;
    press(h, cx, "escape");
    assert_eq!(global_hits(h, cx).await, ["journal"], "lost text filter");
    filtered(h, cx, "reset", &["journal", "route"]).await;

    press(h, cx, "down");
    press(h, cx, "enter");
    wait_for(h, cx, "open CSV at search line", |v| {
        !v.search.open && v.preview_id() == Some("route")
    })
    .await;
    assert_eq!(
        h.read_with(cx, |v, _| v.search_return.check_line())
            .unwrap(),
        Some(10_003)
    );
    filter_snapshot(h, cx, &format!("search-data-line-{theme}"));

    // Go across a page boundary in both directions. No repeated positions.
    press(h, cx, "ctrl-shift-f");
    global_query(h, cx, "Причал", &["route"]).await;
    click_filter(h, cx, "occurrences");
    wait_for(h, cx, "first page", |v| {
        v.search.check_occurrences() == Some((256, 0))
    })
    .await;
    for _ in 0..51 {
        press(h, cx, "pagedown");
    }
    assert_eq!(
        h.read_with(cx, |v, _| v.search.check_occurrences())
            .unwrap(),
        Some((256, 255))
    );
    press(h, cx, "alt-right");
    wait_for(h, cx, "second page", |v| {
        v.search.check_occurrences() == Some((256, 0))
    })
    .await;
    press(h, cx, "enter");
    assert_eq!(
        h.read_with(cx, |v, _| v.search_return.check_line())
            .unwrap(),
        Some(258)
    );
    press(h, cx, "ctrl-shift-f");
    wait_for(h, cx, "restored second page", |v| {
        v.search.check_occurrences() == Some((256, 0))
    })
    .await;
    press(h, cx, "alt-left");
    wait_for(h, cx, "previous page", |v| {
        v.search.check_occurrences() == Some((256, 255))
    })
    .await;
    press(h, cx, "enter");
    assert_eq!(
        h.read_with(cx, |v, _| v.search_return.check_line())
            .unwrap(),
        Some(257)
    );

    // Same ID in another project must not restore the previous line/query.
    switch(h, cx, "Работа");
    active(h, cx, "Работа").await;
    h.read_with(cx, |v, _| {
        assert!(v.search.check_clean());
        assert_eq!(v.search_return.check_line(), None);
    })
    .unwrap();
    press(h, cx, "ctrl-k");
    global_query(h, cx, "маяк", &[]).await;
    press(h, cx, "escape");
}
