use super::*;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use videron_map::{delimited, legacy_content::protected, legacy_note};

const TEXT_LIMIT: usize = 24_576;
const MEDIA_LIMIT: usize = 5;
const PART_LIMIT: usize = 100;
const DATA_LIMIT: usize = 65_536;
const CODE_LIMIT: usize = 16_384;

pub(super) struct Content {
    parts: Vec<Part>,
    busy: Rc<Cell<bool>>,
}

enum Part {
    Locked,
    Protected,
    Empty,
    More,
    Text(Style, SharedString, Option<SharedString>),
    Code(SharedString, SharedString),
    Table {
        rows: Vec<Vec<SharedString>>,
        header: bool,
    },
    Divider,
    Media(RefCell<Media>),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Paragraph,
    Heading,
    Subheading,
    Done,
    Quote,
    Attachment,
}
enum Media {
    Queued(Value),
    Loading(Entity<Option<tile_preview::Cover>>),
}

// Older web clients count UTF-16 code units. Stop before a split surrogate.
fn clip(text: &str, left: &mut usize) -> SharedString {
    for (i, c) in text.char_indices() {
        if *left < c.len_utf16() {
            *left = 0;
            return format!("{}…", &text[..i]).into();
        }
        *left -= c.len_utf16();
    }
    text.to_owned().into()
}

// Never treat a physical newline in a quoted cell as the end of a record.
// Scan only the prefix, so opening a million-row note does not index it.
fn records(text: &str) -> &str {
    if text.len() <= DATA_LIMIT {
        return text;
    }
    let (mut quoted, mut end, mut units) = (false, 0, 0);
    for (i, ch) in text.char_indices() {
        units += ch.len_utf16();
        if units > DATA_LIMIT {
            return &text[..end];
        }
        match ch {
            '"' => quoted = !quoted,
            '\r' | '\n' if !quoted => end = i + 1,
            _ => {}
        }
    }
    text
}

fn data(note: &Value) -> Vec<Part> {
    let source = note["dataText"].as_str().unwrap_or_default();
    if source.is_empty() {
        return vec![Part::Empty];
    }
    let language = note["dataLanguage"].as_str().unwrap_or("text");
    let format = match language {
        "" | "text" => delimited::detect(source),
        other => Some(other),
    };
    if let Some(format @ ("csv" | "tsv")) = format {
        let sample = records(source);
        let sep = if format == "csv" { b',' } else { b'\t' };
        if let Ok(index) = delimited::Index::parse(sample.to_owned(), sep, &AtomicBool::new(false))
            && index.rows() > 0
            && index.cols() > 0
        {
            let mut more = source.len() > sample.len() || index.rows() > 80 || index.cols() > 12;
            let rows = (0..index.rows().min(80))
                .map(|r| {
                    (0..index.cols().min(12))
                        .map(|c| {
                            let value = index.preview(r, c);
                            let mut left = 256;
                            let visible = clip(&value, &mut left);
                            more |= left == 0 && visible.as_str() != value;
                            visible
                        })
                        .collect()
                })
                .collect();
            let mut parts = vec![Part::Table {
                rows,
                header: note["dataHasHeader"] != false,
            }];
            if more {
                parts.push(Part::More)
            }
            return parts;
        }
    }
    // A malformed or incomplete table remains readable as source.
    let mut budget = CODE_LIMIT;
    let mut parts = vec![Part::Code(
        clip(source, &mut budget),
        language.chars().take(32).collect::<String>().into(),
    )];
    if source.encode_utf16().nth(CODE_LIMIT).is_some() {
        parts.push(Part::More);
    }
    parts
}

