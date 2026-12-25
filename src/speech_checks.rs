// All stages use Session::simulate. They never touch the microphone or network.
async fn confirm_speech_source(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    click_filter(h, cx, "speech-confirm");
    wait_for(h, cx, "alternate consent", |v| v.quick.speech_stage() == "alternate").await;
    filter_snapshot(h, cx, &format!("speech-alternate-{theme}"));
    click_filter(h, cx, "speech-confirm");
}

async fn speech_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    let theme = stage.rsplit('-').next().unwrap();
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(theme == "dark");
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    draw(h, cx);
    quick_hover(h, cx, "q", false);
    click_filter(h, cx, "quick-talk");
    wait_for(h, cx, "download consent", |v| {
        v.quick.speech_stage() == "offer"
    })
    .await;
    filter_snapshot(h, cx, &format!("speech-download-{theme}"));
    confirm_speech_source(h, cx, theme).await;
    wait_for(h, cx, "interim text", |v| {
        v.quick.speech_stage() == "partial"
    })
    .await;
    quick_type(h, cx, "", "");
    click_filter(h, cx, "sidebar-storage");
    h.update(cx, |v,w,cx| {
        assert!(!v.access.menu);
        assert_eq!(v.quick.speech_stage(), "partial");
        assert!(!v.request_close(w,cx));
        v.act(Action::SessionMenu,w,cx);
        assert!(!v.access.menu);
        assert_eq!(v.quick.speech_stage(), "partial");
    }).unwrap();
    quick_type(h,cx,"","");
    filter_snapshot(h, cx, &format!("speech-live-{theme}"));
    press(h, cx, "ctrl-enter");
    press(h, cx, "ctrl-enter");
    wait_for(h, cx, "save exactly once after final", |v| {
        !v.quick.open() && !v.io.auto.dirty()
    })
    .await;

    quick_hover(h, cx, "q", false);
    click_filter(h, cx, "quick-add");
    quick_type(h, cx, "", "План.");
    click_filter(h, cx, "speech-start");
    wait_for(h, cx, "cancel setup", |v| v.quick.speech_stage() == "offer").await;
    press(h, cx, "escape");
    quick_type(h, cx, "План.", "");
    click_filter(h, cx, "speech-start");
    wait_for(h, cx, "setup again", |v| v.quick.speech_stage() == "offer").await;
    confirm_speech_source(h, cx, theme).await;
    wait_for(h, cx, "live draft", |v| v.quick.speech_stage() == "partial").await;
    click_filter(h, cx, "speech-stop");
    h.update(cx, |v,w,cx| {
        assert_eq!(v.quick.speech_stage(), "busy");
        v.switch_inline("other".to_string(),cx);
        assert!(v.io.store.is_some() && !v.io.blocked());
        v.act(Action::SessionMenu,w,cx);
        assert!(!v.access.menu);
        assert_eq!(v.quick.speech_stage(), "busy");
    }).unwrap();
    wait_for(h, cx, "finish dictation", |v| {
        v.quick.speech_stage() == "idle"
    })
    .await;
    quick_type(h, cx, "План. Утром встретиться у маяка", "");
    press(h, cx, "ctrl-z");
    quick_type(h, cx, "План.", "");
    press(h, cx, "ctrl-y");
    quick_type(h, cx, "План. Утром встретиться у маяка", "");
    press(h, cx, "escape");
    quick_closed(h, cx, 1);
    switch(h, cx, "Работа");
    active(h, cx, "Работа").await;
    quick_closed(h, cx, 0);
    switch(h, cx, "Личное");
    active(h, cx, "Личное").await;
    quick_closed(h, cx, 1);
    click_filter(h, cx, "quick-drafts");
    click_filter(h, cx, "quick-resume");
    quick_type(h, cx, "План. Утром встретиться у маяка", "");
    click_filter(h, cx, "quick-save");
    wait_for(h, cx, "save via button", |v| {
        !v.quick.open() && !v.io.auto.dirty()
    })
    .await;
    menu(h, cx);
    catalog(h, cx, Catalog::Security);
    click_filter(h, cx, "settings-voice");
    click_filter(h, cx, "voice-mode-1");
    click_filter(h, cx, "voice-preview");
    click_filter(h, cx, "models-prepare");
    wait_for(h, cx, "models consent", |v| {
        v.library
            .voice
            .as_ref()
            .is_some_and(|p| p.model_stage() == "offer")
    })
    .await;
    click_filter(h, cx, "models-get");
    wait_for(h, cx, "alternate preparation consent", |v| {
        v.library.voice.as_ref().is_some_and(|p| p.model_stage() == "alternate")
    }).await;
    filter_snapshot(h, cx, &format!("speech-models-alternate-{theme}"));
    click_filter(h, cx, "models-get");
    wait_for(h, cx, "cached installation", |v| {
        v.library
            .voice
            .as_ref()
            .is_some_and(|p| p.model_stage() == "ready")
    })
    .await;
    filter_snapshot(h, cx, &format!("speech-settings-{theme}"));
    for _ in 0..3 {
        if h.read_with(cx, |v, _| !v.access.menu).unwrap() {
            break;
        }
        press(h, cx, "escape");
    }
    quick_hover(h, cx, "q", false);
    click_filter(h, cx, "quick-talk");
    wait_for(h, cx, "before lock", |v| v.quick.speech_stage() == "offer").await;
    confirm_speech_source(h, cx, theme).await;
    wait_for(h, cx, "recording at lock", |v| {
        v.quick.speech_stage() == "partial"
    })
    .await;
    press(h, cx, "ctrl-enter");
    cx.update(|cx| session::lock_all(cx));
    wait_for(h, cx, "cancel on lock", |v| {
        v.access.frozen.is_some() && !v.quick.open()
    })
    .await;
}
