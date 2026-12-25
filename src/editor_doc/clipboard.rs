//! A clipboard fragment contains only selected prose. Never pass document JSON
//! to the system clipboard or deserialize arbitrary note blocks from it.
use super::*;
use html5gum::{DefaultEmitter, StartTag, Token, Tokenizer};
use std::fmt::Write;

const MAX_HTML: usize = 4 * 1024 * 1024;
const MAX_NODES: usize = 65_536;
const MAX_DEPTH: usize = 64;
const MAX_LINK: usize = 4096;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Fragment(Vec<Value>);

fn link(url: &str) -> bool {
    url.len() <= MAX_LINK
        && ["https://", "http://", "mailto:"]
            .iter()
            .any(|prefix| url.starts_with(prefix) && url.len() > prefix.len())
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn color(v: &str) -> Option<String> {
    let v = v.trim();
    if let Some(hex) = v.strip_prefix('#')
        && hex.bytes().all(|c| c.is_ascii_hexdigit())
    {
        if hex.len() == 6 {
            return Some(v.to_owned());
        }
        if hex.len() == 3 {
            return Some(format!(
                "#{}",
                hex.chars().flat_map(|c| [c, c]).collect::<String>()
            ));
        }
    }
    let mut nums = v
        .strip_prefix("rgb(")?
        .strip_suffix(')')?
        .split(',')
        .map(|s| s.trim().parse::<u8>().ok());
    let (a, b, c) = (nums.next()??, nums.next()??, nums.next()??);
    nums.next()
        .is_none()
        .then(|| format!("#{a:02x}{b:02x}{c:02x}"))
}

fn list_style(s: &str) -> bool {
    matches!(
        s,
        "bullet" | "decimal" | "parenthesis" | "task" | "task-choice"
    )
}

impl Fragment {
    pub(super) fn from_selection(body: &[Value], a: Pos, b: Pos) -> Self {
        Self(
            (a.row..=b.row)
                .map(|row| {
                    let src = &body[row];
                    let mut dst = json!({"type":kind(src)});
                    if depth(src) > 0 {
                        dst["indent"] = depth(src).into();
                    }
                    if list_style(list(src)) {
                        if let Some(state @ ("done" | "cancelled")) = src["taskState"].as_str() {
                            dst["taskState"] = state.into();
                        }
                        set_style(&mut dst, list(src));
                    }
                    let parts = slice(src, span(a, b, row))
                        .into_iter()
                        .map(|run| {
                            let mut out = json!({"text":raw(&run["text"])});
                            for key in ["bold", "italic", "underline"] {
                                if run[key] == true {
                                    out[key] = true.into();
                                }
                            }
                            if let Some(c) = color(raw(&run["color"])) {
                                out["color"] = c.into();
                            }
                            if link(raw(&run["href"])) {
                                out["href"] = run["href"].clone();
                            }
                            // Folder paths stay inside the app during drag-and-drop.
                            // Exposing them as HTML could disclose a local user name.
                            if run["folderPath"].is_string() {
                                out["folderPath"] = run["folderPath"].clone();
                            }
                            out
                        })
                        .collect();
                    with_runs(dst, parts)
                })
                .collect(),
        )
    }

    pub(super) fn into_rows(self) -> Vec<Value> {
        self.0
    }
    pub fn text(&self) -> String {
        self.0.iter().map(block_text).collect::<Vec<_>>().join("\n")
    }

    pub fn html(&self) -> Option<String> {
        let mut html = String::new();
        for row in &self.0 {
            let tag = match kind(row) {
                "heading" => "h1",
                "subheading" => "h2",
                "quote" => "blockquote",
                _ => "div",
            };
            write!(html, "<{tag} style=\"white-space:pre-wrap\"").ok()?;
            if !list(row).is_empty() {
                write!(html, " data-vd-list=\"{}\"", list(row)).ok()?;
                if let Some(state) = row["taskState"].as_str() {
                    write!(html, " data-vd-state=\"{state}\"").ok()?;
                }
            }
            if depth(row) > 0 {
                write!(html, " data-vd-indent=\"{}\"", depth(row)).ok()?;
            }
            html.push('>');
            for run in runs(row) {
                let url = run["href"].as_str();
                if let Some(url) = url {
                    html.push_str("<a href=\"");
                    escape(&mut html, url);
                    html.push_str("\">");
                }
                let styles = [("bold", "b"), ("italic", "i"), ("underline", "u")];
                for (key, t) in styles {
                    if run[key] == true {
                        write!(html, "<{t}>").ok()?;
                    }
                }
                if let Some(c) = run["color"].as_str() {
                    write!(html, "<span style=\"color:{c}\">").ok()?;
                }
                escape(&mut html, raw(&run["text"]));
                if run["color"].is_string() {
                    html.push_str("</span>");
                }
                for (key, t) in styles.into_iter().rev() {
                    if run[key] == true {
                        write!(html, "</{t}>").ok()?;
                    }
                }
                if url.is_some() {
                    html.push_str("</a>");
                }
                if html.len() > MAX_HTML {
                    return None;
                }
            }
            write!(html, "</{tag}>").ok()?;
        }
        (html.len() <= MAX_HTML).then_some(html)
    }
}

fn escape(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\0' => out.push(' '),
            _ => out.push(c),
        }
    }
}

