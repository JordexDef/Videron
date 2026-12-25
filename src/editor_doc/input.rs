//! Plain typing, IME composition, line breaks and grapheme-aware deletion.
use super::*;
use std::borrow::Cow;
use unicode_segmentation::UnicodeSegmentation;

impl Doc {
    pub fn replace(&mut self, text: &str) {
        if !self.quick && text == " " && self.automatic() {
            return;
        }
        self.replace_literal(text)
    }

    pub fn paste_plain(&mut self, text: &str) {
        let (a, b) = self.ordered();
        let text = normalize_newlines(text);
        self.write(a, b, &text, None, false, self.inherited())
    }

    // An IME may change its marked run repeatedly, even after long pauses.
    // The first inverse already holds the original block(s) and selection.
    // Reuse it only while the same single output row is being replaced.
    pub fn replace_composition(&mut self, text: &str, continuing: bool) {
        let (a, b) = self.ordered();
        let same = continuing
            && a.row == b.row
            && !text.contains(['\r', '\n'])
            && self.past.last().is_some_and(|step| {
                step.pair.is_none()
                    && matches!(step.changes.as_slice(),
                        [Change::Replace {at, len:1, ..}] if *at == a.row)
            });
        if same {
            self.write(
                a,
                b,
                text,
                Some(Typing::ContinueComposition),
                false,
                self.inherited(),
            );
        } else {
            self.paste_plain(text);
        }
    }

    pub fn replace_literal(&mut self, text: &str) {
        let (a, b) = self.ordered();
        let text = normalize_newlines(text);
        let typing = (a == b && text != "\n" && text.graphemes(true).take(2).count() == 1)
            .then_some(Typing::Insert);
        self.write(a, b, &text, typing, false, self.inherited())
    }

    pub fn leave_code(&mut self, row: usize) {
        if self.body.get(row + 1).is_some_and(prose) {
            let next = Pos {
                row: row + 1,
                byte: 0,
            };
            self.select(next, next);
        } else {
            self.insert_paragraph(row + 1);
        }
    }
    pub fn indent_code(&mut self, out: bool) {
        let (a, b) = self.ordered();
        if a == b && !out {
            self.replace_literal("\t");
            return;
        }
        let row = a.row;
        let s = self.text(row);
        let start = s[..a.byte].rfind('\n').map_or(0, |i| i + 1);
        let mut next = String::with_capacity(s.len());
        let mut first = a.byte;
        let mut last = b.byte;
        let mut offset = 0;
        for line in s.split_inclusive('\n') {
            if offset >= start && (offset < b.byte || offset == start) {
                let remove = if !out {
                    0
                } else if line.starts_with('\t') {
                    1
                } else {
                    line.bytes().take(4).take_while(|b| *b == b' ').count()
                };
                if !out {
                    next.push('\t');
                }
                let adjust = |changed: usize, base: usize| {
                    if base < offset {
                        changed
                    } else {
                        changed + usize::from(!out) - remove.min(base - offset)
                    }
                };
                first = adjust(first, a.byte);
                last = adjust(last, b.byte);
                next.push_str(&line[remove..]);
            } else {
                next.push_str(line);
            }
            offset += line.len();
        }
        let mut block = metadata(&self.body[row], "text");
        block["text"] = next.into();
        let focus = (Pos { row, byte: first }, Pos { row, byte: last });
        self.splice(
            row..row + 1,
            vec![block],
            if self.anchor > self.caret {
                (focus.1, focus.0)
            } else {
                focus
            },
            None,
        );
    }

