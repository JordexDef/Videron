//! Markdown equivalent of frontend/ai-note-export.js. Read only the fields
//! displayed by a supported block. Never serialize a note or an editor block.
use super::{Context, Result, Target};
use crate::legacy_note::private;
use serde_json::Value;
use std::sync::LazyLock;

mod scene;
#[cfg(test)]
mod tests;

const OMITTED: &str = "[Credentials omitted]";

fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

fn visible(v: &Value) -> bool {
    !private(v) && v["locked"] != true && v["isDeleted"] != true
}

fn link(run: &Value) -> Option<String> {
    let href = run["href"].as_str()?;
    if run.get("folderPath").is_some() || href.len() > 4096 || href.chars().any(char::is_control) {
        return None;
    }
    let url = url::Url::parse(href).ok()?;
    let (scheme, rest) = href.split_once(':')?;
    if !scheme.eq_ignore_ascii_case(url.scheme())
        || !url.username().is_empty()
        || url.password().is_some()
        || !match url.scheme() {
            "http" | "https" => rest.starts_with("//"),
            "mailto" => !rest.is_empty(),
            _ => false,
        }
    {
        return None;
    }
    Some(
        href.replace(' ', "%20")
            .replace('<', "%3C")
            .replace('>', "%3E"),
    )
}

fn marker<'a>(block: &'a Value, levels: &mut Vec<(&'a str, usize)>) -> Option<String> {
    let style = text(&block["listStyle"]);
    if block["type"] != "paragraph"
        || !visible(block)
        || !matches!(
            style,
            "decimal" | "parenthesis" | "bullet" | "task" | "task-choice"
        )
    {
        levels.clear();
        return None;
    }
    let depth = block["indent"].as_u64().unwrap_or(0).min(8) as usize;
    levels.resize(depth + 1, ("", 0));
    let (previous, index) = levels[depth];
    let n = if previous == style { index + 1 } else { 1 };
    levels[depth] = (style, n);
    let mark = match style {
        "decimal" => format!("{n}."),
        "parenthesis" => format!("{n})"),
        "bullet" => "-".into(),
        _ if block["taskState"] == "done" => "- [x]".into(),
        "task-choice" if block["taskState"] == "cancelled" => "- [-] (cancelled)".into(),
        _ => "- [ ]".into(),
    };
    Some(format!("{}{mark} ", "  ".repeat(depth)))
}

struct Document<'a, 'b> {
    ctx: &'a mut Context<'b>,
    out: String,
}

impl Document<'_, '_> {
    fn push(&mut self, s: &str) -> Result<()> {
        self.ctx.limit(self.out.len().saturating_add(s.len()))?;
        self.out.push_str(s);
        Ok(())
    }

    fn fenced(&mut self, source: &str, language: &str) -> Result<()> {
        self.ctx.limit(self.out.len() + source.len())?;
        let (mut width, mut n) = (3, 0);
        for chunk in source.as_bytes().chunks(1 << 16) {
            self.ctx.check()?;
            // Most CSV, TSV and source chunks contain no fence at all.
            if !chunk.contains(&b'`') {
                n = 0;
                continue;
            }
            for byte in chunk {
                if *byte == b'`' {
                    n += 1;
                    width = width.max(n + 1);
                } else {
                    n = 0;
                }
            }
        }
        let language = if language != "auto"
            && language
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_+#.-".contains(&c))
        {
            language
        } else {
            ""
        };
        let added = source.len() + width * 2 + language.len() + 2;
        self.ctx.limit(self.out.len() + added)?;
        self.out.reserve(added);
        let fence = "`".repeat(width);
        self.push(&fence)?;
        self.push(language)?;
        self.push("\n")?;
        self.push(source)?;
        self.push("\n")?;
        self.push(&fence)
    }

