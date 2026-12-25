//! Integration check using the actual hit target and keyboard routing in
//! the native window. Only used by the isolated library restart fixture.
use crate::{MapView, session_checks::draw};
use gpui::*;

pub(crate) fn sketch_check(h: WindowHandle<MapView>, cx: &mut AsyncApp) {
    let ed = h
        .update(cx, |v, _, _| v.editors.current.as_ref().unwrap().clone())
        .unwrap();
    let (body, anchor, caret) = h
        .update(cx, |_, w, cx| {
            ed.update(cx, |v, cx| {
                let previous = (v.doc.body.clone(), v.doc.anchor, v.doc.caret);
                v.doc.select(Default::default(), Default::default());
                v.insert_widget("drawing", w, cx);
                previous
            })
        })
        .unwrap();
    draw(h, cx);
    let bounds = h
        .update(cx, |_, _, cx| ed.read(cx).widgets.pen.bounds.get())
        .unwrap();
    assert!(
        bounds.size.width > px(100.) && bounds.size.height > px(80.),
        "drawing bounds {bounds:?}"
    );
    let pt = |x, y| bounds.origin + point(bounds.size.width * x, bounds.size.height * y);
    let any = AnyWindowHandle::from(h);
    any.update(cx, |_, w, cx| {
        let start = pt(0.20f32, 0.42f32);
        let end = pt(0.72, 0.43);
        let button = MouseButton::Left;
        w.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: start,
                ..Default::default()
            }),
            cx,
        );
        w.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position: start,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        for position in [pt(0.30, 0.34), pt(0.45, 0.48), pt(0.58, 0.39), end] {
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    pressed_button: Some(button),
                    position,
                    ..Default::default()
                }),
                cx,
            );
        }
        w.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position: end,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
    })
    .unwrap();
    draw(h, cx);
    let dark = h
        .update(cx, |v, w, cx| {
            let e = ed.read(cx);
            let stroke = &e.doc.body[0]["board"]["elements"][0];
            assert_eq!(stroke["type"], "pen");
            assert!(stroke["points"].as_array().unwrap().len() >= 4);
            v.dark(w)
        })
        .unwrap();
    any.update(cx, |_, w, _| {
        w.render_to_image()
            .unwrap()
            .save(if dark {
                "output/editor-sketch-dark.png"
            } else {
                "output/editor-sketch-light.png"
            })
            .unwrap()
    })
    .unwrap();
    let undo = |cx: &mut AsyncApp| {
        any.update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse("ctrl-z").unwrap(), cx)
        })
        .unwrap();
        draw(h, cx);
    };
    undo(cx);
    h.update(cx, |_, _, cx| {
        assert!(
            ed.read(cx).doc.body[0]["board"]["elements"]
                .as_array()
                .unwrap()
                .is_empty()
        )
    })
    .unwrap();
    undo(cx);
    h.update(cx, |v, _, cx| {
        assert_eq!(v.editors.current.as_ref(), Some(&ed));
        ed.update(cx, |e, cx| {
            assert_eq!(e.doc.body, body);
            e.doc.select(anchor, caret);
            cx.notify();
        });
    })
    .unwrap();
    draw(h, cx);
}
