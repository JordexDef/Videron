//! Public map-reading excerpts compatible with the original client's mapExcerpt.
//! Keep only bounded text and addresses here. Images and formulas are loaded
//! only when their fragment becomes visible.
use crate::{legacy_content::protected, legacy_note::private, legacy_table};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct Fragment {
    pub key: String,
    pub path: String,
    pub kind: &'static str,
    pub text: String,
    pub task: Option<&'static str>,
    pub heading: bool,
}

#[derive(Clone, Debug)]
pub struct TablePreview {
    pub rows: Vec<Vec<String>>,
    pub header_rows: Vec<usize>,
    pub header_cols: Vec<usize>,
}

fn board(block: &Value) -> &Value {
    block.get("board").unwrap_or(block)
}

impl Fragment {
    /// Only a missing media caption needs translation. An author's caption
    /// can itself be identical to one of the interface labels.
    pub fn display_text(
        &self,
        translate: impl FnOnce(&'static str) -> String,
    ) -> std::borrow::Cow<'_, str> {
        match (self.kind, self.text.is_empty()) {
            ("image", true) => translate("Изображение").into(),
            ("drawing", true) => translate("Рисунок").into(),
            _ => self.text.as_str().into(),
        }
    }

    pub fn preference(&self) -> Value {
        json!({"key":self.key,"path":self.path,"kind":self.kind})
    }

    /// Resolve against the live public note. Do not retain borrowed media
    /// across editor changes. For drawings this returns the board itself.
    pub fn source<'a>(&self, note: &'a Value) -> Option<&'a Value> {
        if private(note) {
            return None;
        }
        let mut path = self.path.split('/');
        let mut at = match path.next()? {
            "canvas" => note.get("board")?,
            "data" => note.get("dataText")?,
            "body" => {
                let block = note["body"].get(path.next()?.parse::<usize>().ok()?)?;
                if private(block) {
                    return None;
                }
                if block["type"] == "drawing" {
                    board(block)
                } else {
                    block
                }
            }
            _ => return None,
        };
        if let Some(index) = path.next() {
            if private(at) {
                return None;
            }
            at = at["elements"].get(index.parse::<usize>().ok()?)?;
            if let Some(index) = path.next() {
                if private(at) {
                    return None;
                }
                at = at["body"].get(index.parse::<usize>().ok()?)?;
            }
        }
        (!protected(at)).then_some(at)
    }

    pub fn table(&self, note: &Value) -> Option<TablePreview> {
        if self.kind != "table" {
            return None;
        }
        let element = self.source(note)?;
        let boards = if note["type"] == "canvas" {
            if protected(&note["board"]) {
                return None;
            }
            vec![note["board"]["elements"].as_array()?.as_slice()]
        } else {
            note["body"]
                .as_array()?
                .iter()
                .filter(|b| b["type"] == "drawing" && !protected(b))
                .filter_map(|b| board(b)["elements"].as_array().map(Vec::as_slice))
                .collect()
        };
        let table = legacy_table::corner(&boards, element)?;
        Some(TablePreview {
            rows: (0..table.rows)
                .map(|r| {
                    (0..table.cols)
                        .map(|c| clip(table.cell(r, c).text.chars(), 100))
                        .collect()
                })
                .collect(),
            header_rows: table.header_rows,
            header_cols: table.header_cols,
        })
    }
}

// JavaScript's text lengths and key fingerprints are measured in UTF-16.
// Avoid allocating the full text of a long code block or joining all runs.
fn clip(chars: impl Iterator<Item = char>, limit: usize) -> String {
    let mut text = String::new();
    let mut units = 0;
    for c in chars {
        units += c.len_utf16();
        if units > limit {
            while text.encode_utf16().count() >= limit {
                text.pop();
            }
            text.push('…');
            break;
        }
        text.push(c);
    }
    text
}

const EXCERPT_UNITS: usize = 960;

