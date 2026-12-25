use serde_json::json;
use videron_map::{
    ink::{InkColor, InkShape, InkStyle},
    legacy_art::parse,
    p,
};

#[test]
fn frames_keep_layer_order_membership_and_theme_behavior() {
    let items = [
        json!({"id":"z","type":"rect","x":-255,"y":-108,"w":160,"h":98,"lineWidth":3,
            "rounded":true,"roughness":1,"strokeStyle":"solid","fill":"none","glow":true,
            "stroke":"#d4d4d4","areaId":"desk","mapGroupId":"team"}),
        json!({"id":"a","type":"ellipse","x":10,"y":15,"w":55.5,"h":30,
            "stroke":"#d4d4d4","fixedStroke":true,"areaId":null}),
    ];
    let art = parse(&items).unwrap();
    assert_eq!(art.len(), 2);
    let frame = &art[0];
    assert_eq!(frame.ink.id, 1 << 62);
    assert_eq!(frame.area.as_deref(), Some("desk"));
    assert_eq!(frame.group.as_deref(), Some("team"));
    assert_eq!(frame.ink.shape, InkShape::Rect(p(160., 98.)));
    assert_eq!(frame.ink.bounds(), (p(-255., -108.), p(-95., -10.)));
    assert_eq!(
        frame.ink.style,
        InkStyle {
            color: InkColor::Theme(0),
            width: 3.,
            glow: true
        }
    );
    assert_eq!(art[1].ink.id, (1 << 62) + 1);
    assert_eq!(art[1].ink.shape, InkShape::Ellipse(p(55.5, 30.)));
    assert_eq!(art[1].ink.style.color, InkColor::Rgb(0xd4d4d4));
    assert!(art[1].area.is_none() && art[1].group.is_none());
}

#[test]
fn freehand_samples_use_the_resized_box_and_dots_survive() {
    let art = parse(&[
        json!({"id":"one","type":"pen","x":-85,"y":-20,"w":40,"h":25,
            "stroke":"#aBc123","lineWidth":2.5,"strokeProfile":"freehand",
            "points":[[1,0],[0.4,0.8],[0,1]],"pressures":[0.2,0.8,0.7]}),
        json!({"id":"dot","type":"pen","x":9,"y":-2,"w":1,"h":1,"points":[[0,0]]}),
    ])
    .unwrap();
    let pen = &art[0].ink;
    assert_eq!(pen.style.color, InkColor::Rgb(0xabc123));
    assert_eq!(pen.style.width, 2.5);
    assert_eq!(
        pen.shape,
        InkShape::Pen(
            videron_map::ink::PenStroke::from([p(40., 0.), p(16., 20.), p(0., 25.)]).with_profile(
                videron_map::stroke::Profile::Recorded([0.2, 0.8, 0.7].into())
            )
        )
    );
    assert_eq!(pen.bounds(), (p(-85., -20.), p(-45., 5.)));
    assert_eq!(art[1].ink.style, InkStyle::default());
    assert!(art[1].ink.hit(p(9., -2.), 1.));
}

#[test]
fn captions_keep_unicode_and_follow_legacy_font_limits() {
    let mut caption = json!({"id":"caption","type":"text","x":5,"y":8,"w":60,"h":55,
        "text":"План\r\n📌\u{2028}  第三行"});
    for (font, size) in [(None, 22.), (Some(2), 8.), (Some(250), 180.)] {
        if let Some(font) = font {
            caption["fontSize"] = json!(font);
        }
        let art = parse(std::slice::from_ref(&caption)).unwrap();
        assert_eq!(art[0].ink.origin, p(5., 8.));
        assert_eq!(
            art[0].ink.shape,
            InkShape::Text {
                text: "План\n📌\n  第三行".into(),
                size
            }
        );
    }
}

#[test]
fn incompatible_or_broken_layers_fail_the_entire_batch() {
    assert!(parse(&[]).unwrap().is_empty());
    let good = json!({"id":"frame","type":"rect","x":0,"y":0,"w":7,"h":8});
    assert!(parse(&[good.clone(), good.clone()]).is_err());
    for patch in [
        json!({"type":"image","path":"must-not-open.png"}),
        json!({"type":"text","text":false}),
        json!({"type":"text","text":"private","sealed":null}),
        json!({"type":"text","text":"x".repeat(65537)}),
        json!({"type":"pen","points":[]}),
        json!({"type":"pen","points":[[0,0],[1]]}),
        json!({"type":"pen","points":[[0,-1]]}),
        json!({"w":0}),
        json!({"x":1e39}),
        json!({"areaId":false}),
        json!({"stroke":"url(file:///ignore)"}),
        json!({"fill":"#ffeecc"}),
        json!({"strokeStyle":"dashed"}),
        json!({"strokeProfile":"unknown"}),
    ] {
        let mut bad = good.clone();
        bad["id"] = json!("bad");
        bad.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(parse(&[good.clone(), bad]).is_err(), "{patch}");
    }
}
