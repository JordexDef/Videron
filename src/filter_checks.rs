// Track controls in the actual desktop window. GPUI exposes debug_bounds
// only in VisualTestContext. A zero-layout canvas records the painted box
// without intercepting pointer events or depending on font metrics.
thread_local! {
    static FILTER_TARGETS: RefCell<std::collections::HashMap<String, Bounds<Pixels>>> = RefCell::new(std::collections::HashMap::new());
}

pub(super) fn watch_filter<T: ParentElement>(control: T, id: impl Into<String>) -> T {
    let id = id.into();
    control.child(
        canvas(
            |_, _, _| (),
            move |bounds, _, _, _| {
                FILTER_TARGETS.with(|buttons| {
                    buttons.borrow_mut().insert(id, bounds);
                });
            },
        )
        .absolute()
        .inset_0(),
    )
}

fn filter_target_center(h: WindowRef, cx: &mut AsyncApp, id: &str) -> Point<Pixels> {
    FILTER_TARGETS.with(|buttons| buttons.borrow_mut().clear());
    h.update(cx, |_, _, cx| cx.notify()).unwrap();
    draw(h, cx);
    FILTER_TARGETS.with(|buttons| {
        let buttons = buttons.borrow();
        buttons
            .get(id)
            .unwrap_or_else(|| panic!("missing {id}, visible: {:?}", buttons.keys()))
            .center()
    })
}

pub(super) fn click_filter(h: WindowRef, cx: &mut AsyncApp, id: &str) {
    let at = filter_target_center(h, cx, id);
    click(h, cx, at.x.into(), at.y.into());
}

fn filter_snapshot(h: WindowRef, cx: &mut AsyncApp, name: &str) {
    draw(h, cx);
    AnyWindowHandle::from(h)
        .update(cx, |_, w, _| {
            w.render_to_image()
                .unwrap()
                .save(format!("output/{name}.png"))
                .unwrap()
        })
        .unwrap();
}

async fn filtered(h: WindowRef, cx: &mut AsyncApp, id: &str, expected: &[&str]) {
    click_filter(h, cx, id);
    let hits = global_hits(h, cx).await;
    h.read_with(cx, |v, _| {
        assert_eq!(v.search.check_error(), None, "control {id}");
    })
    .unwrap();
    assert_eq!(hits, expected, "control {id}");
}

