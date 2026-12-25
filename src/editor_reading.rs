//! Small, session-only bookmarks. Saving a read-only visit must not clone
//! the document or create an edit. Protected views use the same sealed buffer
//! as undo, and only reopen after the note itself has been unlocked.
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize)]
pub(crate) struct ReadingPosition {
    selection: Option<Selection>,
    scroll: Option<ScrollAnchor>,
    canvas: Option<[f32; 3]>,
}

#[derive(Serialize, Deserialize)]
struct Selection {
    anchor: Pos,
    caret: Pos,
    text: [u8; 32],
}

// Feed text directly from runs, including row boundaries. A user reading one
// paragraph never pays for hashing embedded media or the rest of the note.
fn fingerprint(rows: &[Value]) -> Option<[u8; 32]> {
    let mut hash = Sha256::new();
    for row in rows {
        if !editable(row) {
            return None;
        }
        let mut feed = |s: &str| {
            hash.update(s.len().to_le_bytes());
            hash.update(s.as_bytes());
        };
        feed(row["type"].as_str()?);
        if let Some(id) = row["id"].as_str() {
            feed(id);
        }
        if row["type"] == "code" {
            feed(row["text"].as_str().unwrap_or_default());
        } else if let Some(runs) = row["runs"].as_array() {
            for run in runs {
                feed(run["text"].as_str().unwrap_or_default());
            }
        }
        hash.update(usize::MAX.to_le_bytes());
    }
    Some(hash.finalize().into())
}

impl Selection {
    fn new(doc: &Doc) -> Option<Self> {
        let (anchor, caret) = (doc.anchor, doc.caret);
        if anchor == Pos::default() && caret == anchor {
            return None;
        }
        let rows = doc
            .body
            .get(anchor.row.min(caret.row)..=anchor.row.max(caret.row))?;
        Some(Self {
            anchor,
            caret,
            text: fingerprint(rows)?,
        })
    }