fn parts(note: Option<&Value>) -> Vec<Part> {
    let Some(note) = note else {
        return vec![Part::Locked];
    };
    if legacy_note::private(note) || note["locked"] == true {
        return vec![Part::Locked];
    }
    if protected(&note["body"]) || protected(&note["board"]) {
        return vec![Part::Protected];
    }
    let body = match note.get("body") {
        None => &[][..],
        Some(Value::Array(rows)) => rows.as_slice(),
        _ => return vec![Part::Protected],
    };
    match note["type"].as_str() {
        Some("data") => return data(note),
        Some("canvas") => {
            return match note.get("board") {
                Some(board) => vec![Part::Media(RefCell::new(Media::Queued(
                    json!({"type":"canvas","board":board}),
                )))],
                None => vec![Part::Empty],
            };
        }
        Some("text" | "quick") | None => {}
        _ => return vec![Part::Empty],
    }

    let mut result = vec![];
    let mut budget = TEXT_LIMIT;
    if body.is_empty()
        && let Some(s) = note["plain"].as_str()
    {
        let text = clip(s, &mut budget);
        if !text.trim().is_empty() {
            result.push(Part::Text(Style::Paragraph, text, None))
        }
    }
    let quick = note["type"] == "quick";
    let mut media = 0;
    // Obsidian's generated Text Elements can exceed the preview budget
    // before we reach Drawing. Queue its scene first, keeping other blocks.
    let scene = tile_preview::legacy_scene_at(note).map(|(index, record)| {
        result.push(Part::Media(RefCell::new(Media::Queued(record))));
        media += 1;
        index
    });
    let mut i = 0;
    while i < body.len() && result.len() < PART_LIMIT && budget > 0 {
        let block = &body[i];
        let kind = block["type"].as_str().unwrap_or_default();
        let start = i;
        i += 1;
        if Some(start) == scene {
            continue;
        }
        if matches!(kind, "drawing" | "image") || tile_preview::scene_attachment(block) {
            if media == MEDIA_LIMIT {
                result.push(Part::More);
                return result;
            }
            media += 1;
            result.push(Part::Media(RefCell::new(Media::Queued(
                json!({"body":[block]}),
            ))));
            continue;
        }
        let style = match kind {
            "divider" if !result.is_empty() => {
                result.push(Part::Divider);
                continue;
            }
            "code" => {
                let text = clip(block["text"].as_str().unwrap_or_default(), &mut budget);
                if !text.trim().is_empty() {
                    let lang = block["language"]
                        .as_str()
                        .unwrap_or("auto")
                        .chars()
                        .take(32)
                        .collect::<String>();
                    result.push(Part::Code(text, lang.into()));
                }
                continue;
            }
            "attachment" => Style::Attachment,
            "heading" => Style::Heading,
            "subheading" => Style::Subheading,
            "quote" => Style::Quote,
            "paragraph"
                if matches!(
                    (block["listStyle"].as_str(), block["taskState"].as_str()),
                    (Some("task" | "task-choice"), Some("done"))
                        | (Some("task-choice"), Some("cancelled"))
                ) =>
            {
                Style::Done
            }
            "paragraph" => Style::Paragraph,
            _ => continue,
        };
        // Feed an ordered run to the same formatter as the note editor,
        // keeping ordinals and indentation across neighbouring paragraphs.
        let ordered = |b: &Value| {
            b["type"] == "paragraph"
                && matches!(b["listStyle"].as_str(), Some("decimal" | "parenthesis"))
        };
        if !quick && ordered(block) {
            while i < body.len() && ordered(&body[i]) && i - start < PART_LIMIT - result.len() {
                i += 1;
            }
        }
        let text = if style == Style::Attachment {
            clip(block["name"].as_str().unwrap_or_default(), &mut budget)
        } else {
            clip(&legacy_note::block_text(&body[start..i]), &mut budget)
        };
        if !text.trim().is_empty() {
            let date = if quick {
                crate::editor::Editor::quick_date(&block["created"]).map(Into::into)
            } else {
                None
            };
            result.push(Part::Text(style, text, date));
        }
    }
    if i < body.len() || budget == 0 {
        result.push(Part::More);
    }
    if result.is_empty() {
        result.push(Part::Empty);
    }
    result
}

impl Content {
    pub(super) fn new(note: Option<&Value>, cx: &mut Context<MapView>) -> Self {
        let view = Self {
            parts: parts(note),
            busy: Rc::new(Cell::new(false)),
        };
        view.request_next(cx);
        view
    }

