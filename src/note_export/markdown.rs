//! Emit Obsidian-readable content from persisted blocks. Use an allow-list
//! for text fields: plain-text previews and local folder paths can be stale.
use super::{Context, Result};
use crate::{
    legacy_note::private,
    legacy_table::{self, Table},
};
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

#[cfg(test)]
mod tests;

fn items(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

pub(crate) fn credentials(note: &Value) -> usize {
    // Don't walk arbitrary plugin metadata, large spreadsheet cells, or
    // individual entries in a credentials block.
    if note["type"] == "credentials" {
        return 1;
    }
    let nested: usize = ["body", "elements", "strokes"]
        .iter()
        .flat_map(|key| items(&note[*key]))
        .map(credentials)
        .sum();
    nested
        + note.get("board").map_or(0, credentials)
        + items(&note["runs"])
            .iter()
            .filter(|v| v["type"] == "credentials")
            .count()
}

fn valid_tag(tag: &str) -> bool {
    !tag.is_empty()
        && !tag.bytes().all(|b| b.is_ascii_digit())
        && tag
            .chars()
            .enumerate()
            .all(|(i, c)| c.is_alphanumeric() || c == '_' || (i > 0 && matches!(c, '/' | '-')))
}

fn quoted(value: &str) -> String {
    // JSON double-quoted strings are valid YAML scalars. YAML readers
    // can also treat NEL and the Unicode line separators as line breaks.
    serde_json::to_string(value)
        .expect("string")
        .replace('\u{85}', "\\u0085")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

// A literal "# title", "1. item" or "---" at the start of a line must
// remain prose, while #tags inside a paragraph stay discoverable.
fn line_marker(line: &str) -> Option<usize> {
    let rest = line.trim_start_matches([' ', '\t']);
    let offset = line.len() - rest.len();
    if offset > 3 {
        return None;
    }
    let token = rest.split_whitespace().next()?;
    if (token.len() <= 6 && token.bytes().all(|b| b == b'#'))
        || token.bytes().all(|b| matches!(b, b'-' | b'+' | b'='))
    {
        return Some(offset);
    }
    let digits = token.strip_suffix(['.', ')'])?;
    ((1..=9).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()))
        .then_some(offset + digits.len())
}

fn escaped(value: &str, inline: bool) -> String {
    let normalized;
    let value = if value.contains('\r') {
        normalized = value.replace("\r\n", "\n").replace('\r', "\n");
        &normalized
    } else {
        value
    };
    let mut result = String::with_capacity(value.len());
    for line in value.split_inclusive('\n') {
        let marker = line_marker(line);
        for (i, c) in line.char_indices() {
            if Some(i) == marker
                || matches!(
                    c,
                    '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '~' | '%' | '$'
                )
                || (inline && c == '#')
            {
                result.push('\\');
            }
            result.push(if c == '\0' { '\u{fffd}' } else { c });
        }
    }
    result
}

pub(super) fn label(value: &str) -> String {
    let mut compact = String::new();
    for token in value.split_whitespace() {
        if !compact.is_empty() {
            compact.push(' ');
        }
        compact.push_str(token);
    }
    escaped(&compact, true)
}

fn external(run: &Value) -> Option<String> {
    if !text(&run["folderPath"]).is_empty() {
        return None;
    }
    let href = run["href"].as_str()?;
    let (scheme, rest) = href.split_once(':')?;
    if href.chars().any(char::is_control) {
        return None;
    }
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" if rest.starts_with("//") => {}
        "mailto" if !rest.is_empty() => {}
        _ => return None,
    }
    let url = Url::parse(href).ok()?;
    Some(
        url.as_str()
            .replace(' ', "%20")
            .replace('<', "%3C")
            .replace('>', "%3E"),
    )
}

fn run_text(run: &Value) -> String {
    if private(run) {
        return String::new();
    }
    let mut value = escaped(text(&run["text"]), false);
    let shown = value.trim();
    if shown.is_empty() {
        return value;
    }
    let mark = match (run["bold"] == true, run["italic"] == true) {
        (true, true) => "***",
        (true, false) => "**",
        (false, true) => "*",
        _ => "",
    };
    if !mark.is_empty() {
        let start = value.len() - value.trim_start().len();
        value.insert_str(start + shown.len(), mark);
        value.insert_str(start, mark);
    }
    if let Some(href) = external(run) {
        return format!("[{}](<{href}>)", value.replace('\n', " "));
    }
    value
}

fn marker<'a>(block: &'a Value, levels: &mut Vec<(&'a str, usize)>) -> Option<String> {
    let style = text(&block["listStyle"]);
    if block["type"] != "paragraph"
        || private(block)
        || !matches!(
            style,
            "decimal" | "parenthesis" | "task" | "task-choice" | "bullet"
        )
    {
        levels.clear();
        return None;
    }
    let depth = block["indent"].as_u64().unwrap_or_default().min(8) as usize;
    levels.resize(depth + 1, ("", 0));
    let (prev, index) = levels[depth];
    let ordinal = if prev == style { index + 1 } else { 1 };
    levels[depth] = (style, ordinal);
    let prefix = match style {
        "decimal" => format!("{ordinal}."),
        "parenthesis" => format!("{ordinal})"),
        "bullet" => "-".into(),
        _ if block["taskState"] == "done" => "- [x]".into(),
        "task-choice" if block["taskState"] == "cancelled" => "- [-]".into(),
        _ => "- [ ]".into(),
    };
    Some(format!("{}{prefix} ", "    ".repeat(depth)))
}