fn whitespace(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn text_excerpt(s: &str) -> String {
    // The UTF-8 byte count always bounds the UTF-16 length from above.
    // Common single-run paragraphs need just one slice and one allocation.
    if s.len() <= EXCERPT_UNITS {
        s.trim_matches(whitespace).to_owned()
    } else {
        excerpt(s.chars())
    }
}

fn excerpt(chars: impl Iterator<Item = char>) -> String {
    // Match trim() before clip() even if trailing spaces span several runs.
    let mut text = String::new();
    let mut units = 0;
    for c in chars.skip_while(|&c| whitespace(c)) {
        if units + c.len_utf16() > EXCERPT_UNITS {
            if whitespace(c) {
                continue;
            }
            if units == EXCERPT_UNITS {
                text.pop();
            }
            text.push('…');
            break;
        }
        units += c.len_utf16();
        text.push(c);
    }
    text.truncate(text.trim_end_matches(whitespace).len());
    text
}

fn fragment_key(base: &str, s: &str) -> String {
    let mut n = s.encode_utf16().fold(2166136261u32, |hash, c| {
        (hash ^ u32::from(c)).wrapping_mul(16777619)
    });
    // A u32 fits in seven base-36 digits. Write the suffix backwards
    // on the stack, then allocate the complete key once.
    let mut digits = ['0'; 7];
    let mut start = digits.len();
    loop {
        start -= 1;
        digits[start] = char::from_digit(n % 36, 36).unwrap();
        n /= 36;
        if n == 0 {
            break;
        }
    }
    let mut key = String::with_capacity(base.len() + 8);
    key.push_str(base);
    key.push('/');
    key.extend(&digits[start..]);
    key
}

fn label(name: &str) -> String {
    let mut space = false;
    let chars = name.trim().chars().filter_map(|c| {
        if !c.is_whitespace() {
            space = false;
            Some(c)
        } else if space {
            None
        } else {
            space = true;
            Some(' ')
        }
    });
    clip(chars, 46)
}

fn task(block: &Value) -> Option<&'static str> {
    if block["type"] != "paragraph" {
        return None;
    }
    let style = block["listStyle"].as_str()?;
    if !matches!(style, "task" | "task-choice") {
        return None;
    }
    Some(match block["taskState"].as_str() {
        Some("done") => "done",
        Some("cancelled") if style == "task-choice" => "cancelled",
        _ => "pending",
    })
}

#[derive(Default)]
struct Builder {
    counts: HashMap<String, usize>,
    items: Vec<Fragment>,
}
impl Builder {
    fn add(
        &mut self,
        base: String,
        path: String,
        kind: &'static str,
        text: String,
    ) -> &mut Fragment {
        let n = self.counts.entry(base.clone()).or_default();
        let key = if *n == 0 { base } else { format!("{base}/{n}") };
        *n += 1;
        self.items.push(Fragment {
            key,
            path,
            kind,
            text,
            task: None,
            heading: false,
        });
        self.items.last_mut().unwrap()
    }
    fn text(
        &mut self,
        base: &str,
        path: String,
        kind: &'static str,
        text: String,
    ) -> Option<&mut Fragment> {
        if text.is_empty() {
            return None;
        }
        Some(self.add(fragment_key(base, &text), path, kind, text))
    }
    fn block(&mut self, b: &Value, path: String, object: Option<&str>) {
        let Some(ty) = b["type"].as_str() else { return };
        let text = match ty {
            "paragraph" | "heading" | "subheading" | "quote" => {
                let runs = b["runs"].as_array().map(Vec::as_slice).unwrap_or_default();
                if let [run] = runs {
                    text_excerpt(run["text"].as_str().unwrap_or_default())
                } else {
                    excerpt(
                        runs.iter()
                            .filter_map(|r| r["text"].as_str())
                            .flat_map(str::chars),
                    )
                }
            }
            "code" => text_excerpt(b["text"].as_str().unwrap_or_default()),
            "attachment" if object.is_none() => {
                let name = b["name"]
                    .as_str()
                    .unwrap_or_default()
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or_default();
                let clean=excerpt(name.chars().filter(|c|!matches!(c,'\0'..='\u{1f}'|'\u{7f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')));
                if clean.is_empty() {
                    "attachment".to_owned()
                } else {
                    clean
                }
            }
            _ => return,
        };
        let kind = if ty == "code" { "code" } else { "text" };
        if let Some(f) = self.text(object.unwrap_or(ty), path, kind, text) {
            f.task = task(b);
            f.heading = matches!(ty, "heading" | "subheading");
        }
    }