    // Decode at most one bitmap/board at a time. On close or navigation the
    // loader loses both weak targets and drops any late result immediately.
    fn request_next(&self, cx: &mut Context<MapView>) {
        if self.busy.get() {
            return;
        }
        for part in &self.parts {
            if let Part::Media(entry) = part {
                let mut state = entry.borrow_mut();
                if let Media::Queued(record) = &mut *state {
                    *state = Media::Loading(tile_preview::load_large(
                        std::mem::take(record),
                        &self.busy,
                        cx,
                    ));
                    return;
                }
            }
        }
    }

    #[cfg(feature = "screenshots")]
    pub(super) fn loaded_media(&self, cx: &App) -> usize {
        self.parts
            .iter()
            .filter(|item| {
                matches!(item,Part::Media(cell)
            if matches!(&*cell.borrow(), Media::Loading(pic) if pic.read(cx).is_some()))
            })
            .count()
    }

    pub(super) fn render(&self, width: f32, pal: Palette, cx: &mut Context<MapView>) -> AnyElement {
        self.request_next(cx);
        let width = width.max(1.);
        let msg = |text: SharedString| {
            div()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .py(px(20.))
                .text_size(px(13.))
                .text_color(rgb(pal.muted))
                .child(text)
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(width))
            .gap(px(12.))
            .text_color(rgb(pal.text))
            .text_size(px(15.))
            .line_height(px(23.))
            .children(self.parts.iter().map(|part| {
                match part {
                    Part::Locked | Part::Protected => {
                        let hidden = if matches!(part, Part::Locked) {
                            tr("Чтобы прочитать содержимое, откройте заметку")
                        } else {
                            tr("Защищённый блок скрыт")
                        };
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap_3()
                            .py(px(60.))
                            .text_color(rgb(pal.muted))
                            .child(crate::library_sidebar::icon(
                                crate::library_sidebar::Icon::Lock,
                                28.,
                                pal.muted,
                            ))
                            .child(hidden)
                            .into_any_element()
                    }
                    Part::Empty => msg(tr("Пока пусто")).py(px(60.)).into_any_element(),
                    Part::More => {
                        msg(tr("Откройте заметку, чтобы увидеть продолжение")).into_any_element()
                    }
                    Part::Divider => div()
                        .w_full()
                        .flex_none()
                        .h(px(1.))
                        .bg(rgb(pal.line))
                        .into_any_element(),
                    Part::Text(style, text, date) => div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .flex_none()
                        .gap_1()
                        .when_some(date.clone(), |d, t| {
                            d.child(div().text_size(px(11.)).text_color(rgb(pal.muted)).child(t))
                        })
                        .child(
                            div()
                                .w_full()
                                .when(*style == Style::Heading, |d| {
                                    d.font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(21.))
                                        .line_height(px(29.))
                                })
                                .when(*style == Style::Subheading, |d| {
                                    d.font_weight(FontWeight::SEMIBOLD).text_size(px(17.))
                                })
                                .when(*style == Style::Done, |d| {
                                    d.text_color(rgb(pal.muted)).line_through()
                                })
                                .when(*style == Style::Quote, |d| {
                                    d.text_color(rgb(pal.muted)).italic()
                                })
                                .when(*style == Style::Attachment, |d| {
                                    d.flex().gap_2().items_center().child(crate::tab_icon::icon(
                                        "lucide/paperclip",
                                        pal.muted,
                                        15.,
                                    ))
                                })
                                .child(text.clone()),
                        )
                        .into_any_element(),
                    Part::Code(text, lang) => {
                        let runs = crate::editor_code::syntax_runs(lang, text, pal);
                        let styled = StyledText::new(text.clone());
                        let styled = if runs.is_empty() || runs.len() > 1500 {
                            styled
                        } else {
                            styled.with_runs(runs)
                        };
                        div()
                            .flex_none()
                            .w_full()
                            .p(px(12.))
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(pal.line))
                            .bg(rgb(pal.panel))
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .font_family(if cfg!(windows) {
                                "Consolas"
                            } else {
                                "monospace"
                            })
                            .child(styled)
                            .into_any_element()
                    }
                    Part::Media(entry) => {
                        let state = entry.borrow();
                        let cover = match &*state {
                            Media::Queued(_) => None,
                            Media::Loading(pic) => pic.read(cx).as_ref(),
                        };
                        let h = cover.map_or(80., |c| c.reading_height(width));
                        div()
                            .w_full()
                            .h(px(h))
                            .flex_none()
                            .flex()
                            .items_center()
                            .rounded_md()
                            .overflow_hidden()
                            .child(cover.map(|c| c.render(pal)).unwrap_or_else(|| {
                                msg(if self.busy.get() {
                                    tr("Загрузка…")
                                } else {
                                    tr("Предпросмотр недоступен")
                                })
                                .into_any_element()
                            }))
                            .into_any_element()
                    }
                    Part::Table { rows, header } => {
                        let columns = rows[0].len();
                        let w = (width - 2.).max(80. * columns as f32);
                        div()
                            .id("look-table")
                            .flex_none()
                            .w_full()
                            .overflow_x_scroll()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(pal.line))
                            .text_size(px(13.))
                            .line_height(px(29.))
                            .children(rows.iter().enumerate().map(|(r, row)| {
                                div()
                                    .w(px(w))
                                    .flex()
                                    .h(px(30.))
                                    .when(r > 0, |d| d.border_t_1().border_color(rgb(pal.line)))
                                    .when(*header && r == 0, |d| {
                                        d.bg(rgb(pal.active)).font_weight(FontWeight::SEMIBOLD)
                                    })
                                    .children(row.iter().enumerate().map(|(c, cell)| {
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .px(px(8.))
                                            .truncate()
                                            .when(c > 0, |d| {
                                                d.border_l_1().border_color(rgb(pal.line))
                                            })
                                            .child(cell.clone())
                                    }))
                            }))
                            .into_any_element()
                    }
                }
            }))
            .into_any_element()
    }
}