fn elements(scene: &Value) -> &[Value] {
    if private(scene) {
        return &[];
    }
    if scene["type"] == "table" {
        return std::slice::from_ref(scene);
    }
    let board = scene.get("board").filter(|v| !v.is_null()).unwrap_or(scene);
    if private(board) {
        return &[];
    }
    board["elements"]
        .as_array()
        .or_else(|| board["strokes"].as_array())
        .map(Vec::as_slice)
        .unwrap_or_default()
}

struct Document<'a, 'b> {
    out: String,
    ctx: &'a mut Context<'b>,
}

impl Document<'_, '_> {
    fn check_size(&self, added: usize) -> Result<()> {
        self.ctx.limit(self.out.len().saturating_add(added))
    }

    fn push(&mut self, value: &str) -> Result<()> {
        self.check_size(value.len())?;
        self.out.push_str(value);
        Ok(())
    }

    fn plain(&mut self, value: &Value) -> Result<()> {
        let value = text(value);
        self.check_size(value.len())?;
        self.push(&escaped(value, false))
    }

    fn front_matter(&mut self, note: &Value, title: &str) -> Result<()> {
        self.push("---\ntitle: ")?;
        self.check_size(title.len())?;
        self.push(&quoted(title))?;
        let mut tags = HashSet::new();
        for entry in items(&note["tags"]) {
            self.ctx.check()?;
            let raw = text(entry);
            let tag = raw.strip_prefix('#').unwrap_or(raw);
            if valid_tag(tag) && tags.insert(tag) {
                if tags.len() == 1 {
                    self.push("\ntags:")?;
                }
                self.push("\n  - ")?;
                self.push(&quoted(tag))?;
            }
        }
        self.push("\n---")
    }

    fn fenced(&mut self, source: &str, language: &str) -> Result<()> {
        self.check_size(source.len())?;
        let mut n = 0;
        let mut extra = 0;
        let mut width = 3;
        for byte in source.bytes() {
            if byte == b'`' {
                n += 1;
                width = width.max(n + 1);
            } else {
                n = 0;
                if byte == 0 {
                    extra += 2;
                }
            }
        }
        self.check_size(source.len().saturating_add(2 * width + extra))?;
        let fence = "`".repeat(width);
        self.push(&fence)?;
        if !matches!(language, "auto" | "plain" | "text")
            && language
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_+#.-".contains(&c))
        {
            self.push(language)?;
        }
        self.push("\n")?;
        if extra != 0 {
            self.push(&source.replace('\0', "\u{fffd}"))?;
        } else {
            self.push(source)?;
        }
        if !source.ends_with('\n') {
            self.push("\n")?;
        }
        self.push(&fence)
    }

    fn prose(&mut self, block: &Value, prefix: Option<&str>) -> Result<()> {
        let continuation;
        let (start, next) = match (text(&block["type"]), prefix) {
            ("heading", _) => ("## ", " "),
            ("subheading", _) => ("### ", " "),
            ("quote", _) => ("> ", "\n> "),
            (_, Some(marker)) => {
                continuation = format!("\n{}", " ".repeat(marker.len()));
                (marker, continuation.as_str())
            }
            _ => ("", "\n"),
        };
        self.push(start)?;
        for run in items(&block["runs"]) {
            self.ctx.check()?;
            self.check_size(text(&run["text"]).len())?;
            let value = run_text(run);
            if next == "\n" || !value.contains('\n') {
                self.push(&value)?;
                continue;
            }
            for (i, line) in value.split('\n').enumerate() {
                if i > 0 {
                    self.push(next)?;
                }
                self.push(line)?;
            }
        }
        Ok(())
    }

    fn table(&mut self, raw: &Value, table: &Table) -> Result<()> {
        self.push(&label(&table.name))?;
        self.push("\n\n")?;
        let header = table.header_rows.contains(&0);
        // Keep literals verbatim (001 and 1,20 are significant). Index the
        // sparse cells once, avoiding up to 16 spelling probes per empty
        // cell on older sheets with absolute or lowercase addresses.
        let mut literals = vec![None; table.rows * table.cols];
        if let Some(cells) = raw["cells"].as_object() {
            for (addr, value) in cells {
                if let Some((r, c)) = legacy_table::coordinates(addr)
                    && r < table.rows
                    && c < table.cols
                {
                    literals[r * table.cols + c] = value.as_str().filter(|v| !v.starts_with('='));
                }
            }
        }
        for line in 0..table.rows + 2 - usize::from(header) {
            self.ctx.check()?;
            self.push(if line == 0 { "| " } else { "\n| " })?;
            for col in 0..table.cols {
                if col > 0 {
                    self.push(" | ")?;
                }
                if line == 1 {
                    self.push("---")?;
                } else if line == 0 && !header {
                    self.push(&legacy_table::column(col))?;
                } else {
                    let row = if line == 0 {
                        0
                    } else {
                        line - 2 + usize::from(header)
                    };
                    let value = literals[row * table.cols + col]
                        .unwrap_or_else(|| table.cell(row, col).text.as_str());
                    if !value.is_empty() {
                        self.check_size(value.len())?;
                        self.push(
                            &escaped(value, false)
                                .replace('|', "\\|")
                                .replace('\n', "<br>"),
                        )?;
                    }
                }
            }
            self.push(" |")?;
        }
        Ok(())
    }

