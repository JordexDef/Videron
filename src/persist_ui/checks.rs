//! Runs on the keyboard scenario's disposable, open note.
use super::*;
use crate::session_checks::{draw, wait_for};

pub(crate) async fn check_editor_focus(h: WindowHandle<MapView>, cx: &mut AsyncApp) {
    let press = |cx: &mut AsyncApp, key: &'static str| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| {
                w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx)
            })
            .unwrap();
        draw(h, cx);
    };
    draw(h, cx);
    let (previous, title) = h
        .update(cx, |v, w, cx| {
            let previous = w.focused(cx);
            let editor = v.editors.current.as_ref().unwrap().read(cx);
            let title = editor.title.read(cx).focus_handle(cx);
            title.focus(w, cx);
            (previous, title)
        })
        .unwrap();
    draw(h, cx);
    for key in ["ctrl-s", "ctrl-Ы"] {
        h.update(cx, |v, w, _| {
            assert!(title.is_focused(w));
            v.notice = None;
        })
        .unwrap();
        press(cx, key);
        wait_for(h, cx, "keyboard save", |v| {
            v.notice == Some("Файл сохранён")
        })
        .await;
        h.update(cx, |_, w, _| {
            assert!(title.is_focused(w), "title lost focus after {key}");
        })
        .unwrap();
    }
    h.update(cx, |v, w, cx| v.act(Action::ProtectNote, w, cx))
        .unwrap();
    draw(h, cx);
    for (key, confirmation) in [
        ("shift-tab", true),
        ("shift-tab", false),
        ("tab", true),
        ("tab", false),
        ("ctrl-tab", true),
        ("tab", false),
    ] {
        press(cx, key);
        h.update(cx, |v, w, cx| {
            let dialog = v.io.dialog.as_ref().unwrap();
            let target = if confirmation {
                &dialog.again
            } else {
                &dialog.input
            };
            assert!(
                target.as_ref().unwrap().focus_handle(cx).is_focused(w),
                "{key}"
            );
            assert_eq!(v.preview_id(), Some("plan"));
        })
        .unwrap();
    }
    // Hold the transient write barrier for a deterministic frame. An actual
    // disk write can finish before the first key arrives on a fast machine.
    h.update(cx, |v, _, cx| {
        assert!(v.io.busy.is_none());
        v.io.busy = Some("Сохраняю изменения…");
        cx.notify();
    })
    .unwrap();
    for key in ["escape", "tab", "shift-tab", "enter", "ctrl-w"] {
        press(cx, key);
        h.update(cx, |v, _, _| {
            assert!(v.io.dialog.is_some() && v.io.busy.is_some(), "{key}");
            assert_eq!(v.preview_id(), Some("plan"));
        })
        .unwrap();
    }
    h.update(cx, |v, _, cx| {
        v.io.busy = None;
        v.io.refocus = true;
        cx.notify();
    })
    .unwrap();
    press(cx, "escape");
    h.update(cx, |v, w, _| {
        assert!(!v.io.blocked());
        assert!(title.is_focused(w), "cancel should restore the title");
        assert!(v.io.editor_focus.is_none());
    })
    .unwrap();
    if let Some(previous) = previous {
        h.update(cx, |_, w, cx| previous.focus(w, cx)).unwrap();
        draw(h, cx);
    }
}