#[cfg(all(test, feature = "screenshots"))]
pub(super) fn check_csv_preview(note: &Value) {
    let view = parts(Some(note));
    let [Part::Table { rows, .. }, Part::More] = view.as_slice() else {
        panic!("missing CSV projection");
    };
    assert_eq!(rows.len(), 80);
    assert_eq!(rows[79].len(), 4);
    assert_eq!(&*rows[79][1], "north↵east");
}

#[cfg(test)]
mod tests {
    use super::{CODE_LIMIT, DATA_LIMIT, MEDIA_LIMIT, PART_LIMIT, Part, Style, parts};
    use serde_json::json;

    #[test]
    fn protected_data_cannot_survive_as_a_title_body_snapshot_or_cached_plain_text() {
        assert!(matches!(parts(None).as_slice(), [Part::Locked]));
        for note in [
            json!({"sealed":"cipher","plain":"stale"}),
            json!({"type":"data","locked":true,"dataText":"login,password"}),
            json!({"type":"canvas","board":{"elements":[{"type":"text","text":"old","body":[{"type":"credentials"}]}]}}),
            json!({"body":[{"type":"paragraph","runs":[{"sealed":"cipher","text":"old"}]}]}),
            json!({"plain":"stale","body":[{"type":"code","text":"cached"},{"type":"credentials","rows":[{"password":"secret"}]}]}),
            json!({"plain":"stale","body":[{"type":"image","src":"data:image/png;base64,xxx"},{"type":"drawing","board":{"elements":[{"type":"text","vault":"cipher"}]}}]}),
        ] {
            assert!(matches!(
                parts(Some(&note)).as_slice(),
                [Part::Locked | Part::Protected]
            ));
        }
        let unknown = json!({"plain":"stale","body":[{"type":"unknown","text":"internal"}]});
        assert!(matches!(parts(Some(&unknown)).as_slice(), [Part::Empty]));
    }

