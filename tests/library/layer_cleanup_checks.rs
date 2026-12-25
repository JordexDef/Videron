// The debounce, the regex deadline and the queued Enter belong to one query.
// Perform the cancellation in the same event, before the executor can deliver
// any reply, even on a fast machine or a very slow debug draw.
fn pending_search_action(
    h: WindowRef,
    cx: &mut AsyncApp,
    action: impl FnOnce(&mut MapView, &mut Window, &mut Context<MapView>),
) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    h.update(cx, |v, w, cx| v.open_search(w, cx)).unwrap();
    draw(h, cx);
    let (expanded, regex) = h
        .read_with(cx, |v, _| v.search.check_regex_controls())
        .unwrap();
    if !expanded {
        click_filter(h, cx, "toggle");
    }
    if !regex {
        click_filter(h, cx, "regex");
    }
    h.update(cx, |v, w, cx| {
        let input = v.search.check_input();
        input.update(cx, |f, cx| {
            f.replace_text_in_range(Some(0..usize::MAX), "Пл[а]н", w, cx)
        });
        v.search_key(&Keystroke::parse("enter").unwrap(), w, cx);
        let cancel = v.search.check_deferred_open();
        assert!(!cancel.load(std::sync::atomic::Ordering::Relaxed));
        action(v, w, cx);
        cancel
    })
    .unwrap()
}

async fn layer_cleanup_checks(h: WindowRef, cx: &mut AsyncApp, dark: bool) {
    use library_ui::Page;
    use std::{cell::Cell, rc::Rc, sync::atomic::Ordering};
    let path = h
        .update(cx, |v, w, cx| {
            v.focus.focus(w, cx);
            v.transition.freeze(18);
            v.cue_map_note(0);
            cx.notify();
            v.io.store.as_ref().unwrap().path().to_owned()
        })
        .unwrap();
    draw(h, cx);
    assert!(h.read_with(cx, |v, _| v.transition.visiting()).unwrap());

    let mut previous = None;
    let cancelled = pending_search_action(h, cx, |v, w, cx| {
        assert!(!v.transition.visiting());
        previous = Some(v.search.check_input());
        v.search_key(&Keystroke::parse("escape").unwrap(), w, cx);
        assert!(v.search.check_clean() && v.focus.is_focused(w));
        v.open_search(w, cx);
    });
    assert!(cancelled.load(Ordering::Relaxed));
    global_query(h, cx, "План", &["plan"]).await;
    h.update(cx, |v, w, cx| {
        let input = v.search.check_input();
        let previous = previous.take().unwrap();
        assert_ne!(input.entity_id(), previous.entity_id());
        // Even a still-referenced old field has lost its observer.
        previous.update(cx, |f, cx| {
            f.replace_text_in_range(Some(0..usize::MAX), "Другое", w, cx)
        });
        assert!(input.read(cx).focus_handle(cx).is_focused(w));
    })
    .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(100))
        .await;
    assert_eq!(global_hits(h, cx).await, ["plan"]);
    press(h, cx, "escape");

    // Close the import layer during a real file read, reopen the workspace
    // menu, and give an unrelated text field focus in the replacement form.
    let worker = h
        .update(cx, |v, w, cx| {
            v.catalog_action(Catalog::Import(import_ui::Action::Open), w, cx);
            v.read_import(
                vec![path.with_file_name("Отложено.md")],
                Some(videron_map::note_import::Mode::File),
                FOLDERS,
                cx,
            );
            let panel = v.library.importing.as_ref().unwrap();
            assert!(panel.busy);
            let worker = panel.check_worker();
            v.dismiss_session_menu(w, cx);
            assert!(v.library.opened.is_none() && v.library.importing.is_none());
            v.act(Action::SessionMenu, w, cx);
            v.catalog_action(Catalog::Create, w, cx);
            worker
        })
        .unwrap();
    wait_for(h, cx, "closed import worker", |_| {
        worker.upgrade().is_none()
    })
    .await;
    let form_focused = |cx: &mut AsyncApp| {
        h.update(cx, |v, w, cx| {
            assert!(matches!(v.library.page, Page::Create) && v.access.menu);
            assert!(
                v.library
                    .name
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(w)
            );
            assert!(v.library.importing.is_none() && v.io.error.is_none());
            assert!(v.search.check_clean() && v.preview.is_none() && v.scene().nodes.len() == 1);
        })
        .unwrap();
    };
    form_focused(cx);
    let file = workspace_file::load_file(&path.with_file_name("other.json"), None).unwrap();
    let options = cx.update(|cx| window_options(true, cx));
    let second = cx
        .open_window(options, move |w, cx| {
            cx.new(move |cx| {
                let mut view = MapView::initial(w, cx, Some(file));
                view.dark = Some(dark);
                view
            })
        })
        .await
        .unwrap();
    second
        .update(cx, |_, w, _| w.resize(size(px(1220.), px(840.))))
        .unwrap();
    for _ in 0..50 {
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
        if second.update(cx, |_, w, _| viewport(w).x > 800.).unwrap() {
            break;
        }
    }
    draw(second, cx);
    let closed = pending_search_action(second, cx, |v, w, cx| {
        assert!(
            v.search
                .check_input()
                .read(cx)
                .focus_handle(cx)
                .is_focused(w)
        );
        w.remove_window();
    });
    wait_for(h, cx, "closed window search cancelled", |_| {
        closed.load(Ordering::Relaxed)
    })
    .await;
    assert!(second.read_with(cx, |_, _| ()).is_err());
    form_focused(cx);
    dismiss_workspace_panel(h, cx);
    h.update(cx, |v, w, cx| {
        assert!(v.focus.is_focused(w));
        v.notice = Some("Закреплено");
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    assert!(
        h.read_with(cx, |v, _| v.library.toast_timer.is_some())
            .unwrap()
    );
    let locked = pending_search_action(h, cx, |_, _, cx| session::lock_all(cx));
    wait_for(h, cx, "lock with deferred Enter", |v| {
        v.access
            .frozen
            .as_ref()
            .is_some_and(|s| s.pending.is_none())
            && v.io.store.is_none()
    })
    .await;
    assert!(locked.load(Ordering::Relaxed));
    let quiet = |cx: &mut AsyncApp| {
        h.update(cx, |v, w, cx| {
            assert!(v.focus.is_focused(w) && v.shielded() && !session::pending(cx));
            assert!(v.search.check_clean() && v.search_return.check_line().is_none());
            assert!(!v.access.menu && v.library.opened.is_none() && v.library.name.is_none());
            assert!(
                !v.transition.visiting()
                    && v.library.toast_timer.is_none()
                    && v.library.toast.is_none()
            );
            assert!(v.preview.is_none() && v.io.store.is_none() && v.notice.is_none());
            (v.frames, cx.entity())
        })
        .unwrap()
    };
    let (frames, view) = quiet(cx);
    let notifications = Rc::new(Cell::new(0));
    let count = notifications.clone();
    let _watch = cx.update(|cx| cx.observe(&view, move |_, _| count.set(count.get() + 1)));
    // Include the longest superseded timer, not just the 50 ms debounce.
    // A hidden window counts both redraws and invalidations that would have
    // requested another frame if the window were visible.
    cx.background_executor()
        .timer(Duration::from_millis(4200))
        .await;
    assert_eq!(quiet(cx).0, frames);
    assert_eq!(notifications.get(), 0);
}
