async fn ai_checks(h: WindowRef, cx: &mut AsyncApp) {
    let isolated =
        cfg!(target_os = "linux") && std::env::var("VD_TEST_XCLIP").as_deref() == Ok("isolated");
    for theme in ["light", "dark"] {
        h.update(cx, |v, _, cx| {
            v.dark = Some(theme == "dark");
            v.ai_test = Some(Vec::new());
            for n in &mut v.scene_mut().nodes {
                n.selected = n.id == "plan";
            }
            cx.notify();
        })
        .unwrap();
        draw(h, cx);
        click_filter(h, cx, "map-ai");
        wait_for(h, cx, "copy on map", |v| {
            v.ai_test.as_ref().unwrap().len() == 1
        })
        .await;
        filter_snapshot(h, cx, &format!("ai-map-{theme}"));
        visit_undo_note(h, cx, "plan");
        cx.background_executor()
            .timer(Duration::from_millis(220))
            .await;
        click_filter(h, cx, "ed-ai");
        wait_for(h, cx, "copy in editor", |v| {
            v.ai_test.as_ref().unwrap().len() == 2
        })
        .await;
        h.read_with(cx, |v, app| {
            let copies = v.ai_test.as_ref().unwrap();
            assert!(copies[0].text == copies[1].text);
            assert!(copies[0].html == copies[1].html);
            assert_eq!(copies[0].redacted, 0);
            assert_eq!(copies[1].redacted, 0);
            assert!(copies[1].text.contains("**Два билета**"));
            assert!(copies[1].text.contains("=A2*B2"));
            assert!(copies[1].text.contains("1500"));
            assert!(!copies[1].text.contains("secret-"));
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            let rich = crate::native_clipboard::supported(app);
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            let rich = {
                let _ = app;
                cfg!(windows)
            };
            assert_eq!(copies[1].html.is_some(), rich);
            if rich {
                use base64::prelude::*;
                assert!(!copies[1].html.as_ref().unwrap().contains("secret-"));
                assert_eq!(copies[1].embedded, 1);
                let png = copies[1]
                    .html
                    .as_ref()
                    .unwrap()
                    .split_once("data:image/png;base64,")
                    .unwrap()
                    .1
                    .split('"')
                    .next()
                    .unwrap();
                let bytes = BASE64_STANDARD.decode(png).unwrap();
                let path = "output/ai-drawing.png";
                if theme == "light" {
                    std::fs::write(path, bytes).unwrap();
                } else {
                    assert!(std::fs::read(path).unwrap() == bytes);
                }
            }
        })
        .unwrap();
        filter_snapshot(h, cx, &format!("ai-{theme}"));
        #[cfg(target_os = "linux")]
        if isolated {
            ai_clipboard_x11(h, cx, true).await;
        }
        h.update(cx, |v, w, cx| {
            // Closing the tab in the very same event must invalidate an in-flight copy.
            v.copy_for_ai("plan", true, cx);
            assert!(v.ai_job.is_some());
            v.act(Action::Close, w, cx);
        })
        .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(350))
            .await;
        h.read_with(cx, |v, _| {
            assert!(v.ai_job.is_none());
            assert_eq!(v.ai_test.as_ref().unwrap().len(), 2);
        })
        .unwrap();
        #[cfg(target_os = "linux")]
        if isolated {
            h.update(cx, |v, _, cx| {
                assert!(v.preview_id().is_none());
                assert!(
                    v.io.store
                        .as_ref()
                        .unwrap()
                        .editor_note("legacy-plan")
                        .is_none()
                );
                for n in &mut v.scene_mut().nodes {
                    n.selected = n.id == "legacy-plan";
                }
                cx.notify();
            })
            .unwrap();
            draw(h, cx);
            click_filter(h, cx, "map-ai");
            wait_for(h, cx, "copy legacy note without credentials", |v| {
                v.ai_test.as_ref().unwrap().len() == 3
            })
            .await;
            h.read_with(cx, |v, _| {
                let legacy = &v.ai_test.as_ref().unwrap()[2];
                assert_eq!(legacy.redacted, 1);
                assert_eq!(legacy.embedded, 1);
                assert!(legacy.text.contains("**Два билета**"));
                assert!(legacy.text.contains("=A2*B2") && legacy.text.contains("1500"));
                assert!(legacy.text.contains("[Credentials omitted]"));
                assert!(!legacy.text.contains("secret-"));
                assert!(!legacy.html.as_ref().unwrap().contains("secret-"));
            })
            .unwrap();
            ai_clipboard_x11(h, cx, false).await;
        }
    }
    let before_confirm = 2 + usize::from(isolated);
    authenticate_undo_note(h, cx).await;
    click_filter(h, cx, "ed-ai");
    h.read_with(cx, |v, _| {
        assert_eq!(v.ai_test.as_ref().unwrap().len(), before_confirm);
        assert!(v.ai_job.is_some());
    })
    .unwrap();
    click_filter(h, cx, "ed-ai");
    wait_for(h, cx, "confirmed copy", |v| {
        v.ai_test.as_ref().unwrap().len() == before_confirm + 1
    })
    .await;
    h.update(cx, |v, _, cx| {
        if isolated {
            // Same body, different titles. The password-confirmed editor
            // projection must match the legacy map projection below the title.
            let copies = v.ai_test.as_ref().unwrap();
            let (legacy, private) = (&copies[2], &copies[3]);
            assert_eq!(private.redacted, 1);
            assert_eq!(private.embedded, 1);
            assert!(private.text.contains("[Credentials omitted]"));
            assert!(!private.text.contains("secret-"));
            assert!(!private.html.as_ref().unwrap().contains("secret-"));
            assert!(legacy.text.split_once('\n').unwrap().1 == private.text.split_once('\n').unwrap().1);
            assert!(
                legacy.html.as_ref().unwrap().split_once('\n').unwrap().1
                    == private.html.as_ref().unwrap().split_once('\n').unwrap().1
            );
        }
        v.lock_note(cx);
        v.copy_for_ai("log", true, cx);
        assert!(v.ai_job.is_none());
        assert_eq!(v.ai_test.as_ref().unwrap().len(), before_confirm + 1);
    })
    .unwrap();
}

