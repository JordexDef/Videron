//! Public note wrappers follow frontend/note-vault.js and internal/vault/note.go.
//! A new editor field stays private unless it is explicitly added below.
use crate::vault::{Envelope, Key, NOTE};
use serde_json::{Value, json};
use zeroize::Zeroizing;

const BAD: &str = "Некорректная запись защищённой заметки";
const CREDENTIALS: &str = "Для блока учётных данных нужен отдельный пароль заметки";

fn group_id(value: &Value) -> bool {
    let Some(s) = value.as_str() else {
        return false;
    };
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            14 => b == b'4',
            19 => matches!(b, b'8' | b'9' | b'a' | b'b'),
            _ => b.is_ascii_hexdigit() && !b.is_ascii_uppercase(),
        })
}

fn map_label(value: &Value) -> bool {
    let Some(s) = value.as_str() else {
        return false;
    };
    !s.is_empty()
        && s.chars().take(121).count() <= 120
        && s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}') == s
        && !s.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}

fn style_field(field: &str, value: &Value) -> bool {
    match field {
        "icon" if value.is_null() => true,
        "icon" | "leftIcon" | "rightIcon" => crate::appearance::icon(value).is_some(),
        "color" => value.is_null() || crate::appearance::color(value).is_some(),
        "shape" => matches!(
            value.as_str(),
            Some("circle" | "square" | "diamond" | "triangle" | "pentagon" | "hexagon")
        ),
        "radius" => matches!(value.as_u64(), Some(16..=78)),
        "badgeSize" => matches!(value.as_str(), Some("small" | "large" | "hidden")),
        _ => false,
    }
}

fn appearance(source: &Value) -> Value {
    let mut style = json!({"shape":"circle","icon":null,"color":null});
    if let Some(fields) = source.as_object() {
        for (field, value) in fields {
            if style_field(field, value) {
                style[field] = value.clone();
            }
        }
    }
    style
}

pub(crate) fn validate_public_body(body: &[Value]) -> Result<(), &'static str> {
    // Follow editor containers only. An extension payload or a code sample
    // containing the word "credentials" is not a credentials block.
    for block in body {
        let nested = match block["type"].as_str() {
            Some("credentials") => return Err(CREDENTIALS),
            Some("drawing") => &block["board"]["elements"],
            Some("text") => &block["body"],
            _ => continue,
        };
        if let Some(items) = nested.as_array() {
            validate_public_body(items)?;
        }
    }
    Ok(())
}

pub(crate) fn validate(record: &Value) -> Result<(), &'static str> {
    let fields = record.as_object().ok_or(BAD)?;
    let Some(sealed) = fields.get("sealed") else {
        if record["type"] == "canvas"
            && let Some(elements) = record["board"]["elements"].as_array()
        {
            validate_public_body(elements)?;
        }
        return record["body"]
            .as_array()
            .map_or(Ok(()), |b| validate_public_body(b));
    };
    if record["id"].as_str().is_none_or(str::is_empty) {
        return Err(BAD);
    }
    for (name, value) in fields {
        let valid = match name.as_str() {
            "id" | "sealed" => value.is_string(),
            "areaId" => value.is_null() || value.is_string(),
            "mapGroupId" => group_id(value),
            // Read old public aliases, but never copy one into a new wrapper.
            "mapLabel" => map_label(value),
            "appearance" => value
                .as_object()
                .is_some_and(|obj| obj.iter().all(|(k, v)| style_field(k, v))),
            "links" => {
                value.is_null()
                    || value
                        .as_array()
                        .is_some_and(|a| a.iter().all(Value::is_string))
            }
            "x" | "y" | "slot" | "opens" | "created" | "modified" => {
                value.is_null() || value.is_number()
            }
            "pinned" => value.is_null() || value.is_boolean(),
            "title" | "plain" => value.is_null() || value == "",
            "body" | "tags" => value.is_null() || value.as_array().is_some_and(Vec::is_empty),
            "weight" => value.is_null() || value.as_f64() == Some(0.),
            _ => false,
        };
        if !valid {
            return Err(BAD);
        }
    }
    Envelope::parse(sealed.as_str().ok_or(BAD)?.as_bytes(), NOTE).map_err(|_| BAD)?;
    Ok(())
}