    fn media(&mut self, item: &Value) -> Result<()> {
        let link = if item["type"] == "image" {
            self.ctx.image(item)?
        } else {
            self.ctx.attachment(item)?
        };
        self.push(&link)
    }

    fn scene(&mut self, objects: &[Value], sheets: &[Option<Table>]) -> Result<()> {
        let start = self.out.len();
        let mut omitted = false;
        for (i, item) in objects.iter().enumerate() {
            self.ctx.check()?;
            let before = self.out.len();
            if before > start {
                self.push("\n\n")?;
            }
            let at = self.out.len();
            match text(&item["type"]) {
                "credentials" => self.push(self.ctx.omitted_credentials)?,
                _ if private(item) => (),
                "image" | "attachment" => self.media(item)?,
                "table" => {
                    let sheet = sheets
                        .get(i)
                        .and_then(Option::as_ref)
                        .ok_or("Превышен лимит ячеек в таблицах заметки")?;
                    self.table(item, sheet)?;
                }
                "text" => {
                    // A canvas text frame can retain a cached text field even
                    // after its current body has changed or been cleared.
                    if let Some(body) = item.get("body").filter(|v| !v.is_null()) {
                        self.blocks(items(body))?;
                    } else {
                        self.plain(&item["text"])?;
                    }
                }
                _ => {
                    omitted = true;
                    self.plain(&item["label"])?;
                }
            }
            if self.out.len() == at {
                self.out.truncate(before);
            }
        }
        if omitted {
            self.ctx.omit_drawing();
        }
        Ok(())
    }

    fn blocks(&mut self, blocks: &[Value]) -> Result<()> {
        // Tables belonging to different drawing blocks in the same note can
        // reference each other. Preserve scene order and local name scoping.
        let mut boards = Vec::new();
        let mut element_count = 0usize;
        for block in blocks {
            if !private(block) && matches!(text(&block["type"]), "drawing" | "canvas" | "table") {
                self.ctx.check()?;
                let scene = elements(block);
                element_count += scene.len();
                if element_count > 120_000 || boards.len() >= 120_000 {
                    return Err("Слишком много объектов на холсте заметки");
                }
                boards.push(scene);
            }
        }
        let mut sheets = legacy_table::parse_boards(&boards).into_iter();
        let mut levels = Vec::new();
        for (i, block) in blocks.iter().enumerate() {
            self.ctx.check()?;
            let in_list = !levels.is_empty();
            let prefix = marker(block, &mut levels);
            if i > 0 {
                self.push(if in_list && prefix.is_some() {
                    "\n"
                } else {
                    "\n\n"
                })?;
            }
            match text(&block["type"]) {
                "credentials" => self.push(self.ctx.omitted_credentials)?,
                _ if private(block) => (),
                "image" | "attachment" => self.media(block)?,
                "drawing" | "canvas" | "table" => {
                    self.scene(elements(block), &sheets.next().unwrap_or_default())?
                }
                "code" => self.fenced(text(&block["text"]), text(&block["language"]))?,
                "divider" => self.push("---")?,
                "paragraph" | "heading" | "subheading" | "quote" | "" => {
                    self.prose(block, prefix.as_deref())?
                }
                _ => (),
            }
        }
        Ok(())
    }
}

pub(super) fn serialize(note: &Value, title: &str, ctx: &mut Context<'_>) -> Result<String> {
    ctx.check()?;
    if private(note) || note["locked"] == true {
        return Err("Зашифрованная заметка недоступна для экспорта");
    }
    let mut doc = Document {
        out: String::new(),
        ctx,
    };
    doc.front_matter(note, title)?;
    doc.push("\n\n")?;
    let body = items(&note["body"]);
    match text(&note["type"]) {
        "data" => doc.fenced(text(&note["dataText"]), text(&note["dataLanguage"]))?,
        "canvas" => doc.blocks(std::slice::from_ref(note))?,
        _ if !body.is_empty() => doc.blocks(body)?,
        _ if note.get("board").is_none() && (note["body"].is_null() || note["body"].is_array()) => {
            doc.plain(&note["plain"])?;
        }
        _ => (),
    }
    doc.out.truncate(doc.out.trim_end().len());
    Ok(doc.out)
}
