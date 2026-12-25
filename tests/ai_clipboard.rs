//! Interactive smoke test. Never touches the clipboard in a normal test run.
#![cfg(all(windows, feature = "desktop"))]
use base64::prelude::*;
use clipboard_win::{Clipboard, Getter, Unicode, formats::Html, is_format_avail};
use serde_json::{Value, json};
use videron_map::ai_copy::{
    prepare,
    windows::{encode, generation, publish},
};

fn read() -> (String, Option<String>) {
    let _clipboard = Clipboard::new().unwrap();
    let mut text = String::new();
    Unicode.read_clipboard(&mut text).unwrap();
    let format = Html::new().unwrap();
    let html = is_format_avail(format.code()).then(|| {
        let mut fragment = String::new();
        format.read_clipboard(&mut fragment).unwrap();
        fragment
    });
    (text, html)
}

#[test]
#[ignore = "explicitly replaces the Windows clipboard with a synthetic note"]
fn ai_clipboard_roundtrip() {
    let note = json!({"title":"Маршрут <A&B>","plain":"secret-cache","body":[
        {"type":"paragraph","runs":[{"text":"День 1\r\nДень 2\n🏕"}]},
        {"type":"credentials","entries":[{"login":"secret-login","password":"secret-password"}]},
        {"type":"drawing","board":{"version":2,"elements":[
            {"id":"sum","type":"table","name":"Totals","rows":2,"cols":1,
                "cells":{"A1":"Total","A2":"=Prices!A2*2"}},
            {"id":"start","type":"rect","x":160,"w":120,"h":60,"label":"Start"},
            {"id":"frame","type":"text","y":140,"w":320,"text":"secret-stale","body":[
                {"type":"credentials","entries":[{"resource":"secret-site","password":"secret-nested"}]}
            ]}
        ]}},
        {"type":"drawing","board":{"version":2,"elements":[
            {"id":"price","type":"table","name":"Prices","rows":2,"cols":1,
                "cells":{"A1":"Unit price","A2":"09"}}
        ]}}
    ]});
    let original = generation();
    let rich = prepare(&note, true, &|| false).unwrap();
    assert_eq!((rich.redacted, rich.drawings, rich.embedded), (2, 1, 1));
    assert!(publish(&encode(&rich.text), rich.html.as_deref(), original).unwrap());
    let (text, html) = read();
    let html = html.expect("missing CF_HTML");
    assert_eq!(text, rich.text.replace("\r\n", "\n").replace('\n', "\r\n"));
    assert!(rich.html.as_deref() == Some(html.as_str()));
    assert!(text.contains("День 1\r\nДень 2\r\n🏕"));
    assert!(html.contains("Маршрут &lt;A&amp;B&gt;"));
    for data in [&text, &html] {
        assert_eq!(data.matches("[Credentials omitted]").count(), 2);
        assert!(!data.contains("secret-"));
    }
    let drawing = text
        .split_once("```json\r\n")
        .unwrap()
        .1
        .split_once("\r\n```")
        .unwrap()
        .0;
    let scene: Value = serde_json::from_str(drawing).unwrap();
    assert_eq!(
        scene["objects"][0]["cells"]["A2"],
        json!({"formula":"=Prices!A2*2","value":18})
    );
    assert_eq!(scene["objects"][1]["label"], "Start");
    assert!(!text.contains("base64,"));
    let encoded = html
        .split_once("<img alt=\"Drawing 1\" src=\"data:image/png;base64,")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    let png = BASE64_STANDARD.decode(encoded).unwrap();
    let preview = image::load_from_memory_with_format(&png, image::ImageFormat::Png).unwrap();
    assert_eq!((preview.width(), preview.height()), (960, 640));

    // In-flight work with the previous generation cannot replace the copy.
    let current = generation();
    assert!(current.is_some() && current != original);
    let stale = prepare(&json!({"title":"Stale"}), false, &|| false).unwrap();
    assert!(publish(&encode(&stale.text), None, original).is_err());
    assert_eq!(generation(), current);
    assert!(read() == (text, Some(html)));
}