pub(crate) fn protect(record: &Value, password: &str) -> Result<Value, &'static str> {
    let id = record["id"].as_str().filter(|s| !s.is_empty()).ok_or(BAD)?;
    // The Go editor's checkNote requires these fields inside the envelope.
    if crate::legacy_note::private(record)
        || !record["title"].is_string()
        || !["body", "links", "tags"]
            .iter()
            .all(|&field| record[field].is_array())
    {
        return Err(BAD);
    }
    let key = Key::new(password)?;
    let plain = Zeroizing::new(serde_json::to_vec(record).map_err(|_| BAD)?);
    let sealed = key.seal(NOTE, id, &plain)?;
    let mut public = json!({"id":id,"title":"","plain":"","body":[],"tags":[],"weight":0});
    for field in [
        "x", "y", "pinned", "areaId", "slot", "links", "opens", "created", "modified",
    ] {
        if let Some(value) = record.get(field) {
            public[field] = value.clone();
        }
    }
    if group_id(&record["mapGroupId"]) {
        public["mapGroupId"] = record["mapGroupId"].clone();
    }
    if let Some(value) = record.get("appearance") {
        public["appearance"] = appearance(value);
    }
    public["sealed"] = Value::String(sealed);
    validate(&public)?;
    Ok(public)
}

