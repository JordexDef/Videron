//! Extract exactly the Drawing section of an Obsidian Excalidraw file.
//! Attachment paths, front matter and unrelated code blocks are never executed
//! or resolved. JSON scenes and Markdown use the same v2 validation.
use super::{INVALID, LARGE, Result, lz_string};
use std::borrow::Cow;

const MAX_SCENE: usize = 16 * 1024 * 1024;
const BOM: &[u8] = &[0xef, 0xbb, 0xbf];

pub(super) fn payload(raw: &[u8]) -> Result<Cow<'_, [u8]>> {
    let raw = raw.strip_prefix(BOM).unwrap_or(raw);
    if raw.trim_ascii_start().starts_with(b"{") {
        return Ok(Cow::Borrowed(raw));
    }
    let text = std::str::from_utf8(raw).map_err(|_| INVALID)?;
    let mut drawing = false;
    let mut inside: Option<(u8, usize, usize, Option<bool>)> = None;
    let mut start = 0;
    for line in text.split_inclusive(['\n', '\r']) {
        let end = start + line.len();
        let s = line.trim_ascii_end();
        if let Some((marker, count, from, lang)) = inside {
            if s.as_bytes().first() == Some(&marker)
                && s.len() >= count
                && s.bytes().all(|c| c == marker)
            {
                if let Some(compressed) = lang {
                    let scene = text[from..start].trim();
                    if scene.len() > MAX_SCENE {
                        return Err(LARGE);
                    }
                    if compressed {
                        return Ok(Cow::Owned(
                            lz_string::decode(scene, MAX_SCENE)?.into_bytes(),
                        ));
                    }
                    return Ok(Cow::Borrowed(
                        scene.trim_start_matches('\u{feff}').as_bytes(),
                    ));
                }
                inside = None;
            }
        } else if let Some(marker @ (b'`' | b'~')) = s.as_bytes().first().copied() {
            let count = s.bytes().take_while(|&b| b == marker).count();
            if count >= 3 {
                let info = s[count..].trim_ascii_start();
                let format = if drawing && info.eq_ignore_ascii_case("compressed-json") {
                    Some(true)
                } else if drawing && info.eq_ignore_ascii_case("json") {
                    Some(false)
                } else {
                    None
                };
                inside = Some((marker, count, end, format));
                drawing = false;
            }
        } else if !s.is_empty() {
            drawing = s
                .strip_prefix("## ")
                .or_else(|| s.strip_prefix("# "))
                .is_some_and(|heading| heading.trim_ascii_start().eq_ignore_ascii_case("Drawing"));
        }
        start = end;
    }
    Err(INVALID)
}

#[cfg(test)]
mod tests {
    use crate::canvas_exchange::{export, import};

    #[test]
    fn only_drawing_blocks_are_read() {
        let json = r#"{"type":"excalidraw","version":2,"elements":[]}"#;
        for newline in ["\r\n", "\r", "\n"] {
            let wrapper = [
                "\u{feff}---",
                "excalidraw-plugin: parsed",
                "---",
                "````md",
                "## Drawing",
                "```json",
                "{}",
                "```",
                "````",
                "%%",
                "# Drawing ",
                "",
                "```JSON",
                json,
                "```",
                "%%",
            ]
            .join(newline);
            assert_eq!(import(wrapper.as_bytes()), import(json.as_bytes()));
        }
        assert!(import(format!("## Notes\n```json\n{json}\n```").as_bytes()).is_err());
        assert!(import(format!("## Drawing\n````json\n{json}\n```").as_bytes()).is_err());
        assert!(import(b"# Drawing\n```compressed-json\n!invalid\n```").is_err());
    }

    #[test]
    fn compressed_and_raw_scenes_match_and_survive_export() {
        let md = include_bytes!("../../fixtures/obsidian/Flow.excalidraw.md");
        let raw = include_bytes!("../../fixtures/obsidian/Flow.excalidraw");
        let scene = import(md).unwrap();
        assert_eq!(scene, import(raw).unwrap());
        let again = import(&export(&scene).unwrap()).unwrap();
        for kind in ["arrow", "image", "rect"] {
            let first = |board: &serde_json::Value| {
                board["elements"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|obj| obj["type"] == kind)
                    .unwrap()
                    .clone()
            };
            let a = first(&scene);
            let b = first(&again);
            let keys: &[&str] = match kind {
                "arrow" => &["startBinding", "endBinding"],
                "image" => &["src"],
                _ => &["label", "fontSize", "fontFamily"],
            };
            for &key in keys {
                assert!(!a[key].is_null(), "{kind} {key}");
                assert_eq!(a[key], b[key], "{kind} {key}");
            }
        }
    }
}