async fn filter_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use crate::search_scope::{Scope, choices};
    let all: &[&str] = &["beacon", "quick", "data", "diary", "chart", "seat"];
    let atlas: &[&str] = &["data", "diary", "chart"];
    let theme = if stage.ends_with("-dark") {
        "dark"
    } else {
        "light"
    };
    active(h, cx, "Личное").await;
    let (parent, child, grid) = h
        .update(cx, |v, _, cx| {
            assert!(v.search.check_clean());
            v.dark = Some(theme == "dark");
            v.library.reveal = None;
            cx.notify();
            let options = choices(&v.maps[FOLDERS..], &v.explorer.index);
            let folder = |id: &str| {
                options
                    .iter()
                    .position(|row| row.scope == Scope::Folder(id.into()))
                    .unwrap()
            };
            (
                folder("atlas"),
                folder("shores"),
                options.iter().position(|row| row.grid).unwrap(),
            )
        })
        .unwrap();
    press(h, cx, "ctrl-k");
    global_query(h, cx, "Маяк", all).await;
    click_filter(h, cx, "toggle");

    // The title, tag, body and hidden credential all use the same search term.
    // Searching a field should not fall through to another field on a miss.
    filtered(h, cx, "field-title", &["beacon"]).await;
    filtered(h, cx, "field-tags", &["quick"]).await;
    filtered(h, cx, "field-body", &["data", "diary", "chart", "seat"]).await;
    filtered(h, cx, "type-text", &["diary", "seat"]).await;
    filtered(h, cx, "type-quick", &[]).await;
    filtered(h, cx, "field-all", &["quick"]).await;
    filtered(h, cx, "type-canvas", &["chart"]).await;
    filtered(h, cx, "type-data", &["data"]).await;
    filtered(h, cx, "type-all", all).await;
    filtered(h, cx, "case", &["beacon", "data", "chart"]).await;
    filtered(h, cx, "pinned", &["beacon"]).await;
    filtered(h, cx, "case", &["beacon", "seat"]).await;
    // An empty query must not bypass pinned/type/scope restrictions via recent hits.
    global_query(h, cx, "", &["beacon", "seat"]).await;
    global_query(h, cx, "Маяк", &["beacon", "seat"]).await;
    filtered(h, cx, "reset", all).await;

    // Real menu rows include root, folders, nested folders and grids.
    click_filter(h, cx, "scope");
    press(h, cx, "escape");
    assert_eq!(global_hits(h, cx).await, all);
    click_filter(h, cx, "scope");
    filter_snapshot(h, cx, &format!("search-scopes-{theme}"));
    filtered(h, cx, "scope-1", &["beacon", "quick"]).await;
    click_filter(h, cx, "scope");
    filtered(h, cx, &format!("scope-{grid}"), &["seat"]).await;
    click_filter(h, cx, "scope");
    filtered(h, cx, &format!("scope-{child}"), &["diary", "chart"]).await;
    click_filter(h, cx, "scope");
    filtered(h, cx, &format!("scope-{parent}"), atlas).await;
    filtered(h, cx, "field-body", atlas).await;
    filter_snapshot(h, cx, stage);
    click_filter(h, cx, "toggle");
    filter_snapshot(h, cx, &format!("search-filters-summary-{theme}"));

    // Mimic a refresh of the directory while the scoped search is open.
    // Never broaden to the workspace just because the folder went missing.
    let markers = h
        .update(cx, |v, _, cx| {
            let markers = std::mem::take(&mut v.maps[FOLDERS].markers);
            v.sync_explorer(false);
            cx.notify();
            markers
        })
        .unwrap();
    draw(h, cx);
    assert!(global_hits(h, cx).await.is_empty());
    assert_eq!(
        h.read_with(cx, |v, _| v.search.check_error()).unwrap(),
        Some("Папка или сетка недоступна")
    );
    h.update(cx, |v, _, cx| {
        v.maps[FOLDERS].markers = markers;
        v.sync_explorer(false);
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    assert_eq!(global_hits(h, cx).await, atlas);
    filtered(h, cx, "reset", all).await;
    h.read_with(cx, |v, cx| {
        assert_eq!(v.search.check_input().read(cx).as_str(), "Маяк")
    })
    .unwrap();

    // Supersede both a malformed pattern and a valid one before either finishes.
    click_filter(h, cx, "toggle");
    click_filter(h, cx, "regex");
    for q in ["[", r"маяк\s+42", r"маяк\s+[0-9]{2}"] {
        set_global_query(h, cx, q);
    }
    assert_eq!(global_hits(h, cx).await, atlas);
    global_query(h, cx, "[порт", &[]).await;
    assert!(
        h.read_with(cx, |v, _| v.search.check_error().is_some())
            .unwrap()
    );
    filter_snapshot(h, cx, &format!("search-filters-regex-{theme}"));
    filtered(h, cx, "literal", &["quick"]).await;
    h.read_with(cx, |v, cx| {
        assert_eq!(v.search.check_input().read(cx).as_str(), "[порт")
    })
    .unwrap();

    // A previous filter and any pending reply should disappear with this popup.
    click_filter(h, cx, "pinned");
    press(h, cx, "escape");
    assert!(h.read_with(cx, |v, _| v.search.check_clean()).unwrap());
    press(h, cx, "ctrl-k");
    global_query(h, cx, "Маяк", all).await;
    press(h, cx, "escape");
}