// Sorted ID allowlist from the Go client's publicMapIcons matcher over
// frontend/icons/{vectors,lucide-extra,phosphor-extra}.js. No image data.
#[rustfmt::skip]
pub(crate) const ICONS: &[&str] = &[
    "lucide/anchor", "lucide/apple", "lucide/atom", "lucide/baby", "lucide/banknote",
    "lucide/bed-double", "lucide/bike", "lucide/binary", "lucide/binoculars", "lucide/bird",
    "lucide/book-open", "lucide/bookmark", "lucide/bot", "lucide/brain",
    "lucide/briefcase-business", "lucide/bug", "lucide/bus-front", "lucide/cake-slice",
    "lucide/calculator", "lucide/calendar-days", "lucide/camera", "lucide/car-front",
    "lucide/carrot", "lucide/cat", "lucide/chart-no-axes-combined", "lucide/cherry",
    "lucide/circuit-board", "lucide/clapperboard", "lucide/clock-3", "lucide/cloud-rain",
    "lucide/cloud-snow", "lucide/code-xml", "lucide/coffee", "lucide/coins", "lucide/compass",
    "lucide/cooking-pot", "lucide/cpu", "lucide/croissant", "lucide/database", "lucide/dice-5",
    "lucide/dna", "lucide/drama", "lucide/dumbbell", "lucide/egg-fried", "lucide/eighth-notes",
    "lucide/fish", "lucide/flag", "lucide/flame", "lucide/flask-conical", "lucide/flower-2",
    "lucide/folder-open", "lucide/footprints", "lucide/gamepad-2", "lucide/gem", "lucide/gift",
    "lucide/git-branch", "lucide/graduation-cap", "lucide/guitar", "lucide/hammer",
    "lucide/handshake", "lucide/headphones", "lucide/heart", "lucide/heart-pulse",
    "lucide/hospital", "lucide/hourglass", "lucide/house", "lucide/image", "lucide/key-round",
    "lucide/keyboard", "lucide/lamp-desk", "lucide/landmark", "lucide/languages",
    "lucide/laptop", "lucide/leaf", "lucide/library-big", "lucide/lightbulb",
    "lucide/list-checks", "lucide/luggage", "lucide/magnet", "lucide/mail", "lucide/map-pinned",
    "lucide/mic", "lucide/microscope", "lucide/milestone", "lucide/moon-star", "lucide/mountain",
    "lucide/network", "lucide/notebook-pen", "lucide/orbit", "lucide/origami",
    "lucide/paintbrush", "lucide/palette", "lucide/paperclip", "lucide/paw-print",
    "lucide/pen-tool", "lucide/pencil-ruler", "lucide/piano", "lucide/piggy-bank", "lucide/pill",
    "lucide/pizza", "lucide/plane", "lucide/puzzle", "lucide/rabbit", "lucide/rainbow",
    "lucide/receipt-text", "lucide/rocket", "lucide/ruler", "lucide/sailboat", "lucide/sandwich",
    "lucide/school", "lucide/scissors", "lucide/server", "lucide/shield-check", "lucide/shirt",
    "lucide/shopping-cart", "lucide/signpost", "lucide/smartphone", "lucide/snail",
    "lucide/snowflake", "lucide/sofa", "lucide/sparkles", "lucide/sprout", "lucide/stethoscope",
    "lucide/sun", "lucide/target", "lucide/telescope", "lucide/tent-tree", "lucide/terminal",
    "lucide/test-tubes", "lucide/timer", "lucide/train-front", "lucide/tree-pine",
    "lucide/trophy", "lucide/turtle", "lucide/umbrella", "lucide/users-round", "lucide/utensils",
    "lucide/volleyball", "lucide/wallet", "lucide/washing-machine", "lucide/watch",
    "lucide/waves-horizontal", "lucide/wind", "lucide/wrench", "phosphor/airplane-tilt",
    "phosphor/armchair", "phosphor/atom", "phosphor/backpack", "phosphor/bank",
    "phosphor/barbell", "phosphor/baseball", "phosphor/basketball", "phosphor/bell",
    "phosphor/bicycle", "phosphor/binoculars", "phosphor/bird", "phosphor/book-open-text",
    "phosphor/bread", "phosphor/briefcase", "phosphor/bug-beetle", "phosphor/bus",
    "phosphor/butterfly", "phosphor/cactus", "phosphor/cake", "phosphor/calculator",
    "phosphor/calendar-dots", "phosphor/camera", "phosphor/campfire", "phosphor/car",
    "phosphor/carrot", "phosphor/cat", "phosphor/chalkboard-teacher", "phosphor/chart-line-up",
    "phosphor/chats-circle", "phosphor/cherries", "phosphor/circuitry", "phosphor/cloud-sun",
    "phosphor/code", "phosphor/coffee", "phosphor/coins", "phosphor/compass",
    "phosphor/cooking-pot", "phosphor/cow", "phosphor/cpu", "phosphor/credit-card",
    "phosphor/crown", "phosphor/database", "phosphor/desktop", "phosphor/diamond",
    "phosphor/dna", "phosphor/dog", "phosphor/drop", "phosphor/envelope-simple",
    "phosphor/eyeglasses", "phosphor/factory", "phosphor/film-slate", "phosphor/film-strip",
    "phosphor/fire", "phosphor/first-aid-kit", "phosphor/fish", "phosphor/flag-pennant",
    "phosphor/floppy-disk", "phosphor/flower-lotus", "phosphor/flower-tulip",
    "phosphor/fork-knife", "phosphor/game-controller", "phosphor/gift",
    "phosphor/globe-hemisphere-west", "phosphor/graduation-cap", "phosphor/guitar",
    "phosphor/hammer", "phosphor/handshake", "phosphor/hard-hat", "phosphor/heart",
    "phosphor/horse", "phosphor/hourglass", "phosphor/house", "phosphor/key",
    "phosphor/keyboard", "phosphor/lamp", "phosphor/leaf", "phosphor/lighthouse",
    "phosphor/lightning", "phosphor/lock-key", "phosphor/magnet", "phosphor/map-trifold",
    "phosphor/mask-happy", "phosphor/medal", "phosphor/microphone-stage", "phosphor/microscope",
    "phosphor/moon-stars", "phosphor/mountains", "phosphor/music-notes", "phosphor/orange-slice",
    "phosphor/paint-brush", "phosphor/palette", "phosphor/paw-print", "phosphor/pencil-ruler",
    "phosphor/person-simple-hike", "phosphor/piano-keys", "phosphor/piggy-bank", "phosphor/pill",
    "phosphor/pizza", "phosphor/planet", "phosphor/plant", "phosphor/plugs-connected",
    "phosphor/push-pin", "phosphor/puzzle-piece", "phosphor/rabbit", "phosphor/rainbow",
    "phosphor/receipt", "phosphor/robot", "phosphor/sailboat", "phosphor/scales",
    "phosphor/scissors", "phosphor/shield-check", "phosphor/shooting-star",
    "phosphor/shopping-cart", "phosphor/shrimp", "phosphor/sneaker-move", "phosphor/snowflake",
    "phosphor/soccer-ball", "phosphor/stethoscope", "phosphor/storefront", "phosphor/student",
    "phosphor/suitcase-rolling", "phosphor/sun-horizon", "phosphor/swimming-pool",
    "phosphor/t-shirt", "phosphor/tea-bag", "phosphor/tennis-ball", "phosphor/tent",
    "phosphor/terminal-window", "phosphor/test-tube", "phosphor/thermometer", "phosphor/tooth",
    "phosphor/train", "phosphor/tree-evergreen", "phosphor/tree-palm", "phosphor/trophy",
    "phosphor/umbrella", "phosphor/users-three", "phosphor/vinyl-record", "phosphor/wallet",
    "phosphor/watch", "phosphor/wifi-high", "phosphor/wrench", "phosphor/yarn",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protecting_the_go_journal_log_keeps_attachments_private_and_the_map_public() {
        let mut file: Value =
            serde_json::from_str(include_str!("../fixtures/journal/Videron.space")).unwrap();
        let log = file["space"]["notes"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|n| n["id"] == "log")
            .unwrap();
        log["mapGroupId"] = json!("c252568f-0fd6-4951-a329-d63670eeeab5");
        log["appearance"] = json!({
            "shape":"hexagon","radius":78,"badgeSize":"small","color":"#11AA33",
            "icon":"lucide/bookmark","leftIcon":"phosphor/house","rightIcon":"phosphor/lock-key",
            "extension":"not public"
        });
        log["mapLabel"] = json!("not public");
        log["custom"] = json!({"memo":"not public"});
        log["body"].as_array_mut().unwrap().push(json!({
            "type":"credentials","entries":[{"resource":"Example","login":"demo","password":"not public"}]
        }));
        assert_eq!(validate(log), Err(CREDENTIALS));
        assert_eq!(protect(log, "1234").unwrap_err(), crate::vault::WEAK);
        let password = "journal-test-only";
        let public = protect(log, password).unwrap();
        assert!(validate(&public).is_ok());
        assert!(protect(&public, password).is_err());
        assert!(!public.to_string().contains("not public"));
        for field in [
            "id",
            "links",
            "mapGroupId",
            "x",
            "y",
            "areaId",
            "pinned",
            "created",
            "modified",
        ] {
            assert_eq!(public[field], log[field]);
        }
        let mut expected = log["appearance"].clone();
        expected.as_object_mut().unwrap().shift_remove("extension");
        assert_eq!(public["appearance"], expected);
        assert_eq!(public["body"], json!([]));
        assert_eq!(public["tags"], json!([]));
        assert_eq!(public["title"], "");
        assert_eq!(public["plain"], "");
        assert_eq!(public["weight"], 0);
        let envelope =
            Envelope::parse(public["sealed"].as_str().unwrap().as_bytes(), NOTE).unwrap();
        let (_, private) = envelope.unlock(password, "log").unwrap();
        assert_eq!(&serde_json::from_slice::<Value>(&private).unwrap(), log);
    }

    #[test]
    fn archived_sparse_wrappers_and_legacy_aliases_still_work_but_extra_fields_fail_closed() {
        let envelope = Envelope::parse(
            include_bytes!("../fixtures/protected/v047/Videron.space"),
            crate::vault::SPACE,
        )
        .unwrap();
        let (_, bytes) = envelope.unlock("workspace-fixture-only", "").unwrap();
        let mut old = serde_json::from_slice::<Value>(&bytes).unwrap()["notes"][0].take();
        validate(&old).unwrap();
        old["mapLabel"] = json!("Legacy label");
        old["appearance"] = json!({"icon":null,"shape":"circle","color":null});
        validate(&old).unwrap();
        for (field, bad) in [
            ("title", json!("private")),
            ("plain", json!("private")),
            ("weight", json!(3)),
            ("tags", json!(["abc"])),
            ("body", json!([{}])),
            ("dataText", json!("private")),
            ("board", json!({})),
            ("links", json!([{"id":"private"}])),
            ("sealed", json!("{}")),
            ("mapGroupId", json!("not a group")),
            ("mapLabel", json!(" private")),
            ("mapLabel", json!("bad\nline")),
            ("mapLabel", json!("a".repeat(121))),
            ("appearance", json!({"radius":78.5})),
            ("appearance", json!({"leftIcon":null})),
            ("appearance", json!({"rightIcon":"phosphor/not-shipped"})),
            ("appearance", json!({"color":"#123"})),
            ("appearance", json!({"icon":{"svg":"private"}})),
            ("appearance", json!({"Color":"private"})),
        ] {
            let mut altered = old.clone();
            altered[field] = bad;
            assert_eq!(validate(&altered), Err(BAD), "{field}");
        }
    }

    #[test]
    fn credential_discriminator_is_limited_to_direct_editor_blocks() {
        let public = json!({"body":[null,{"type":"paragraph","custom":{"type":"credentials"}}],
            "type":"data","dataText":"credentials","future":[{"type":"credentials"}]});
        validate(&public).unwrap();
        let escaped: Value =
            serde_json::from_str(r#"{"bo\u0064y":[{"t\u0079pe":"\u0063redentials"}]}"#).unwrap();
        assert_eq!(validate(&escaped), Err(CREDENTIALS));
    }

    #[test]
    fn catalog_is_unique_sorted_and_does_not_expose_private_extension_values() {
        assert_eq!(ICONS.len(), 288);
        assert!(ICONS.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(
            appearance(&json!({
                "shape":"unknown","icon":"lucide/not-shipped","color":"#123","radius":79,
                "badgeSize":"private","leftIcon":"phosphor/not-shipped","rightIcon":"lucide/atom"
            })),
            json!({"shape":"circle","icon":null,"color":null,"rightIcon":"lucide/atom"})
        );
    }
}
