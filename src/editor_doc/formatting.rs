//! Inline marks, paragraph styles, lists and their keyboard shortcuts.
use super::*;

impl Doc {
    fn transform(&mut self, mut apply: impl FnMut(&mut Value, usize)) {
        let (a, b) = self.ordered();
        if !prose(&self.body[a.row]) {
            return;
        }
        let mut rows = self.body[a.row..=b.row].to_vec();
        for (i, row) in rows.iter_mut().enumerate() {
            apply(row, a.row + i);
        }
        self.splice(a.row..b.row + 1, rows, (self.anchor, self.caret), None);
    }

    /// Like the Go editor, a caret exactly past the last character of a link
    /// is outside that link. Adjacent runs can have different styles.
    pub fn run_at(&self, pos: Pos) -> Option<&Value> {
        let mut end = 0;
        let block = self.body.get(pos.row).filter(|b| prose(b))?;
        runs(block).iter().find(|run| {
            end += raw(&run["text"]).len();
            pos.byte < end
        })
    }

    // Toolbar queries must not clone the paragraph to inspect one mark.
    // At a collapsed caret the previous run supplies the typing style.
    // Continue a link only when it also covers the next character.
    fn inherited_marks(&self) -> impl Iterator<Item = (&String, &Value)> {
        let (start, end) = self.ordered();
        let mut boundary = false;
        let source = self.marks.as_ref().or_else(|| {
            let mut offset = 0;
            runs(&self.body[start.row]).iter().find(|run| {
                offset += raw(&run["text"]).len();
                boundary = start == end && start.byte > 0 && start.byte == offset;
                offset > start.byte || boundary
            })
        });
        source
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter(move |(key, value)| match key.as_str() {
                "text" => false,
                "href" | "folderPath" if boundary => self
                    .run_at(start)
                    .is_some_and(|next| &next[key.as_str()] == *value),
                _ => true,
            })
    }

    pub(super) fn inherited(&self) -> Value {
        Value::Object(
            self.inherited_marks()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        )
    }

    pub(crate) fn text_color(&self) -> Option<&str> {
        self.inherited_marks()
            .find(|(key, _)| *key == "color")?
            .1
            .as_str()
    }

    pub fn active(&self, key: &str) -> bool {
        let (a, b) = self.ordered();
        let marked = |value: &Value| value == true || !raw(value).is_empty();
        if a == b {
            return self
                .inherited_marks()
                .any(|(name, value)| name == key && marked(value));
        }
        let mut any = false;
        for row in a.row..=b.row {
            let range = span(a, b, row);
            let mut offset = 0;
            for run in runs(&self.body[row]) {
                let start = offset;
                offset += raw(&run["text"]).len();
                if start >= range.end {
                    break;
                }
                if range.start < offset {
                    if !marked(&run[key]) {
                        return false;
                    }
                    any = true;
                }
            }
        }
        any
    }
    pub fn toggle(&mut self, key: &str) {
        self.mark(key, Value::Bool(!self.active(key)))
    }
    pub fn mark(&mut self, key: &str, value: Value) {
        if !matches!(
            key,
            "bold" | "italic" | "underline" | "color" | "href" | "folderPath"
        ) {
            return;
        }
        let (a, b) = self.ordered();
        if !prose(&self.body[a.row]) {
            return;
        }
        if a == b {
            let mut marks = self.inherited();
            apply_mark(&mut marks, key, &value);
            self.marks = Some(marks);
            self.typing = None;
            return;
        }
        self.transform(|row, i| {
            let range = span(a, b, i);
            let mut result = slice(row, 0..range.start);
            let mut middle = slice(row, range.clone());
            for run in &mut middle {
                apply_mark(run, key, &value);
            }
            result.extend(middle);
            result.extend(slice(row, range.end..usize::MAX));
            *row = with_runs(row.take(), result);
        });
    }

    // A selection ending at the start of the next paragraph does not
    // include it. Preserve completed/cancelled tasks in a mixed range.
    pub fn toggle_checklist(&mut self) {
        let (a, b) = self.ordered();
        if self.quick || !prose(&self.body[a.row]) {
            return;
        }
        let end = if b.row > a.row && b.byte == 0 {
            b.row
        } else {
            b.row + 1
        };
        let task = |row: &Value| matches!(list(row), "task" | "task-choice");
        let mut rows = self.body[a.row..end].to_vec();
        let remove = rows.iter().all(task);
        for row in &mut rows {
            if remove {
                set_style(row, "paragraph");
            } else if !task(row) {
                set_style(row, "task");
            }
        }
        self.splice(a.row..end, rows, (self.anchor, self.caret), None);
    }

