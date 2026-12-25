//! Bounded, display-only projections created on the folder worker. Never pass
//! raw notes, file contents, credential records or cached plain-text mirrors
//! of rich content to the conflict UI.
use crate::{
    legacy_note::{private, private_note},
    legacy_table::{column, coordinates},
    shared_merge::Conflict,
};
use serde_json::Value;
use std::{borrow::Cow, ops::Range};

#[path = "compare_board.rs"]
mod board;
#[path = "compare_fields.rs"]
mod fields;
#[cfg(feature = "desktop")]
#[path = "compare_preview.rs"]
mod preview;
#[path = "compare_text.rs"]
mod text;

#[cfg(test)]
#[path = "compare_tests.rs"]
mod tests;

const LIMIT: usize = 32;
type Text = Cow<'static, str>;

#[derive(Clone, Debug)]
pub struct Fragment {
    pub text: Text,
    /// UTF-8 bytes in the clipped, sanitized preview.
    pub mark: Option<Range<usize>>,
}

#[derive(Clone, Debug)]
pub struct Difference {
    pub label: &'static str,
    pub at: String,
    pub sides: [Fragment; 2],
}

#[derive(Clone, Default, Debug)]
pub struct Comparison {
    /// Only numeric metadata from the outer record may reach the UI.
    pub modified_ms: [Option<i64>; 2],
    pub deleted: [bool; 2],
    pub rows: Vec<Difference>,
    pub more: bool,
    /// Position in the displayed rows only. Never enters SharedChoices.
    pub cursor: usize,
    #[cfg(feature = "desktop")]
    pub previews: Vec<preview::Preview>,
}

fn clean(ch: char) -> char {
    match ch {
        '\n' => '↵',
        '\t' => '⇥',
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => ' ',
        other if other.is_control() => ' ',
        _ => ch,
    }
}

fn clip(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let mut output: String = chars.by_ref().take(max_chars).map(clean).collect();
    if chars.next().is_some() {
        output.push('…');
    }
    output
}

fn heading(row: Option<&Value>, hidden: bool, allow_text: bool) -> Text {
    let Some(row) = row else {
        return "Удалено".into();
    };
    if private_note(row) {
        return "Заметка под отдельным паролем".into();
    }
    if hidden {
        return "Открытая версия · текст скрыт".into();
    }
    let name = row["title"]
        .as_str()
        .or_else(|| row["name"].as_str())
        .or_else(|| allow_text.then(|| row.as_str()).flatten())
        .unwrap_or_default();
    if name.trim().is_empty() {
        "Без названия".into()
    } else {
        Text::Owned(clip(name, 100))
    }
}