    pub fn soft_break(&mut self) {
        let (a, b) = self.ordered();
        self.write(a, b, "\n", None, true, self.inherited())
    }
    pub(super) fn write(
        &mut self,
        a: Pos,
        b: Pos,
        text: &str,
        typing: Option<Typing>,
        soft: bool,
        marks: Value,
    ) {
        if self.quick_empty() {
            return;
        }
        let block = &self.body[a.row];
        if kind(block) == "code" {
            let mut next = metadata(block, "text");
            let mut value = self.text(a.row);
            value.replace_range(a.byte..b.byte, text);
            next["text"] = value.into();
            let focus = Pos {
                row: a.row,
                byte: a.byte + text.len(),
            };
            self.splice(a.row..a.row + 1, vec![next], (focus, focus), typing);
            return;
        }
        if !prose(block) {
            if text.is_empty() {
                return;
            }
            let lines = text
                .split('\n')
                .map(|line| with_runs(paragraph(), line_runs(line, &marks)))
                .collect::<Vec<_>>();
            let focus = Pos {
                row: a.row + lines.len(),
                byte: block_len(lines.last().unwrap()),
            };
            self.splice(a.row + 1..a.row + 1, lines, (focus, focus), None);
            return;
        }
        let (mut rows, focus) = if !self.quick && !soft && text.contains('\n') {
            let fragment = text
                .split('\n')
                .enumerate()
                .map(|(i, line)| {
                    let base = if i == 0 {
                        metadata(block, "runs")
                    } else {
                        continued(block)
                    };
                    with_runs(base, line_runs(line, &marks))
                })
                .collect();
            self.join(a, b, fragment)
        } else {
            let mut parts = slice(block, 0..a.byte);
            parts.extend(line_runs(text, &marks));
            parts.extend(slice(&self.body[b.row], b.byte..usize::MAX));
            let next = with_runs(metadata(block, "runs"), parts);
            (
                vec![next],
                Pos {
                    row: a.row,
                    byte: a.byte + text.len(),
                },
            )
        };
        // At the beginning of a completed task a bare line break moves its state
        // with the original text to the next line.
        if a == b
            && a.byte == 0
            && rows.len() == 2
            && matches!(list(block), "task" | "task-choice")
            && text == "\n"
        {
            drop_field(&mut rows[0], "taskState");
            if let Some(state) = block.get("taskState") {
                rows[1]["taskState"] = state.clone()
            }
        }
        self.splice(a.row..b.row + 1, rows, (focus, focus), typing)
    }

    pub fn enter(&mut self) {
        if self.quick {
            return self.soft_break();
        }
        let (a, b) = self.ordered();
        let row = a.row;
        let block = &self.body[row];
        if a == b && !list(block).is_empty() && self.text(row).is_empty() {
            self.indent(true);
            return;
        }
        if a == b
            && kind(block) == "paragraph"
            && list(block).is_empty()
            && a.byte == 3
            && self.text(row) == "---"
        {
            self.insert_at(a, Pos { row, byte: 3 }, json!({"type":"divider"}), true);
            return;
        }
        if prose(block) || kind(block) == "code" {
            self.replace("\n");
        } else {
            self.leave_code(row);
        }
    }

    pub fn delete(&mut self, backward: bool) {
        let (a, b) = self.ordered();
        let row = a.row;
        let block = &self.body[row];
        if !prose(block) && kind(block) != "code" {
            self.remove(row);
            return;
        }
        if a != b {
            self.replace("");
            return;
        }
        if backward && a.byte == 0 && !list(block).is_empty() {
            self.indent(true);
            return;
        }
        let text = self.text(row);
        if backward && a.byte > 0 {
            let byte = text[..a.byte]
                .grapheme_indices(true)
                .next_back()
                .map(|x| x.0)
                .unwrap_or_default();
            self.write(
                Pos { row, byte },
                a,
                "",
                Some(Typing::Backspace),
                false,
                json!({}),
            );
        } else if !backward && a.byte < text.len() {
            let byte = a.byte + text[a.byte..].graphemes(true).next().unwrap().len();
            self.write(
                a,
                Pos { row, byte },
                "",
                Some(Typing::Delete),
                false,
                json!({}),
            );
        } else if !self.quick
            && prose(block)
            && ((backward && row > 0) || (!backward && row + 1 < self.body.len()))
        {
            let left = if backward { row - 1 } else { row };
            let other = if backward { left } else { left + 1 };
            if kind(&self.body[other]) == "divider" {
                let focus = Pos {
                    row: left,
                    byte: a.byte,
                };
                self.splice(other..other + 1, vec![], (focus, focus), None);
            } else if prose(&self.body[other]) {
                let start = Pos {
                    row: left,
                    byte: block_len(&self.body[left]),
                };
                self.write(
                    start,
                    Pos {
                        row: left + 1,
                        byte: 0,
                    },
                    "",
                    None,
                    false,
                    json!({}),
                );
            } else {
                let p = Pos {
                    row: other,
                    byte: 0,
                };
                self.select(p, p);
            }
        }
    }
}
fn line_runs(text: &str, marks: &Value) -> Vec<Value> {
    if text.is_empty() {
        return vec![];
    }
    let mut run = marks.clone();
    run["text"] = text.into();
    vec![run]
}

/// The normal typing path and LF-only paste can borrow the input.
fn normalize_newlines(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}