fn attr<'a>(tag: &'a StartTag<()>, key: &str) -> Option<&'a str> {
    std::str::from_utf8(tag.attributes.get(key.as_bytes())?).ok()
}

struct Scope {
    name: String,
    marks: Value,
    base: Value,
    pre: bool,
    hidden: bool,
    list: &'static str,
    block: bool,
    start: usize,
}

impl Scope {
    fn root() -> Self {
        Self {
            name: String::new(),
            marks: json!({}),
            base: paragraph(),
            pre: false,
            hidden: false,
            list: "bullet",
            block: false,
            start: 0,
        }
    }

    fn child(&self, tag: &StartTag<()>, start: usize) -> Self {
        let name = String::from_utf8_lossy(&tag.name).into_owned();
        let block = matches!(
            name.as_str(),
            "p" | "div"
                | "blockquote"
                | "section"
                | "article"
                | "aside"
                | "address"
                | "figure"
                | "header"
                | "footer"
                | "main"
                | "nav"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "li"
                | "ol"
                | "ul"
                | "pre"
                | "table"
                | "tr"
                | "dl"
                | "dt"
                | "dd"
        );
        let mut next = Self {
            name,
            block,
            start,
            hidden: self.hidden,
            pre: self.pre,
            list: self.list,
            base: self.base.clone(),
            marks: self.marks.clone(),
        };
        let name = next.name.as_str();
        next.hidden |= matches!(
            name,
            "head"
                | "iframe"
                | "object"
                | "noscript"
                | "script"
                | "style"
                | "template"
                | "title"
                | "svg"
                | "textarea"
                | "select"
        ) || attr(tag, "hidden").is_some()
            || attr(tag, "aria-hidden") == Some("true");
        if next.hidden {
            return next;
        }
        if block {
            let mut base = paragraph();
            let style = match name {
                "h1" => "heading",
                "h2" | "h3" | "h4" | "h5" | "h6" => "subheading",
                "blockquote" => "quote",
                "li" => self.list,
                _ => attr(tag, "data-vd-list")
                    .filter(|v| list_style(v))
                    .unwrap_or("paragraph"),
            };
            if let Some(state @ ("cancelled" | "done")) = attr(tag, "data-vd-state") {
                base["taskState"] = state.into();
            }
            set_style(&mut base, style);
            if let Some(indent) = attr(tag, "data-vd-indent")
                .and_then(|v| v.parse::<u8>().ok())
                .filter(|v| (1..=8).contains(v))
            {
                base["indent"] = indent.into();
            }
            next.base = base;
        }

        let marks = &mut next.marks;
        match name {
            "ul" => next.list = "bullet",
            "ol" => next.list = "decimal",
            "b" | "strong" => marks["bold"] = true.into(),
            "i" | "em" => marks["italic"] = true.into(),
            "u" => marks["underline"] = true.into(),
            "pre" => next.pre = true,
            "a" => {
                if let Some(href) = attr(tag, "href").filter(|s| link(s)) {
                    marks["href"] = href.into();
                }
            }
            "font" => {
                if let Some(c) = attr(tag, "color").and_then(color) {
                    marks["color"] = c.into();
                }
            }
            _ => {}
        }
        // Only text styles are interpreted. No raw element, URI scheme,
        // JavaScript, linked stylesheet, image or font is ever loaded.
        if let Some(css) = attr(tag, "style") {
            for prop in css.split(';') {
                let Some((key, value)) = prop.split_once(':') else {
                    continue;
                };
                let value = value
                    .split('!')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                let v = value.as_str();
                match key.trim().to_ascii_lowercase().as_str() {
                    "display" if v == "none" => next.hidden = true,
                    "visibility" if matches!(v, "hidden" | "collapse") => next.hidden = true,
                    "font-weight" => apply_mark(
                        marks,
                        "bold",
                        &Value::Bool(
                            matches!(v, "bold" | "bolder")
                                || v.parse::<u16>().is_ok_and(|n| n >= 600),
                        ),
                    ),
                    "font-style" => apply_mark(
                        marks,
                        "italic",
                        &Value::Bool(matches!(v, "italic" | "oblique")),
                    ),
                    "text-decoration" | "text-decoration-line" => {
                        apply_mark(marks, "underline", &Value::Bool(v.contains("underline")))
                    }
                    "color" => {
                        if let Some(c) = color(v) {
                            marks["color"] = c.into();
                        }
                    }
                    "white-space" => next.pre = matches!(v, "pre" | "pre-wrap" | "break-spaces"),
                    _ => {}
                }
            }
        }
        next
    }
}