    pub fn style(&mut self, style: &str) {
        if self.quick
            || !matches!(
                style,
                "paragraph"
                    | "heading"
                    | "subheading"
                    | "quote"
                    | "bullet"
                    | "decimal"
                    | "parenthesis"
                    | "task"
                    | "task-choice"
            )
        {
            return;
        }
        if !prose(&self.body[self.caret.row]) {
            if kind(&self.body[self.caret.row]) != "code" {
                let mut block = paragraph();
                set_style(&mut block, style);
                self.insert(block);
            }
            return;
        }
        self.transform(|row, _| set_style(row, style))
    }
    pub fn indent(&mut self, out: bool) {
        let (a, b) = self.ordered();
        if self.quick || !prose(&self.body[a.row]) {
            return;
        }
        let end = if b.row > a.row && b.byte == 0 {
            b.row
        } else {
            b.row + 1
        };
        let mut rows = self.body[a.row..end].to_vec();
        // Keep the original ancestors while lifting a selection. Scanning
        // backwards separately for every sibling would be quadratic.
        let mut parents = [""; 9];
        if out
            && rows
                .iter()
                .any(|row| depth(row) > 0 && !list(row).is_empty())
        {
            let mut limit = parents.len();
            for before in self.body[..a.row].iter().rev() {
                if list(before).is_empty() {
                    break;
                }
                let d = depth(before);
                if d < limit {
                    parents[d] = list(before);
                    limit = d;
                    if d == 0 {
                        break;
                    }
                }
            }
        }
        for (row, original) in rows.iter_mut().zip(&self.body[a.row..end]) {
            let d = depth(original);
            let style = list(original);
            if out && !style.is_empty() {
                if d == 0 {
                    set_style(row, "paragraph");
                } else {
                    row["indent"] = (d - 1).into();
                    if !parents[d - 1].is_empty() {
                        set_style(row, parents[d - 1]);
                    }
                }
            } else if out && d > 0 {
                row["indent"] = (d - 1).into();
            } else if !out && d < 8 {
                row["indent"] = (d + 1).into();
            }
            if style.is_empty() {
                parents.fill("");
            } else {
                parents[d] = style;
                parents[d + 1..].fill("");
            }
        }
        self.splice(a.row..end, rows, (self.anchor, self.caret), None);
    }

    pub fn task(&mut self, row: usize, cancel: bool) {
        let Some(b) = self.body.get(row) else { return };
        if !matches!(list(b), "task" | "task-choice") || (cancel && list(b) != "task-choice") {
            return;
        }
        let mut next = b.clone();
        let state = if cancel { "cancelled" } else { "done" };
        if next["taskState"] == state {
            drop_field(&mut next, "taskState")
        } else {
            next["taskState"] = state.into()
        }
        self.splice(row..row + 1, vec![next], (self.anchor, self.caret), None)
    }

    pub fn markers(&self) -> Vec<String> {
        let mut levels = [("", 0usize); 9];
        self.body
            .iter()
            .map(|block| {
                let style = list(block);
                let d = depth(block);
                if style.is_empty() {
                    levels.fill(("", 0));
                    return String::new();
                }
                levels[d + 1..].fill(("", 0));
                let (prev, n) = levels[d];
                let number = if prev == style { n + 1 } else { 1 };
                levels[d] = (style, number);
                match style {
                    "bullet" => "•".into(),
                    "decimal" => format!("{number}."),
                    "parenthesis" => format!("{number})"),
                    "task" | "task-choice" => match block["taskState"].as_str() {
                        Some("done") => "☑",
                        Some("cancelled") if style == "task-choice" => "☒",
                        _ => "☐",
                    }
                    .into(),
                    _ => String::new(),
                }
            })
            .collect()
    }

    pub(super) fn automatic(&mut self) -> bool {
        let Pos { row, byte } = self.caret;
        if self.anchor != self.caret || kind(&self.body[row]) != "paragraph" || byte > 5 {
            return false;
        }
        let mut text = String::with_capacity(byte);
        append_range(&self.body[row], 0..byte, &mut text);
        let mut prefix = text.as_str();
        for marker in ["- ", "* ", "+ "] {
            if let Some(task) = prefix.strip_prefix(marker).filter(|s| s.starts_with('[')) {
                prefix = task;
                break;
            }
        }
        let (mut style, state) = match prefix {
            "-" | "*" | "+" => ("bullet", None),
            "1." => ("decimal", None),
            "1)" => ("parenthesis", None),
            "[]" | "[ ]" => ("task", None),
            "[x]" | "[X]" => ("task", Some("done")),
            "[-]" => ("task-choice", Some("cancelled")),
            _ => return false,
        };
        let block = &self.body[row];
        if style == "task" && list(block) == "task-choice" {
            style = "task-choice"
        }
        let mut next = with_runs(metadata(block, "runs"), slice(block, byte..usize::MAX));
        set_style(&mut next, style);
        drop_field(&mut next, "taskState");
        if let Some(state) = state {
            next["taskState"] = state.into()
        }
        let focus = Pos { row, byte: 0 };
        self.splice(row..row + 1, vec![next], (focus, focus), None);
        true
    }
}