    #[test]
    fn ordered_lists_tasks_code_and_quick_entries_keep_their_order() {
        let note = json!({"body":[
            {"type":"heading","runs":[{"text":"Agenda"}]},
            {"type":"paragraph","listStyle":"decimal","runs":[{"text":"First"}]},
            {"type":"paragraph","listStyle":"decimal","runs":[{"text":"Second"}]},
            {"type":"paragraph","listStyle":"task-choice","taskState":"cancelled","runs":[{"text":"Later"}]},
            {"type":"code","language":"python","text":"print(1)"},
            {"type":"attachment","data":"not-rendered","name":"readme.md"}
        ]});
        let view = parts(Some(&note));
        let [
            Part::Text(Style::Heading, a, _),
            Part::Text(_, b, _),
            Part::Text(Style::Done, c, _),
            Part::Code(d, lang),
            Part::Text(Style::Attachment, name, _),
        ] = view.as_slice()
        else {
            panic!("unexpected projected blocks")
        };
        assert_eq!(&**a, "Agenda");
        assert_eq!(&**b, "1. First\n2. Second");
        assert_eq!(&**c, "☒ Later");
        assert_eq!(&**d, "print(1)");
        assert_eq!(&**lang, "python");
        assert_eq!(&**name, "readme.md");
        let quick = json!({"type":"quick","body":[
            {"type":"paragraph","created":1700000000000u64,"runs":[{"text":"Latest"}]},
            {"type":"paragraph","created":1600000000000u64,"runs":[{"text":"Earlier"}]}
        ]});
        assert!(matches!(parts(Some(&quick)).as_slice(),
            [Part::Text(_,latest,Some(_)),Part::Text(_,earlier,Some(_))] if &**latest=="Latest" && &**earlier=="Earlier"));
    }

    #[test]
    fn csv_tsv_quotes_and_incomplete_records_respect_sample_boundaries() {
        let sample = format!(
            "name,value\r\n\"two\nlines\",42\r\n\"outside\n{}",
            "x".repeat(DATA_LIMIT)
        );
        let csv =
            json!({"type":"data","dataText":sample,"dataLanguage":"csv","dataHasHeader":false});
        let view = parts(Some(&csv));
        let [
            Part::Table {
                rows,
                header: false,
            },
            Part::More,
        ] = view.as_slice()
        else {
            panic!("missing table")
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(&*rows[1][0], "two↵lines");
        assert_eq!(&*rows[1][1], "42");
        let tsv = json!({"type":"data","dataText":"City\tTrip\nParis\t2\n".repeat(100)});
        assert!(matches!(parts(Some(&tsv)).as_slice(),
            [Part::Table{rows,header:true},Part::More] if rows.len()==80 && rows[0].len()==2));
        let broken = json!({"type":"data","dataText":"a,b\n1,\"unfinished","dataLanguage":"csv"});
        assert!(matches!(
            parts(Some(&broken)).as_slice(),
            [Part::Code(_, _)]
        ));
    }

    #[test]
    fn media_count_and_unicode_samples_are_bounded() {
        let many = json!({"body":vec![json!({"type":"drawing","board":{"elements":[]}});20]});
        let view = parts(Some(&many));
        assert_eq!(
            view.iter().filter(|v| matches!(v, Part::Media(_))).count(),
            MEDIA_LIMIT
        );
        assert!(matches!(view.last(), Some(Part::More)));
        let long = json!({"type":"data","dataLanguage":"python","dataText":"🌱".repeat(100000)});
        assert!(matches!(parts(Some(&long)).as_slice(),
            [Part::Code(s,_),Part::More] if s.chars().count()==CODE_LIMIT/2+1 && s.ends_with('…')));
        let note = json!({"body":vec![json!({"type":"paragraph","runs":[{"text":"Line"}]});105]});
        let view = parts(Some(&note));
        assert_eq!(view.len(), PART_LIMIT + 1);
        assert!(matches!(view.last(), Some(Part::More)));
    }
}