#[derive(Default)]
struct Lines {
    rows: Vec<Value>,
    parts: Vec<Value>,
    space: Option<Value>,
    br: bool,
    cost: usize,
}

impl Lines {
    fn emit(&mut self, mut run: Value, text: String, br: bool) -> Option<()> {
        self.cost += text.len() + raw(&run["href"]).len();
        if self.cost > MAX_HTML {
            return None;
        }
        run["text"] = text.into();
        self.parts.push(run);
        self.br = br;
        Some(())
    }

    fn push(&mut self, scope: &Scope, mut value: &str, br: bool) -> Option<()> {
        if value.is_empty() {
            return Some(());
        }
        // Keep a collapsed separator in its original style. Otherwise the
        // following hyperlink or emphasis also captures the space before it.
        if br {
            self.space = None;
        } else if self.space.is_some() {
            if !scope.pre {
                value = value.trim_ascii_start();
                if value.is_empty() {
                    return Some(());
                }
            }
            let previous = self.space.take()?;
            self.emit(previous, " ".into(), false)?;
        }
        let mut text = String::new();
        if scope.pre || br {
            text.push_str(value);
        } else {
            let mut space = false;
            for c in value.chars() {
                if c.is_ascii_whitespace() {
                    space = !text.is_empty() || (!self.parts.is_empty() && !self.br);
                } else {
                    if std::mem::take(&mut space) {
                        text.push(' ');
                    }
                    text.push(c);
                }
            }
            if space {
                self.space = Some(scope.marks.clone());
            }
        }
        if !text.is_empty() {
            self.emit(scope.marks.clone(), text, br)?;
        }
        Some(())
    }

    fn finish(&mut self, scope: &Scope, explicit: bool) {
        self.space = None;
        if self.parts.is_empty() && !explicit {
            return;
        }
        // One trailing BR is the browser's placeholder, or already supplies
        // the break at the end of the paragraph. Internal BRs remain soft.
        if std::mem::take(&mut self.br) {
            self.parts.pop();
        }
        self.rows.push(with_runs(
            scope.base.clone(),
            std::mem::take(&mut self.parts),
        ));
    }
}

