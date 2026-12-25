//! Edit links and local folder references without dropping run styles.
use super::*;

impl Doc {
    pub fn link(&mut self, address: &str, label: &str) {
        self.set_link("href", address, label)
    }

    pub fn folder_link(&mut self, path: &str, label: &str) {
        self.set_link("folderPath", path, label)
    }

    /// The dialog edits the full link under a collapsed caret, even when
    /// adjacent runs have different styles. Merely opening it keeps selection,
    /// caret and history untouched. Do not copy multi-paragraph selections.
    pub fn link_fields(&self) -> (&str, String) {
        let (a, b) = self.ordered();
        if a.row != b.row {
            return ("", String::new());
        }
        let address = self
            .run_at(a)
            .and_then(|run| run.get("folderPath").unwrap_or(&run["href"]).as_str())
            .unwrap_or_default();
        let caption = if a == b {
            self.existing_link(a)
                .map(|(start, end)| {
                    let mut label = String::with_capacity(end.byte - start.byte);
                    append_range(&self.body[a.row], start.byte..end.byte, &mut label);
                    label
                })
                .unwrap_or_default()
        } else {
            self.selected()
        };
        (address, caption)
    }

    fn existing_link(&self, p: Pos) -> Option<Selection> {
        let run = self.run_at(p)?;
        let key = ["folderPath", "href"]
            .into_iter()
            .find(|key| !raw(&run[*key]).is_empty())?;
        let (mut start, mut end) = (0, 0);
        for part in runs(&self.body[p.row]) {
            if part[key] != run[key] {
                if end > p.byte {
                    break;
                }
                start = end + raw(&part["text"]).len();
            }
            end += raw(&part["text"]).len();
        }
        Some((
            Pos {
                row: p.row,
                byte: start,
            },
            Pos {
                row: p.row,
                byte: end,
            },
        ))
    }

    fn set_link(&mut self, key: &str, address: &str, label: &str) {
        let (mut a, mut b) = self.ordered();
        if !prose(&self.body[a.row]) {
            return;
        }
        if a == b
            && let Some(range) = self.existing_link(a)
        {
            (a, b) = range;
            self.select(a, b);
        }
        if a.row != b.row
            || address.is_empty()
            || (a != b && (label.is_empty() || label == self.selected()))
        {
            self.mark(key, Value::from(address));
            if a.row == b.row {
                self.select(b, b)
            }
            return;
        }
        let value = if !label.is_empty() {
            label
        } else if key == "folderPath" {
            address
                .trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\'])
                .next()
                .filter(|s| !s.is_empty() && !s.ends_with(':'))
                .unwrap_or(address)
        } else {
            address
        };
        let mut marks = self.inherited();
        apply_mark(&mut marks, key, &Value::from(address));
        self.write(a, b, value, None, false, marks);
    }
}