pub(super) fn summarize(c: &Conflict, spaces: [&Value; 2]) -> (Text, Text, Comparison) {
    let versions = [c.local.as_ref(), c.remote.as_ref()];
    let hidden = versions.into_iter().flatten().any(private_note);
    let [left, right] = versions.map(|v| heading(v, hidden, c.key == "setting:name"));
    let mut diff = Comparison {
        modified_ms: versions.map(|v| v?.get("modified")?.as_i64().filter(|ms| *ms > 0)),
        deleted: versions.map(|v| v.is_none()),
        ..Default::default()
    };
    if !hidden {
        let pair = versions.map(|v| v.unwrap_or(&Value::Null));
        if c.key.starts_with("note:") {
            if pair.iter().all(|n| !n.is_null()) {
                diff.fields(pair, spaces);
            }
            let properties = diff.rows.len();
            // A rich note may retain mirrors from an earlier conversion.
            // Compare only its active representation.
            let data = pair.map(|v| match kind(v) {
                "data" => v["dataText"].as_str(),
                "" if list(&v["body"]).is_empty() && v.get("board").is_none() => {
                    v["dataText"].as_str()
                }
                _ => None,
            });
            diff.prose("Данные", "", data);
            if pair.iter().any(|v| v.get("board").is_some()) {
                diff.board(
                    "",
                    pair.map(|v| {
                        if matches!(kind(v), "canvas" | "") {
                            &v["board"]
                        } else {
                            &Value::Null
                        }
                    }),
                );
            }
            let blocks = pair.map(|v| {
                if matches!(kind(v), "" | "text" | "quick") {
                    list(&v["body"])
                } else {
                    &[][..]
                }
            });
            if blocks.iter().any(|b| !b.is_empty()) {
                diff.blocks("", blocks);
            } else if pair.iter().all(|v| {
                v.get("dataText").is_none()
                    && v.get("board").is_none()
                    && v.get("body").is_none_or(Value::is_array)
                    && matches!(kind(v), "" | "text" | "quick")
            }) {
                // Only legacy plain notes have no canonical body or canvas.
                diff.prose("Текст", "", pair.map(|v| v["plain"].as_str()));
            }
            // Reserve room for metadata even if the body alone hits the cap.
            // Start the reader at the first changed passage.
            diff.rows.rotate_left(properties);
            #[cfg(feature = "desktop")]
            for preview in &mut diff.previews {
                preview.row -= properties;
            }
        } else if c.key.starts_with("ink:") {
            diff.element("", pair);
            #[cfg(feature = "desktop")]
            diff.preview(0, pair, true);
        } else if c.key.starts_with("area:") {
            let grids = pair.map(|v| &v["grid"]);
            if grids[0] != grids[1] {
                diff.dimensions("Сетка", "", grids);
            }
        }
        if diff.rows.is_empty() && left == right && versions.iter().all(Option::is_some) {
            diff.geometry("", pair);
            if diff.rows.is_empty() {
                diff.notice("Изменено содержимое или расположение", "", pair);
            }
        }
    }
    (left, right, diff)
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn fragment(text: Option<&str>, start: usize, suffix: usize) -> Fragment {
    let Some(text) = text else {
        return label("Нет в этой версии");
    };
    if text.is_empty() {
        return label("Пусто");
    }
    // The clipping window is measured in Unicode scalars, marks in UTF-8 bytes.
    let before = text[..start]
        .chars()
        .rev()
        .take(30)
        .map(char::len_utf8)
        .sum::<usize>();
    let mut preview = String::new();
    if before < start {
        preview.push('…');
    }
    preview.extend(text[start - before..start].chars().map(clean));
    let mark_start = preview.len();
    let mut changes = text[start..text.len() - suffix].chars();
    if start + suffix == text.len() {
        preview.push('│');
    }
    preview.extend(changes.by_ref().take(90).map(clean));
    let end = preview.len();
    if changes.next().is_some() {
        preview.push('…');
    } else {
        preview.push_str(&clip(&text[text.len() - suffix..], 30));
    }
    Fragment {
        text: Text::Owned(preview),
        mark: (mark_start < end).then_some(mark_start..end),
    }
}

fn label(text: &'static str) -> Fragment {
    Fragment {
        text: text.into(),
        mark: None,
    }
}

fn kind(block: &Value) -> &str {
    block["type"].as_str().unwrap_or_default()
}

fn displayed(v: &Value) -> Option<&str> {
    let s = v["text"].as_str()?;
    // Legacy links sometimes mirror the local path in the run's text.
    (Some(s) != v["folderPath"].as_str() && Some(s) != v["href"].as_str()).then_some(s)
}

fn caption(v: &Value) -> Option<Cow<'_, str>> {
    if v.get("runs").is_none() {
        return displayed(v).map(Cow::Borrowed);
    }
    let runs = v["runs"].as_array()?.as_slice();
    if let [r] = runs {
        return displayed(r).map(Cow::Borrowed);
    }
    // Do not duplicate a multi-megabyte rich text paragraph on the worker.
    let mut joined = String::new();
    for run in runs.iter().filter_map(displayed) {
        if joined.len() + run.len() > 256 * 1024 {
            return None;
        }
        joined.push_str(run);
    }
    Some(Cow::Owned(joined))
}

fn scalar(v: &Value) -> Option<Cow<'_, str>> {
    match v {
        Value::String(s) => Some(Cow::Borrowed(s)),
        Value::Number(n) if n.as_str().len() <= 64 => Some(Cow::Borrowed(n.as_str())),
        _ => None,
    }
}

fn line_at(parent: &str, n: usize) -> String {
    if parent.is_empty() {
        format!("{}", n + 1)
    } else {
        format!("{parent}.{}", n + 1)
    }
}

impl Comparison {
    fn full(&mut self) -> bool {
        if self.rows.len() >= LIMIT {
            self.more = true;
            true
        } else {
            false
        }
    }

    fn push(&mut self, label: &'static str, at: &str, sides: [Fragment; 2]) {
        if !self.full() {
            self.rows.push(Difference {
                label,
                at: at.into(),
                sides,
            });
        }
    }