    fn restore(self, doc: &mut Doc) {
        let (a, c) = (self.anchor, self.caret);
        let rows = doc.body.get(a.row.min(c.row)..=a.row.max(c.row));
        if rows.and_then(fingerprint) == Some(self.text) {
            doc.select(a, c);
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct ScrollAnchor {
    row: usize,
    // Positive when the top of the block has passed the viewport edge.
    inside: f32,
    // Initial estimate for a mixed document, before attachments decode.
    absolute: f32,
    text: Option<[u8; 32]>,
}

impl ScrollAnchor {
    fn locate(&mut self, body: &[Value]) {
        self.row = self.row.min(body.len().saturating_sub(1));
        let Some(text) = self.text else { return };
        let matches = |block: &Value| fingerprint(std::slice::from_ref(block)) == Some(text);
        if body.get(self.row).is_some_and(matches) {
            return;
        }
        // Only scan after a peer edit. Prefer a unique relocated paragraph,
        // never guess between several identically named headings.
        let mut found = body.iter().enumerate().filter(|(_, block)| matches(block));
        if let Some((i, _)) = found.next()
            && found.next().is_none()
        {
            self.row = i;
        } else {
            self.inside = 0.;
        }
    }
}

impl Editor {
    pub(crate) fn jump_to_reading_block(
        &mut self,
        row: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if row >= self.doc.body.len() {
            return;
        }
        self.reveal_destination(row, None, w, cx);
        // Keep this block near the top even if an image above it is still
        // decoding. A caret alone cannot reveal an image or a drawing.
        self.reveal = false;
        self.restore_scroll = Some(ScrollAnchor {
            row,
            inside: -12.,
            absolute: 0.,
            text: None,
        });
    }

    fn current_scroll(&self) -> Option<ScrollAnchor> {
        let (row, inside, absolute) = if let Some(list) = &self.windowed.list {
            let at = list.logical_scroll_top();
            (
                at.item_ix,
                f32::from(at.offset_in_item) - padding(at.item_ix),
                0.,
            )
        } else {
            let absolute = -self.scroll.offset().y;
            if absolute <= px(0.) {
                return None;
            }
            let row = self.scroll.top_item();
            let block = self.scroll.bounds_for_item(row)?;
            (
                row,
                f32::from(self.scroll.bounds().top() + absolute - block.top()),
                f32::from(absolute),
            )
        };
        if row == 0 && inside <= -padding(row) {
            return None;
        }
        Some(ScrollAnchor {
            row,
            inside,
            absolute,
            text: None,
        })
    }

    pub(crate) fn remember_scroll(&mut self) {
        if !self.is_canvas() && self.restore_scroll.is_none() {
            self.restore_scroll = self.current_scroll();
        }
    }

    pub(crate) fn reading_position(&self) -> Option<ReadingPosition> {
        let canvas = self.canvas_position();
        let selection = Selection::new(&self.doc);
        let mut scroll = self.restore_scroll;
        if let Some(at) = &mut scroll
            && let Some(block) = self.doc.body.get(at.row)
        {
            at.text = fingerprint(std::slice::from_ref(block));
        }
        (canvas.is_some() || selection.is_some() || scroll.is_some()).then_some(ReadingPosition {
            selection,
            scroll,
            canvas,
        })
    }

    pub(crate) fn restore_reading_position(&mut self, mut position: ReadingPosition) {
        if let Some(camera) = position.canvas {
            self.restore_canvas_position(camera);
            return;
        }
        if let Some(selection) = position.selection {
            selection.restore(&mut self.doc);
        }
        if let Some(anchor) = &mut position.scroll {
            anchor.locate(&self.doc.body);
        }
        self.restore_scroll = position.scroll;
    }

    pub(super) fn begin_reading(&mut self) {
        // Explicit navigation to a task, tag, or edited caret always wins.
        if self.reveal {
            self.restore_scroll = None;
        }
        let Some(at) = self.restore_scroll else {
            return;
        };
        if let Some(state) = &self.windowed.list {
            state.scroll_to(ListOffset {
                item_ix: at.row,
                offset_in_item: px((at.inside + padding(at.row)).max(0.)),
            });
            self.restore_scroll = None;
        } else {
            self.scroll.set_offset(point(px(0.), px(-at.absolute)));
        }
    }

    pub(super) fn align_reading(&mut self, w: &mut Window) {
        let Some(at) = self.restore_scroll else {
            return;
        };
        let Some(block) = self.scroll.bounds_for_item(at.row) else {
            self.restore_scroll = None;
            return;
        };
        let inside = px(at.inside).min((block.size.height - px(1.)).max(px(0.)));
        let y = (self.scroll.bounds().top() - block.top() - inside)
            .clamp(-self.scroll.max_offset().y, px(0.));
        if (self.scroll.offset().y - y).abs() > px(0.5) {
            self.scroll.set_offset(point(px(0.), y));
            w.request_animation_frame();
        }
        // Recompute only on layout changes while media is arriving. Never
        // drive a continuous frame loop while waiting for the decoder.
        if self.loading_before(at.row) {
            self.restore_scroll = Some(ScrollAnchor {
                absolute: -f32::from(y),
                ..at
            });
        } else {
            self.restore_scroll = None;
        }
    }
}

fn padding(row: usize) -> f32 {
    if row == 0 { 20. } else { 0. }
}

#[cfg(feature = "screenshots")]
impl Editor {
    pub(crate) fn check_set_reading(&mut self, row: usize, selection: usize) {
        let start = Pos {
            row: selection,
            byte: "За".len(),
        };
        let end = Pos {
            row: selection + 1,
            byte: "Заметка".len(),
        };
        self.doc.select(end, start);
        if let Some(list) = &self.windowed.list {
            list.scroll_to(ListOffset {
                item_ix: row,
                offset_in_item: px(8.),
            });
        } else {
            let item = self.scroll.bounds_for_item(row).unwrap();
            let y = self.scroll.bounds().top() - item.top() - px(8.);
            self.scroll.set_offset(point(px(0.), y));
        }
    }

    pub(crate) fn check_reading(&self) -> (usize, i32, Pos, Pos) {
        assert!(!self.doc.can_undo(false) && !self.doc.can_undo(true));
        let (row, offset) = self
            .current_scroll()
            .map_or((0, -20), |s| (s.row, s.inside.round() as i32));
        (row, offset, self.doc.anchor, self.doc.caret)
    }
}

#[cfg(test)]
mod tests {
    use super::{Doc, Pos, ScrollAnchor, Selection, Value, fingerprint, json};
    fn line(text: &str) -> Value {
        json!({"type":"paragraph","runs":[{"text": text}]})
    }
    #[test]
    fn reversed_selection_checks_every_row_before_reusing_byte_offsets() {
        let mut doc = Doc::new(vec![line("Встреча"), line("из дома"), line("🦊 Дата")]);
        let a = Pos {
            row: 2,
            byte: "🦊".len(),
        };
        let c = Pos {
            row: 0,
            byte: "Вс".len(),
        };
        doc.select(a, c);
        let mut fresh = Doc::new(doc.body.clone());
        Selection::new(&doc).unwrap().restore(&mut fresh);
        assert_eq!((fresh.anchor, fresh.caret), (a, c));
        let mut changed = doc.body.clone();
        changed[1] = line("из офиса");
        for rows in [changed, vec![line("другая версия")]] {
            let mut fresh = Doc::new(rows);
            Selection::new(&doc).unwrap().restore(&mut fresh);
            assert_eq!(fresh.anchor, Pos::default());
            assert_eq!(fresh.caret, Pos::default());
        }
    }

    #[test]
    fn collapsed_code_caret_survives_unrelated_changes_without_copying_text() {
        let mut doc = Doc::new(vec![line("A"), json!({"type":"code","text":"Hello 👋"})]);
        let c = Pos {
            row: 1,
            byte: "Hello 👋".len(),
        };
        doc.select(c, c);
        let encoded = serde_json::to_string(&Selection::new(&doc).unwrap()).unwrap();
        assert!(!encoded.contains("Hello"));
        let mut changed = Doc::new(doc.body.clone());
        changed.body[0] = line("B");
        serde_json::from_str::<Selection>(&encoded)
            .unwrap()
            .restore(&mut changed);
        assert_eq!((changed.anchor, changed.caret), (c, c));
    }

    #[test]
    fn relocates_unique_reading_anchor_but_does_not_guess_between_duplicates() {
        let a = ScrollAnchor {
            row: 0,
            inside: 12.,
            absolute: 0.,
            text: fingerprint(&[line("Якорь")]),
        };
        let mut unique = a;
        unique.locate(&[line("Вставка"), line("Якорь")]);
        assert_eq!((unique.row, unique.inside), (1, 12.));
        let mut duplicate = a;
        duplicate.locate(&[line("Вставка"), line("Якорь"), line("Якорь")]);
        assert_eq!((duplicate.row, duplicate.inside), (0, 0.));
    }
}