    fn image(&mut self, b: &Value, path: String, key: Option<String>) {
        let Some(src) = b["src"].as_str() else { return };
        let Some((mime, data)) = src
            .get(..src.floor_char_boundary(32.min(src.len())))
            .and_then(|s| s.split_once(','))
        else {
            return;
        };
        if !matches!(
            mime.to_ascii_lowercase().as_str(),
            "data:image/png;base64"
                | "data:image/jpeg;base64"
                | "data:image/jpg;base64"
                | "data:image/gif;base64"
                | "data:image/webp;base64"
                | "data:image/bmp;base64"
                | "data:image/avif;base64"
        ) || data.is_empty()
        {
            return;
        }
        let Some(tail) = src.get(src.len().saturating_sub(96)..) else {
            return;
        };
        let key = key.unwrap_or_else(|| fragment_key(&format!("image/{}", src.len()), tail));
        let name = label(b["alt"].as_str().unwrap_or_default());
        self.add(key, path, "image", name);
    }

    fn scene(&mut self, board: &Value, path: &str) {
        let elements = board["elements"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let id = |el: &Value| {
            el["id"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 512)
                .map(str::to_owned)
        };
        if elements.iter().any(|e| {
            !e.is_null() && !matches!(e["type"].as_str(), Some("text" | "table" | "image"))
        }) || board["strokes"].as_array().is_some_and(|s| !s.is_empty())
        {
            let first = elements
                .first()
                .and_then(id)
                .unwrap_or_else(|| path.to_owned());
            self.add(
                format!("drawing/{first}"),
                path.to_owned(),
                "drawing",
                String::new(),
            );
        }
        for (i, el) in elements.iter().enumerate() {
            let at = format!("{path}/{i}");
            let key = format!("object/{}", id(el).as_deref().unwrap_or(&at));
            match el["type"].as_str() {
                Some("table") if el["name"].is_string() => {
                    self.add(
                        key,
                        at,
                        "table",
                        label(el["name"].as_str().unwrap_or_default()),
                    );
                }
                Some("image") => self.image(el, at, Some(key)),
                Some("text") if el.get("body").is_some() => {
                    for (j, b) in el["body"].as_array().into_iter().flatten().enumerate() {
                        let nested = format!("{at}/{j}");
                        if b["type"] == "image" {
                            self.image(b, nested, Some(format!("{key}/image/{j}")));
                        } else {
                            self.block(b, nested, Some(&key));
                        }
                    }
                }
                _ if el["type"] == "text" || el["label"].is_string() => {
                    if let Some(text) = el["text"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .or_else(|| el["label"].as_str())
                    {
                        let text = text_excerpt(text);
                        if !text.is_empty() {
                            self.add(key, at, "text", text);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

pub fn fragments(note: &Value) -> Vec<Fragment> {
    if private(note) {
        return Vec::new();
    }
    let mut out = Builder::default();
    match note["type"].as_str() {
        Some("data") => {
            let value = note["dataText"].as_str().unwrap_or_default();
            out.text(
                "data",
                "data".into(),
                "code",
                excerpt(value.chars().take(EXCERPT_UNITS + 1)),
            );
        }
        Some("canvas") => {
            if !protected(&note["board"]) {
                out.scene(&note["board"], "canvas");
            }
        }
        None | Some("text" | "quick") => {
            let blocks = match note.get("body") {
                None => &[][..],
                Some(Value::Array(b)) => b.as_slice(),
                _ => return Vec::new(),
            };
            if blocks.is_empty() {
                for (i, text) in note["plain"]
                    .as_str()
                    .unwrap_or_default()
                    .lines()
                    .enumerate()
                {
                    out.text("paragraph", format!("body/{i}"), "text", text_excerpt(text));
                }
            } else {
                for (i, b) in blocks.iter().enumerate() {
                    if protected(b) {
                        continue;
                    }
                    let path = format!("body/{i}");
                    match b["type"].as_str() {
                        Some("image") => out.image(b, path, None),
                        Some("drawing") => out.scene(board(b), &path),
                        _ => out.block(b, path, None),
                    }
                }
            }
        }
        _ => {}
    }
    out.items
}

fn chosen(items: &[Fragment], pref: &Value) -> Option<usize> {
    if let Some(key) = pref["key"].as_str()
        && let Some(i) = items.iter().position(|f| f.key == key)
    {
        return Some(i);
    }
    let path = pref["path"].as_str()?;
    let kind = pref["kind"].as_str()?;
    items.iter().position(|f| f.path == path && f.kind == kind)
}

/// A zero index on an empty slice is only a cursor. Callers use .get(index).
pub fn preferred(items: &[Fragment], pref: Option<&Value>) -> usize {
    pref.and_then(|p| chosen(items, p))
        .or_else(|| {
            items.iter().position(|f| {
                !f.heading
                    && (f.kind != "text"
                        || f.text
                            .split_whitespace()
                            .any(|word| !word.starts_with('#') || word == "#"))
            })
        })
        .unwrap_or(0)
}

pub fn pinned(items: &[Fragment], i: usize, pref: Option<&Value>) -> bool {
    pref.and_then(|p| chosen(items, p)) == Some(i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "desktop")]
    #[test]
    fn media_captions_translate_only_when_generated() {
        let items = fragments(&json!({"type":"canvas","board":{"elements":[
            {"type":"rect","id":"box"},
            {"type":"image","id":"pic","src":"data:image/png;base64,AAAA","alt":" "},
            {"type":"image","id":"alt","src":"data:image/png;base64,AAAA","alt":"Изображение"},
            {"type":"text","id":"txt","text":"Рисунок"}
        ]}}));
        let english = crate::i18n::Translator::new("en", None);
        let labels: Vec<_> = items
            .iter()
            .map(|f| f.display_text(|key| english.text(key).to_owned()))
            .collect();
        assert_eq!(labels, ["Drawing", "Image", "Изображение", "Рисунок"]);
        assert_eq!(items[0].display_text(str::to_owned), "Рисунок");
        assert_eq!(items[1].display_text(str::to_owned), "Изображение");
        assert_eq!(
            items[1].preference(),
            json!({"key":"object/pic","path":"canvas/1","kind":"image"})
        );
    }

    #[test]
    fn short_runs_match_streamed_utf16_excerpts_and_keys() {
        for text in [
            "\u{feff}\t🚀 Удачи\u{a0} \n".to_owned(),
            "a".repeat(960),
            "🐝".repeat(240),
            format!("{}\u{3000}🚀", "а".repeat(959)),
        ] {
            let at = text.floor_char_boundary(text.len() / 2);
            let block = |runs: Value| json!({"type":"paragraph", "runs":runs});
            let single = block(json!([{"text":text}]));
            let split = block(json!([{"text":&text[..at]}, {"text":&text[at..]}]));
            let hidden = block(json!([{"text":text, "vault":"locked"}]));
            let items = fragments(&json!({"body":[single,hidden,split]}));
            assert_eq!(items.len(), 2);
            assert_eq!(items[0].text, items[1].text);
            assert_eq!(items[1].key, format!("{}/1", items[0].key));
            let pref = json!({"key":items[1].key,"path":"body/0","kind":"text"});
            assert_eq!(preferred(&items, Some(&pref)), 1);
            let stale = json!({"key":null,"path":"body/2","kind":"text"});
            assert_eq!(preferred(&items, Some(&stale)), 1);
        }
        assert_eq!(fragment_key("paragraph", "🚀 Удачи"), "paragraph/rgxhs2");
    }
}