    fn text(&mut self, name: &'static str, at: &str, pair: [Option<&str>; 2]) {
        if pair[0] == pair[1] || self.full() {
            return;
        }
        let [a, b] = pair.map(Option::unwrap_or_default);
        let start = a
            .chars()
            .zip(b.chars())
            .take_while(|(x, y)| x == y)
            .map(|(x, _)| x.len_utf8())
            .sum::<usize>();
        let suffix = a[start..]
            .chars()
            .rev()
            .zip(b[start..].chars().rev())
            .take_while(|(x, y)| x == y)
            .map(|(x, _)| x.len_utf8())
            .sum();
        self.push(name, at, pair.map(|v| fragment(v, start, suffix)));
    }

    fn count(&mut self, name: &'static str, at: &str, pair: [usize; 2]) {
        if pair[0] == pair[1] {
            self.push(name, at, [label("Изменено"), label("Изменено")]);
        } else {
            self.push(name, at, pair.map(|n| fragment(Some(&n.to_string()), 0, 0)));
        }
    }

    fn notice(&mut self, name: &'static str, at: &str, pair: [&Value; 2]) {
        self.push(
            name,
            at,
            pair.map(|b| {
                label(if b.is_null() {
                    "Нет в этой версии"
                } else {
                    "Изменено"
                })
            }),
        );
    }

    fn geometry(&mut self, at: &str, pair: [&Value; 2]) {
        let points = pair.map(|v| {
            let position = v["x"]
                .as_f64()
                .zip(v["y"].as_f64())
                .map(|(x, y)| format!("({x:.1}, {y:.1})"));
            let size = v["w"]
                .as_f64()
                .zip(v["h"].as_f64())
                .map(|(w, h)| format!("{w:.1} × {h:.1}"));
            match (position, size) {
                (Some(p), Some(s)) => Some(format!("{p} · {s}")),
                (p, s) => p.or(s),
            }
        });
        self.text(
            "Положение и размер",
            at,
            points.each_ref().map(Option::as_deref),
        );
    }

    fn dimensions(&mut self, label: &'static str, at: &str, pair: [&Value; 2]) {
        let sizes =
            pair.map(|v| Some(format!("{} × {}", v["rows"].as_u64()?, v["cols"].as_u64()?)));
        self.text(label, at, sizes.each_ref().map(Option::as_deref));
    }

    fn table(&mut self, at: &str, pair: [&Value; 2]) {
        self.text("Таблица", at, pair.map(|v| v["name"].as_str()));
        self.dimensions("Строки × столбцы", at, pair);
        let [a, b] = pair.map(|v| &v["cells"]);
        if private(a) || private(b) {
            return;
        }
        // Address spelling is not necessarily canonical in old files. Keep
        // the original key for lookup, but display verified addresses only.
        fn keys(v: &Value) -> impl Iterator<Item = &String> {
            v.as_object().into_iter().flat_map(|m| m.keys())
        }
        for key in keys(a).chain(keys(b).filter(|k| a.get(*k).is_none())) {
            if a[key] == b[key] {
                continue;
            }
            if self.full() {
                return;
            }
            let Some((r, c)) = coordinates(key) else {
                continue;
            };
            let address = format!("{at} · {}{}", column(c), r + 1);
            let fields = [&a[key], &b[key]].map(scalar);
            self.text(
                "Ячейка",
                address.trim_start_matches(" · "),
                fields.each_ref().map(Option::as_deref),
            );
        }
    }