    fn run(&mut self, run: &Value, quote: bool) -> Result<()> {
        static COLOR: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(r"(?i)^(?:#[0-9a-f]{3,8}|rgba?\([0-9.,% ]+\))$").unwrap()
        });
        if run["type"] == "credentials" {
            return self.push(OMITTED);
        }
        if !visible(run) || run.get("type").is_some_and(|kind| kind != "text") {
            return Ok(());
        }
        let Some(value) = run["text"].as_str() else {
            return Ok(());
        };
        if run["folderPath"]
            .as_str()
            .is_some_and(|path| !path.is_empty() && value.contains(path))
        {
            return Ok(());
        }
        let link = if self.ctx.target == Target::Agent {
            None
        } else {
            link(run)
        };
        let color = run["color"].as_str().filter(|s| COLOR.is_match(s));
        let mark = match (run["bold"] == true, run["italic"] == true) {
            (true, true) => "***",
            (true, false) => "**",
            (false, true) => "*",
            _ => "",
        };
        if link.is_some() {
            self.push("[")?;
        }
        if let Some(color) = color {
            self.push("<span style=\"color:")?;
            self.push(color)?;
            self.push("\">")?;
        }
        if run["underline"] == true {
            self.push("<u>")?;
        }
        self.push(mark)?;
        if quote {
            for line in value.split_inclusive('\n') {
                self.push(line)?;
                if line.ends_with('\n') {
                    self.push("> ")?;
                }
            }
        } else {
            self.push(value)?;
        }
        self.push(mark)?;
        if run["underline"] == true {
            self.push("</u>")?;
        }
        if color.is_some() {
            self.push("</span>")?;
        }
        if let Some(link) = link {
            self.push("](<")?;
            self.push(&link)?;
            self.push(">)")?;
        }
        Ok(())
    }

    fn blocks(&mut self, blocks: &[Value], in_frame: bool) -> Result<()> {
        // Rich text frames support prose, dividers, code and images only.
        // They cannot introduce recursive scenes or their own workbooks.
        let mut sheets = if in_frame {
            Vec::new()
        } else {
            scene::sheets(blocks, self.ctx)?
        }
        .into_iter();
        let mut levels = Vec::new();
        for (i, block) in blocks.iter().enumerate() {
            self.ctx.check()?;
            let prev_list = !levels.is_empty();
            let marker = marker(block, &mut levels);
            if i > 0 {
                self.push(if prev_list && marker.is_some() {
                    "\n"
                } else {
                    "\n\n"
                })?;
            }
            match text(&block["type"]) {
                "credentials" => self.push(OMITTED)?,
                _ if !visible(block) => (),
                "attachment" if self.ctx.target == Target::Agent => {
                    self.push("[Attachment omitted]")?
                }
                "attachment" if !in_frame => {
                    let name = text(&block["name"])
                        .rsplit(['/', '\\'])
                        .next()
                        .unwrap_or("");
                    self.ctx.limit(name.len())?;
                    let clean: String = name
                        .chars()
                        .filter(|c| {
                            !c.is_control()
                                && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                        })
                        .collect();
                    let name = clean.trim();
                    self.push("Attachment: ")?;
                    self.push(if name.is_empty() { "attachment" } else { name })?;
                }
                "drawing" | "canvas" | "table" if !in_frame => self.scene(block, &mut sheets)?,
                "image" => {
                    let label = self.ctx.image(block)?;
                    self.push(&label)?;
                }
                "code" => self.fenced(text(&block["text"]), text(&block["language"]))?,
                "divider" => self.push("---")?,
                kind @ ("paragraph" | "heading" | "subheading" | "quote") => {
                    self.push(match kind {
                        "heading" => "## ",
                        "subheading" => "### ",
                        "quote" => "> ",
                        _ => marker.as_deref().unwrap_or_default(),
                    })?;
                    for run in items(&block["runs"]) {
                        self.ctx.check()?;
                        self.run(run, kind == "quote")?;
                    }
                }
                _ => (),
            }
        }
        Ok(())
    }
}

pub(super) fn serialize(note: &Value, ctx: &mut Context<'_>) -> Result<String> {
    ctx.check()?;
    if !note.is_object() || !visible(note) {
        return Err("Сначала разблокируйте заметку");
    }
    let mut doc = Document {
        ctx,
        out: String::new(),
    };
    doc.push("# ")?;
    let title = text(&note["title"]);
    doc.push(if title.is_empty() { "Untitled" } else { title })?;
    doc.push("\n\n")?;
    match note.get("type") {
        Some(kind) if kind == "data" => {
            let language = text(&note["dataLanguage"]);
            if matches!(language, "csv" | "tsv") {
                doc.push(if note["dataHasHeader"] == false {
                    "No header row.\n\n"
                } else {
                    "First row contains column names.\n\n"
                })?;
            }
            doc.fenced(text(&note["dataText"]), language)?;
        }
        Some(kind) if kind == "canvas" => doc.blocks(std::slice::from_ref(note), false)?,
        kind if kind.is_none_or(|k| k == "text" || k == "quick") => {
            let body = items(&note["body"]);
            if !body.is_empty() {
                doc.blocks(body, false)?;
            } else if note.get("body").is_none_or(Value::is_array) && note.get("board").is_none() {
                doc.push(text(&note["plain"]))?;
            }
        }
        _ => return Err("Этот тип заметки не поддерживается"),
    }
    if doc.ctx.image_count > 0 {
        doc.push("\n\nRaster pixels are omitted from this text. Rich paste can include the numbered images.")?;
    }
    doc.ctx.check()?;
    Ok(doc.out)
}
