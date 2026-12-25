#![cfg(feature = "desktop")]

use base64::prelude::*;
use image::{DynamicImage, ImageFormat};
use serde_json::{Value, json};
use std::io::Cursor;
use videron_map::{ai_copy::prepare, save_layout::Layout, storage::Store};

#[test]
fn raw_editor_data_never_reaches_either_format_or_the_preview() {
    fn sample(marker: &str) -> Value {
        json!({"title":"Sample <html>", "plain":marker,"body":[
            {"type":"paragraph","runs":[{"text":"Here\0now"},{"type":"credentials","text":marker}]},
            {"type":"credentials","entries":[{"resource":marker,"login":marker,"password":marker}]},
            {"type":"attachment","name":format!("C:\\{marker}\\archive.pdf"),"data":marker},
            {"type":"drawing","board":{"elements":[
                {"type":"text","text":marker,"body":[{"type":"credentials","entries":[{"password":marker}]}]},
                {"type":"table","name":"Rate","cells":{"A1":"7","B1":"=A1*2"}},
                {"type":"chart","tableId":"rate","range":"A1:B1"},
                {"type":"credentials","text":marker,"label":marker},
                {"type":"rect","folderPath":marker,"label":marker}
            ]}}
        ]})
    }
    let note = sample("first-secret");
    let plain = prepare(&note, false, &|| false).unwrap();
    let rich = prepare(&note, true, &|| false).unwrap();
    let updated = prepare(&sample("second-secret"), true, &|| false).unwrap();
    assert_eq!(rich.redacted, 4);
    assert_eq!(rich.embedded, 1);
    assert_eq!(rich.text, plain.text);
    assert!(plain.html.is_none());
    assert!(rich.text.contains("Here now") && rich.text.contains("Attachment: archive.pdf"));
    assert!(rich.text.contains("=A1*2") && rich.text.contains("14"));
    assert!(!rich.text.contains("first-secret") && !rich.text.contains("base64,"));
    assert!(rich.html.as_ref().unwrap().contains("&lt;html&gt;"));
    // Includes the actual rendered PNG bytes. A stale rasterized caption is
    // just as sensitive as a stray field in the JSON.
    assert!(rich.html == updated.html && rich.text == updated.text);
}

#[test]
fn inline_images_are_local_numbered_and_escape_html() {
    let mut buffer = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(3, 3)
        .write_to(&mut buffer, ImageFormat::Png)
        .unwrap();
    let src = format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(buffer.into_inner())
    );
    let note = json!({"body":[
        {"type":"image","alt":"\"/><tag>&","src":src},
        {"type":"image","alt":"remote","src":"https://example.org/secret"},
        {"type":"image","src":format!("{src}\" onerror=\"secret")},
        {"type":"image","src":"data:image/svg+xml;base64,c2VjcmV0"},
        {"type":"image","src":src.replace("png","jpeg")}
    ]});
    let rich = prepare(&note, true, &|| false).unwrap();
    let html = rich.html.unwrap();
    assert_eq!((rich.images, rich.embedded), (5, 1));
    assert!(html.contains(&src) && html.contains("&quot;/&gt;&lt;tag&gt;&amp;"));
    assert_eq!(html.matches("<img ").count(), 1);
    assert!(!html.contains("<tag>") && !html.contains("secret"));
    assert!(rich.text.contains("Image 5 (no description)") && !rich.text.contains("base64"));
}

#[test]
fn cancellation_and_envelopes_fail_closed() {
    assert!(prepare(&json!({"plain":"value"}), true, &|| true).is_err());
    for note in [
        json!({"sealed":"data"}),
        json!({"vault":{}}),
        json!({"locked":true}),
        json!({"type":"credentials"}),
    ] {
        assert!(prepare(&note, true, &|| false).is_err());
    }
}

#[test]
fn snapshots_follow_edits_and_expire_on_note_change_reopen_or_lock() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Videron.space");
    let body = json!([{"type":"paragraph","runs":[{"text":"current"}]}]);
    let raw = json!({"format":"videron.space","version":1,"space":{"name":"Workspace","areas":[],"notes":[
        {"id":"test","title":"Test","bodyVersion":1,"links":[],"tags":[],"plain":"current","body":body}
    ]}});
    std::fs::write(&path, raw.to_string()).unwrap();
    let mut file = Store::open(&path, None).unwrap();
    let first = file.store.copy_source("test", None).unwrap();
    assert!(first.current(&file.store, None));
    assert!(!first.current(&Store::open(&path, None).unwrap().store, None));
    file.store
        .edit_note("test", "Updated", body.as_array().unwrap())
        .unwrap();
    assert!(!first.current(&file.store, None));
    let latest = file.store.copy_source("test", None).unwrap();
    assert!(
        latest
            .prepare(false, &|| false)
            .unwrap()
            .text
            .starts_with("# Updated")
    );
    let mut protected = file
        .store
        .protect_note(
            "test",
            "example password",
            &Layout::capture(&file.file.maps),
        )
        .unwrap();
    assert!(protected.store.copy_source("test", None).is_err());
    let mut unlocked = protected.store.unlock("test", "example password").unwrap();
    let source = protected
        .store
        .copy_source("test", Some(&unlocked))
        .unwrap();
    assert!(source.current(&protected.store, Some(&unlocked)));
    assert!(
        source
            .prepare(false, &|| false)
            .unwrap()
            .text
            .starts_with("# Updated")
    );
    assert!(!source.current(&protected.store, None));
    protected
        .store
        .edit_private_note(&mut unlocked, "Again", body.as_array().unwrap())
        .unwrap();
    assert!(!source.current(&protected.store, Some(&unlocked)));
    let credentials = json!({"type":"credentials","entries":[{"id":"row","resource":"not-public-site","login":"not-public-login","password":"not-public-password"}]});
    protected
        .store
        .edit_private_note(&mut unlocked, "Again", &[body[0].clone(), credentials])
        .unwrap();
    let result = protected
        .store
        .copy_source("test", Some(&unlocked))
        .unwrap()
        .prepare(true, &|| false)
        .unwrap();
    assert_eq!(result.redacted, 1);
    assert!(result.text.contains("[Credentials omitted]") && !result.text.contains("not-public"));
    assert!(result.html.is_none());
}