    fn block(&mut self, at: &str, pair: [&Value; 2]) {
        if pair.into_iter().any(private) {
            let name = if pair.iter().any(|v| kind(v) == "credentials") {
                "Учётные данные отличаются"
            } else {
                "Содержимое скрыто"
            };
            self.notice(name, at, pair);
            return;
        }
        let start = self.rows.len();
        let ty = pair
            .iter()
            .find(|v| !v.is_null())
            .map(|v| kind(v))
            .unwrap_or_default();
        if !pair.iter().any(|v| v.is_null()) && kind(pair[0]) != kind(pair[1]) {
            self.push(
                "Тип блока",
                at,
                pair.map(|v| {
                    label(match kind(v) {
                        "paragraph" => "Абзац",
                        "heading" => "Заголовок",
                        "subheading" => "Подзаголовок",
                        "quote" => "Цитата",
                        "code" => "Код",
                        "drawing" => "Рисунок",
                        "image" => "Изображение",
                        "attachment" => "Вложение",
                        "divider" => "Разделитель",
                        "table" => "Таблица",
                        _ => "Блок",
                    })
                }),
            );
            // A type replacement has two independent renderers. Never treat
            // an extension's stale text as a paragraph on the opposite side.
            self.block(at, [pair[0], &Value::Null]);
            self.block(at, [&Value::Null, pair[1]]);
            return;
        }
        match ty {
            "divider" => self.notice("Разделитель", at, pair),
            "drawing" => self.board(at, pair.map(|v| v.get("board").unwrap_or(v))),
            "table" => self.table(at, pair),
            "image" | "attachment" => {
                let attr = if ty == "image" { "alt" } else { "name" };
                self.text(
                    if ty == "image" {
                        "Изображение"
                    } else {
                        "Вложение"
                    },
                    at,
                    pair.map(|v| {
                        v[attr]
                            .as_str()
                            .filter(|s| {
                                Some(*s) != v["src"].as_str() && Some(*s) != v["data"].as_str()
                            })
                            .and_then(|s| s.rsplit(['/', '\\']).next())
                    }),
                );
                if ["data", "src"].iter().any(|k| pair[0][*k] != pair[1][*k]) {
                    self.notice("Содержимое файла отличается", at, pair);
                }
            }
            "paragraph" | "heading" | "subheading" | "quote" | "code" => {
                if pair
                    .iter()
                    .any(|v| crate::legacy_content::protected(&v["runs"]))
                {
                    self.notice("Содержимое скрыто", at, pair);
                    return;
                }
                let text = pair.map(caption);
                if (0..2).any(|i| text[i].is_none() && list(&pair[i]["runs"]).len() > 1) {
                    self.notice("Предпросмотр текста недоступен", at, pair);
                    return;
                }
                self.prose(
                    match ty {
                        "code" => "Код",
                        "heading" => "Заголовок",
                        "subheading" => "Подзаголовок",
                        "quote" => "Цитата",
                        _ => "Текст",
                    },
                    at,
                    text.each_ref().map(Option::as_deref),
                );
                if ty == "code" {
                    self.text("Язык", at, pair.map(|v| v["language"].as_str()));
                }
                if pair[0]["taskState"] != pair[1]["taskState"] {
                    self.push(
                        "Статус задачи",
                        at,
                        pair.map(|block| {
                            label(if block.is_null() {
                                "Нет в этой версии"
                            } else {
                                match block["taskState"].as_str() {
                                    Some("done") => "Выполнено",
                                    Some("cancelled") => "Отменено",
                                    _ => "Открыто",
                                }
                            })
                        }),
                    );
                }
                if start == self.rows.len() {
                    self.notice("Оформление", at, pair)
                }
            }
            _ => {}
        }
        if start == self.rows.len() {
            self.notice(
                if ty == "image" {
                    "Изображение"
                } else if ty == "attachment" {
                    "Вложение"
                } else {
                    "Блок"
                },
                at,
                pair,
            )
        }
        #[cfg(feature = "desktop")]
        if ty == "image" && pair[0]["src"] != pair[1]["src"] {
            self.preview(start, pair, true);
        }
    }

    // Match nearby unchanged blocks and quick-entry IDs before pairing edits.
    // A single inserted row should not mark every following block as changed.
    // A fixed lookahead keeps long, unrelated documents out of quadratic LCS.
    fn blocks(&mut self, parent: &str, [a, b]: [&[Value]; 2]) {
        let matches = |x: &Value, y: &Value| match (x["id"].as_str(), y["id"].as_str()) {
            (Some(i), Some(j)) if !i.is_empty() => i == j,
            _ => x == y,
        };
        let (mut i, mut j) = (0, 0);
        while i < a.len() || j < b.len() {
            let left = a.get(i);
            let right = b.get(j);
            if left == right {
                i += 1;
                j += 1;
                continue;
            }
            if self.full() {
                break;
            }
            let mut pair = [left.unwrap_or(&Value::Null), right.unwrap_or(&Value::Null)];
            if let [Some(x), Some(y)] = [left, right]
                && !matches(x, y)
            {
                let l = a[i + 1..].iter().take(8).position(|v| matches(v, y));
                let r = b[j + 1..].iter().take(8).position(|v| matches(v, x));
                if l.is_some() && (r.is_none() || l < r) {
                    pair[1] = &Value::Null
                } else if r.is_some() && (l.is_none() || r < l) {
                    pair[0] = &Value::Null
                }
            }
            let at = line_at(parent, if pair[0].is_null() { j } else { i });
            self.block(&at, pair);
            i += usize::from(!pair[0].is_null() || left.is_some_and(Value::is_null));
            j += usize::from(!pair[1].is_null() || right.is_some_and(Value::is_null));
        }
    }
}