// Run only on an isolated Xvfb display with synthetic public fixtures.
// Never send the protected note exercised later in this test to X11.
#[cfg(target_os = "linux")]
async fn ai_clipboard_x11(h: WindowRef, cx: &mut AsyncApp, editor: bool) {
    assert!(
        std::env::var("DISPLAY")
            .unwrap()
            .strip_prefix(':')
            .and_then(|d| d.split('.').next()?.parse::<u32>().ok())
            .is_some_and(|id| id >= 2)
    );
    let copies = h
        .update(cx, |v, _, app| {
            assert_eq!(app.compositor_name(), "X11");
            assert!(v.io.private.is_none());
            assert_eq!(v.preview_id(), editor.then_some("plan"));
            if !editor {
                let mut selected = v.scene_mut().nodes.iter().filter(|n| n.selected);
                assert_eq!(selected.next().unwrap().id, "legacy-plan");
                assert!(selected.next().is_none());
            }
            v.ai_test.take().unwrap()
        })
        .unwrap();
    click_filter(h, cx, if editor { "ed-ai" } else { "map-ai" });
    wait_for(h, cx, "publish safe copy to X11", |v| v.ai_job.is_none()).await;
    for target in ["text/html", "UTF8_STRING"] {
        let out = cx
            .background_executor()
            .spawn(async move {
                std::process::Command::new("timeout")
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
        let copied = copies.last().unwrap();
        let expected = if target == "text/html" {
            copied.html.as_ref().unwrap()
        } else {
            &copied.text
        };
        assert!(
            out.status.success() && out.stdout == expected.as_bytes(),
            "unexpected AI projection for {target}"
        );
    }
    h.update(cx, |v, _, _| v.ai_test = Some(copies)).unwrap();
}