impl Fragment {
    pub const MAX_HTML: usize = MAX_HTML;
    pub fn from_html(html: &str) -> Option<Self> {
        if html.is_empty() || html.len() > MAX_HTML {
            return None;
        }
        let mut emitter = DefaultEmitter::<()>::default();
        emitter.naively_switch_states(true);
        let mut stack = vec![Scope::root()];
        let mut lines = Lines::default();
        for (i, token) in Tokenizer::new_with_emitter(html, emitter).enumerate() {
            if i >= MAX_NODES {
                return None;
            }
            let current = stack.last()?;
            match token.ok()? {
                Token::String(text) if !current.hidden => {
                    lines.push(current, std::str::from_utf8(&text).ok()?, false)?
                }
                Token::StartTag(tag) => {
                    if stack.len() > MAX_DEPTH {
                        return None;
                    }
                    let mut child = current.child(&tag, lines.rows.len());
                    if !child.hidden {
                        if child.name == "br" {
                            lines.push(current, "\n", true)?;
                        }
                        if child.block {
                            lines.finish(current, false);
                            child.start = lines.rows.len();
                        }
                    }
                    if !matches!(
                        child.name.as_str(),
                        "area"
                            | "base"
                            | "br"
                            | "col"
                            | "embed"
                            | "hr"
                            | "img"
                            | "input"
                            | "link"
                            | "meta"
                            | "param"
                            | "source"
                            | "track"
                            | "wbr"
                    ) && !tag.self_closing
                    {
                        stack.push(child);
                    }
                }
                Token::EndTag(tag) => {
                    if let Some(idx) = stack.iter().rposition(|s| {
                        s.name.as_bytes() == tag.name.as_slice() && !s.name.is_empty()
                    }) {
                        for scope in stack.drain(idx..).rev() {
                            if scope.block && !scope.hidden {
                                let explicit = lines.rows.len() == scope.start
                                    && matches!(
                                        scope.name.as_str(),
                                        "p" | "li" | "div" | "pre" | "h1" | "h2" | "blockquote"
                                    );
                                lines.finish(&scope, explicit);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        lines.finish(stack.last()?, false);
        if lines.rows.is_empty() || (lines.rows.len() == 1 && runs(&lines.rows[0]).is_empty()) {
            return None;
        }
        Some(Self(lines.rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(row: usize, byte: usize) -> Pos {
        Pos { row, byte }
    }

    #[test]
    fn selected_runs_roundtrip_across_notes_and_cut_and_paste_have_independent_undo() {
        let mut a = Doc::new(vec![
            json!({"type":"heading","runs":[{"text":"omit"},{"text":"План <&> 🐈","bold":true,"color":"#9944aa","href":"https://example.test/?x=1&y=2"}]}),
            json!({"type":"paragraph","listStyle":"task-choice","indent":2,"taskState":"cancelled","runs":[{"text":"  a\nb","italic":true,"underline":true},{"text":"exclude"}]}),
        ]);
        a.select(p(1, 5), p(0, 4));
        let clip = a.fragment().unwrap();
        let html = clip.html().unwrap();
        assert!(
            !html.contains("omit") && !html.contains("exclude") && html.contains("&lt;&amp;&gt;")
        );
        assert_eq!(clip.text(), a.selected());
        let again = Fragment::from_html(&html).unwrap();
        assert_eq!(again, clip);
        a.paste_plain("");
        assert_eq!(a.plain(), "omitexclude");
        let mut b = Doc::new(vec![]);
        assert!(b.paste_fragment(again));
        assert_eq!(b.body, clip.0);
        assert_eq!(b.caret, p(1, 5));
        assert_eq!(a.plain(), "omitexclude");
        b.undo(false);
        assert_eq!(b.plain(), "");
        assert!(!b.can_undo(false));
        a.undo(false);
        assert_eq!(a.selected(), clip.text());
        b.undo(true);
        assert_eq!(b.body, clip.0);
    }

    #[test]
    fn selected_text_never_exports_credential_rows_or_local_paths_or_unknown_metadata() {
        let mut doc = Doc::new(vec![
            json!({"type":"paragraph","hidden":"private-1","runs":[{"text":"My folder","folderPath":"private-2","hidden":"private-3"}]}),
            json!({"type":"credentials","entries":[{"password":"private-4"}]}),
            json!({"type":"paragraph","runs":[{"text":"private-5"}]}),
        ]);
        doc.select(p(0, 0), p(2, 9));
        let clip = doc.fragment().unwrap();
        assert_eq!(clip.text(), "My folder");
        assert!(!clip.html().unwrap().contains("private-"));
        assert_eq!(clip.0[0]["runs"][0]["folderPath"], "private-2");
        assert!(clip.0[0].get("hidden").is_none());
        doc.select(p(1, 0), p(2, 2));
        assert!(doc.fragment().is_none());
        assert!(!doc.paste_fragment(clip));
        assert_eq!(doc.body[1]["entries"][0]["password"], "private-4");
    }

    #[test]
    fn nested_blocks_keep_one_boundary_each_and_explicit_empty_lines() {
        let html = r#"
            <div>
                <div><p><strong>A</strong>  <em>B</em></p></div>
                <p><br></p>
                <p>C<br/>D<br></p>
                <pre> E  F
    G</pre>
            </div>"#;
        let f = Fragment::from_html(html).unwrap();
        assert_eq!(f.text(), "A B\n\nC\nD\n E  F\n    G");
        assert_eq!(f.0.len(), 4);
        assert_eq!(
            f.0[0]["runs"],
            json!([{"text":"A","bold":true},{"text":" "},{"text":"B","italic":true}])
        );
    }

    #[test]
    fn html_is_a_whitelist_of_text_marks_no_active_or_hidden_content() {
        let html = r#"
        <head><title>hidden1</title></head><style>hidden2</style>
        <script>hidden3();</script><div hidden>hidden4</div>
        <template><b>hidden5</b></template><span style="display: none !important">hidden6</span>
        <input value="hidden7"><img src="https://hidden8.test">
        <p><a href="javascript:alert(1)" style="font-weight:700;color:rgb(10,20,30)" onclick="hidden9">a</a><a href="file:///private.txt">b</a><a href="https://a.test/x?a=1&amp;b=2">c</a></p>"#;
        let f = Fragment::from_html(html).unwrap();
        assert_eq!(f.text(), "abc");
        assert_eq!(
            f.0[0]["runs"],
            json!([
                {"text":"a","bold":true,"color":"#0a141e"},
                {"text":"b"},
                {"text":"c","href":"https://a.test/x?a=1&b=2"}
            ])
        );
        assert!(Fragment::from_html(&"<div>".repeat(70)).is_none());
        assert!(Fragment::from_html("<script>bad</script>").is_none());
    }

    #[test]
    fn collapsed_separator_keeps_its_own_style_between_inline_tags() {
        let f = Fragment::from_html("<p><strong>Альфа</strong>  <em> Beta</em></p>").unwrap();
        assert_eq!(f.text(), "Альфа Beta");
        assert_eq!(
            f.0[0]["runs"],
            json!([{"text":"Альфа","bold":true},{"text":" "},{"text":"Beta","italic":true}])
        );
        assert_eq!(Fragment::from_html(&f.html().unwrap()).unwrap(), f);
    }

    #[test]
    fn paste_into_a_completed_task_continues_the_list_without_repeating_the_check() {
        let old = vec![
            json!({"type":"paragraph","listStyle":"task","indent":1,"taskState":"done","runs":[{"text":"prefix / suffix","bold":true}]}),
        ];
        let mut d = Doc::new(old.clone());
        d.select(p(0, 7), p(0, 8));
        assert!(d.paste_fragment(Fragment::from_html("<div>a</div><div><i>b</i></div>").unwrap()));
        assert_eq!(d.plain(), "prefix a\nb suffix");
        assert_eq!(d.body[0]["taskState"], "done");
        assert_eq!(d.body[1]["listStyle"], "task");
        assert_eq!(d.body[1]["indent"], 1);
        assert!(d.body[1].get("taskState").is_none());
        assert_eq!(d.caret, p(1, 1));
        assert_eq!(d.body[1]["runs"][1]["bold"], true);
        d.undo(false);
        assert_eq!(d.body, old);
        assert_eq!(d.selected(), "/");
    }
}
