// Real GPUI controls and lifecycle with deterministic samples. Never opens a device.
async fn voice_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use videron_map::voice::{Failure, Language};
    let theme = stage.rsplit('-').next().unwrap();
    active(h, cx, "Личное").await;
    h.update(cx, |v, _, cx| {
        v.dark = Some(theme == "dark");
        v.library.reveal = None;
        cx.notify();
    })
    .unwrap();
    menu(h, cx);
    catalog(h, cx, Catalog::Security);
    click_filter(h, cx, "settings-voice");
    let started = |cx: &mut AsyncApp| {
        click_filter(h, cx, "voice-test");
        h.read_with(cx, |v, _| v.library.voice.as_ref().unwrap().check_meter())
            .unwrap()
    };
    if stage.starts_with("voice-reopen-") {
        h.read_with(cx, |v, _| {
            v.library
                .voice
                .as_ref()
                .unwrap()
                .check_inactive(Some("2"), Language::En, None)
        })
        .unwrap();
        let meter = started(cx);
        cx.update(|cx| session::lock_all(cx));
        wait_for(h, cx, "release input on lock", |v| {
            v.access.frozen.is_some() && v.library.voice.is_none()
        })
        .await;
        wait_meter(cx, &meter, 1).await;
        return;
    }
    h.read_with(cx, |v, _| {
        v.library
            .voice
            .as_ref()
            .unwrap()
            .check_inactive(None, Language::Ru, None)
    })
    .unwrap();
    h.update(cx, |v, _, cx| {
        v.library.voice.as_mut().unwrap().check_absent(cx)
    })
    .unwrap();
    click_filter(h, cx, "voice-test");
    h.read_with(cx, |v, _| {
        v.library
            .voice
            .as_ref()
            .unwrap()
            .check_inactive(None, Language::Ru, None)
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("voice-absent-{theme}"));
    click_filter(h, cx, "voice-scan");
    click_filter(h, cx, "voice-list");
    press(h, cx, "down");
    press(h, cx, "down");
    filter_snapshot(h, cx, &format!("voice-devices-{theme}"));
    press(h, cx, "enter");
    click_filter(h, cx, "voice-lang-2");
    h.read_with(cx, |v, _| {
        v.library
            .voice
            .as_ref()
            .unwrap()
            .check_inactive(Some("2"), Language::En, None)
    })
    .unwrap();
    let meter = started(cx);
    meter.push(std::iter::repeat_n(0.1, 960));
    for _ in 0..100 {
        if h.read_with(cx, |v, cx| {
            v.library.voice.as_ref().unwrap().check_level(cx) == Some(67)
        })
        .unwrap()
        {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    h.read_with(cx, |v, cx| {
        assert_eq!(v.library.voice.as_ref().unwrap().check_level(cx), Some(67))
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("voice-level-{theme}"));
    click_filter(h, cx, "voice-test");
    wait_meter(cx, &meter, 2).await;
    let meter = started(cx);
    h.update(cx, |v, _, cx| {
        v.library.voice.as_mut().unwrap().check_unplug(cx)
    })
    .unwrap();
    wait_meter(cx, &meter, 2).await;
    h.read_with(cx, |v, _| {
        v.library.voice.as_ref().unwrap().check_inactive(
            Some("2"),
            Language::En,
            Some(Failure::Disconnected),
        )
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("voice-unplug-{theme}"));
    click_filter(h, cx, "voice-scan");
    click_filter(h, cx, "voice-list");
    click_filter(h, cx, "input-device-3");
    click_filter(h, cx, "voice-test");
    h.read_with(cx, |v, _| {
        v.library.voice.as_ref().unwrap().check_inactive(
            Some("denied"),
            Language::En,
            Some(Failure::Denied),
        )
    })
    .unwrap();
    filter_snapshot(h, cx, &format!("voice-denied-{theme}"));
    click_filter(h, cx, "voice-list");
    click_filter(h, cx, "input-device-2");
    let meter = started(cx);
    press(h, cx, "escape");
    wait_meter(cx, &meter, 1).await;
    click_filter(h, cx, "sidebar-settings");
    click_filter(h, cx, "settings-voice");
    let meter = started(cx);
    h.update(cx, |v, _, cx| v.switch_inline("other".to_string(), cx))
        .unwrap();
    active(h, cx, "Работа").await;
    wait_meter(cx, &meter, 1).await;
    switch(h, cx, "Личное");
    active(h, cx, "Личное").await;
}
async fn wait_meter(
    cx: &mut AsyncApp,
    meter: &std::sync::Arc<videron_map::voice::Meter>,
    references: usize,
) {
    for _ in 0..100 {
        if std::sync::Arc::strong_count(meter) == references {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    assert_eq!(std::sync::Arc::strong_count(meter), references);
}
