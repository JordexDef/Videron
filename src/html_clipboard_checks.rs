// Deliberately unavailable during ordinary screenshots. xclip is used here
// only as an independent X11 selection owner/reader under an isolated Xvfb.
async fn clipboard_html(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    assert_eq!(std::env::var("VD_TEST_XCLIP").as_deref(), Ok("isolated"));
    let display = std::env::var("DISPLAY").unwrap();
    assert!(
        display
            .strip_prefix(':')
            .and_then(|d| d.split('.').next()?.parse::<u32>().ok())
            .is_some_and(|id| id >= 2)
    );
    h.update(cx, |v, _, cx| {
        assert_eq!(cx.compositor_name(), "X11");
        v.dark = Some(theme == "dark");
        cx.notify();
    })
    .unwrap();
    visit_undo_note(h, cx, "prose");
    let before = editor_doc(h, cx);
    history_text(h, cx, "Existing note");
    if std::env::var("VD_TEST_XKB").as_deref() == Ok("us-intl") {
        compose_x11(h, cx).await;
    }
    let source = r#"<p><strong>Альфа</strong> <em>Beta</em><script>hidden-script()</script><a href="file:///ignored"></a></p>"#;
    // Keep xclip in the foreground so the fixture never outlives the test.
    struct Writer(std::process::Child);
    impl Drop for Writer {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let mut writer = Writer(
        Command::new("xclip")
            .args([
                "-selection",
                "clipboard",
                "-target",
                "text/html",
                "-in",
                "-quiet",
            ])
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    writer
        .0
        .stdin
        .take()
        .unwrap()
        .write_all(source.as_bytes())
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(180))
        .await;
    press(h, cx, "ctrl-a");
    press(h, cx, "ctrl-v");
    history_text(h, cx, "Альфа Beta");
    let rich = editor_doc(h, cx);
    let spans = rich[0]["runs"].as_array().unwrap();
    assert!(
        spans
            .iter()
            .any(|r| r["text"] == "Альфа" && r["bold"] == true)
    );
    assert!(
        spans
            .iter()
            .any(|r| r["text"] == "Beta" && r["italic"] == true)
    );
    filter_snapshot(h, cx, &format!("clipboard-html-{theme}"));
    press(h, cx, "ctrl-a");
    press(h, cx, "ctrl-c");
    for target in ["text/html", "UTF8_STRING"] {
        let output = cx
            .background_executor()
            .spawn(async move {
                Command::new("timeout")
                    .args([
                        "5s",
                        "xclip",
                        "-selection",
                        "clipboard",
                        "-target",
                        target,
                        "-out",
                    ])
                    .output()
                    .unwrap()
            })
            .await;
        assert!(output.status.success());
        let received = String::from_utf8(output.stdout).unwrap();
        if target == "text/html" {
            assert!(received.contains("<b>Альфа</b>") && received.contains("<i>Beta</i>"));
            assert!(!received.contains("hidden-script") && !received.contains("file:"));
        } else {
            assert_eq!(received, "Альфа Beta")
        }
    }
    press(h, cx, "ctrl-z");
    assert_eq!(editor_doc(h, cx), before);
    press(h, cx, "ctrl-a");
    press(h, cx, "ctrl-v");
    assert_eq!(editor_doc(h, cx), rich);
    wait_for(h, cx, "save rich paste", |v| v.io.auto.saved()).await;
}

// The disposable display uses us(intl) with a dead acute key. Deliver events
// exclusively to this application's own drawable, never to the focused desktop.
async fn compose_x11(h: WindowRef, cx: &mut AsyncApp) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::protocol::xproto::{
        ConnectionExt, EventMask, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, KeyPressEvent,
    };
    let id: u32 = h.update(cx, |_, w, _| {
        match HasWindowHandle::window_handle(w).unwrap().as_raw() {
            RawWindowHandle::Xcb(h) => h.window.get(),
            RawWindowHandle::Xlib(h) => h.window.try_into().unwrap(),
            _ => panic!("expected X11 on a disposable Xvfb"),
        }
    }).unwrap();
    let (conn, _) = x11rb::connect(None).unwrap();
    let root = conn.get_geometry(id).unwrap().reply().unwrap().root;
    press(h, cx, "ctrl-a");
    for (detail, keysym) in [(48, 0xfe51), (26, 0x65)] {
        let map = conn.get_keyboard_mapping(detail, 1).unwrap().reply().unwrap();
        assert_eq!(map.keysyms[0], keysym, "expected XKB us(intl)");
        for (response_type, mask) in [
            (KEY_PRESS_EVENT, EventMask::KEY_PRESS),
            (KEY_RELEASE_EVENT, EventMask::KEY_RELEASE),
        ] {
            let event = KeyPressEvent {
                response_type, detail, root, event: id, same_screen: true,
                ..Default::default()
            };
            conn.send_event(false, id, mask, event).unwrap().check().unwrap();
        }
        cx.background_executor().timer(Duration::from_millis(50)).await;
    }
    history_text(h, cx, "é");
    press(h, cx, "ctrl-z");
    history_text(h, cx, "Existing note");
}
