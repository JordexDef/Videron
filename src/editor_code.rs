//! Inline code blocks use the note's own selection, input handling and undo.
//! Lexing is presentation only. JSON formatting never reserializes values.
use crate::{
    draw::{DARK, Palette},
    editor::Editor,
    editor_doc::Pos,
    editor_widgets::plain::{CONFIRMATION, Outcome},
    session_panel::control,
};
use gpui::{prelude::*, *};
use serde_json::{Value, json, value::RawValue};
use unicode_segmentation::UnicodeSegmentation;

const LANGS: &[(&str, &str)] = &[
    ("auto", "Авто"),
    ("json", "JSON"),
    ("javascript", "JavaScript"),
    ("typescript", "TypeScript"),
    ("python", "Python"),
    ("powershell", "PowerShell"),
    ("go", "Go"),
    ("rust", "Rust"),
    ("html", "HTML"),
    ("css", "CSS"),
    ("shell", "Shell"),
    ("yaml", "YAML"),
    ("sql", "SQL"),
    ("plain", "Текст"),
];
fn language(s: &str) -> &'static str {
    match s.trim().to_ascii_lowercase().as_str() {
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "ts" | "tsx" => "typescript",
        "py" => "python",
        "ps1" | "pwsh" => "powershell",
        "golang" => "go",
        "rs" => "rust",
        "xml" | "svg" => "html",
        "sh" | "bash" | "zsh" => "shell",
        "yml" => "yaml",
        "txt" | "text" | "plaintext" => "plain",
        k => LANGS
            .iter()
            .find(|(id, _)| *id == k)
            .map_or("auto", |p| p.0),
    }
}
fn name(id: &str) -> &'static str {
    LANGS.iter().find(|(k, _)| *k == id).map_or("Авто", |p| p.1)
}
fn detect(s: &str) -> &'static str {
    let s = s[..s.floor_char_boundary(4096)].trim_start();
    if s.starts_with('[')
        || s.strip_prefix('{')
            .is_some_and(|tail| tail.trim_start().starts_with(['"', '}']) || tail.trim().is_empty())
    {
        return "json";
    }
    if s.starts_with('<') {
        return "html";
    }
    if s.starts_with("#!") {
        return if s.lines().next().unwrap().contains("python") {
            "python"
        } else {
            "shell"
        };
    }
    let first = s.lines().next().unwrap_or_default().to_ascii_lowercase();
    if [
        "select ",
        "with ",
        "create table ",
        "delete from ",
        "insert into ",
        "update ",
    ]
    .iter()
    .any(|k| first.starts_with(k))
    {
        return "sql";
    }
    for line in s.lines().map(str::trim) {
        if line.starts_with("def ")
            || line.starts_with("print(")
            || line.starts_with("from ") && line.contains(" import ")
        {
            return "python";
        }
        if line.starts_with("func ") || line.starts_with("package ") {
            return "go";
        }
        if line.starts_with("fn ")
            || line.starts_with("pub fn ")
            || line.starts_with("use ") && line.contains("::")
            || line.starts_with("let mut ")
            || line.contains("println!(")
        {
            return "rust";
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        if line.starts_with("interface ")
            || line.starts_with("type ")
            || line.starts_with("const ")
                && line.split('=').next().unwrap_or_default().contains(':')
        {
            return "typescript";
        }
        if line.starts_with("import ") && !line.contains(" from ") {
            return "python";
        }
        if [
            "let ",
            "const ",
            "var ",
            "function ",
            "async function ",
            "console.",
            "import ",
        ]
        .iter()
        .any(|k| line.starts_with(k))
        {
            return "javascript";
        }
        if ["$", "Get-", "Set-", "New-", "Write-", "Remove-", "Invoke-"]
            .iter()
            .any(|k| line.starts_with(k))
        {
            return "powershell";
        }
    }
    if s.contains('{') && s.contains(':') {
        "css"
    } else if s.starts_with("---") || first.contains(": ") || first.ends_with(':') {
        "yaml"
    } else {
        "plain"
    }
}

pub(super) fn pasted_code(text: &str, empty: bool) -> Option<Value> {
    let s = text.replace("\r\n", "\n").replace('\r', "\n");
    if let Some((head, body)) = s.split_once('\n') {
        let n = head
            .bytes()
            .take_while(|&b| b == head.as_bytes()[0] && matches!(b, 96 | 126))
            .count();
        let lang = head[n..].trim_end();
        if n >= 3
            && !lang.contains(char::is_whitespace)
            && let Some((body, tail)) = body.strip_suffix('\n').unwrap_or(body).rsplit_once('\n')
            && tail.trim_end() == &head[..n]
        {
            return Some(json!({"type":"code","language":language(lang),"text":body}));
        }
    }
    if empty
        && s.trim_start().starts_with(['[', '{'])
        && serde_json::from_str::<&RawValue>(&s).is_ok()
    {
        return Some(json!({"type":"code","language":"json","text":s}));
    }
    None
}

// Escape-aware UTF-8 byte length, even for an unterminated string being typed.
fn quoted(s: &str) -> usize {
    let quote = s.as_bytes()[0];
    let mut slash = false;
    for (i, b) in s.bytes().enumerate().skip(1) {
        if slash {
            slash = false
        } else if b == b'\\' {
            slash = true
        } else if b == quote {
            return i + 1;
        }
    }
    s.len()
}

// Only retain coordinates or a copy outcome. Neither transient feedback nor
// a delayed callback may retain code (especially in a private note).
pub(crate) enum Feedback {
    Json { line: usize, column: usize },
    Limit,
    CopyFailed(&'static str),
    Copied { row: usize, _timer: Task<()> },
}

#[derive(Debug, PartialEq, Eq)]
enum FormatError {
    Syntax(usize),
    Limit,
}

// The parser and document use UTF-8 bytes. The message counts the visible
// characters on the failing line, including a combined emoji as one column.
fn coordinates(s: &str, byte: usize) -> (usize, usize) {
    let before = &s[..byte];
    let line = before.as_bytes().iter().filter(|&&b| b == b'\n').count() + 1;
    let tail = before.rsplit_once('\n').map_or(before, |(_, tail)| tail);
    (line, tail.graphemes(true).count() + 1)
}

fn format_json(s: &str, pretty: bool) -> Result<String, FormatError> {
    // Preserve object key order, duplicate keys, escapes and exact numeric tokens.
    serde_json::from_str::<&RawValue>(s).map_err(|e| {
        if e.is_eof() {
            return FormatError::Syntax(s.len());
        }
        let line = s
            .split_inclusive('\n')
            .take(e.line().saturating_sub(1))
            .map(str::len)
            .sum::<usize>();
        FormatError::Syntax(
            s.floor_char_boundary((line + e.column().saturating_sub(1)).min(s.len())),
        )
    })?;
    let mut out = String::new();
    let mut depth = 0usize;
    let mut prev = 0;
    let mut rest = s;
    while !rest.is_empty() {
        rest = rest.trim_start();
        let Some(&b) = rest.as_bytes().first() else {
            break;
        };
        let close = matches!(b, b'}' | b']');
        if close {
            depth = depth.saturating_sub(1)
        }
        if pretty {
            let open = matches!(prev, b'{' | b'[');
            if prev == b',' || open != close {
                if out.len() > 8 * 1024 * 1024 {
                    return Err(FormatError::Limit);
                }
                out.push('\n');
                // Match the original editor without quadratic indentation growth.
                for _ in 0..depth.min(40) {
                    out.push_str("  ")
                }
            } else if prev == b':' {
                out.push(' ')
            }
        }
        let n = if b == b'"' { quoted(rest) } else { 1 };
        out.push_str(&rest[..n]);
        if matches!(b, b'{' | b'[') {
            depth += 1
        }
        prev = b;
        rest = &rest[n..];
    }
    Ok(out)
}

fn resolved(block: &Value) -> (&'static str, &'static str, &str) {
    let raw = language(block["language"].as_str().unwrap_or_default());
    let text = block["text"].as_str().unwrap_or_default();
    (raw, if raw == "auto" { detect(text) } else { raw }, text)
}

fn keyword(word: &str, sql: bool) -> bool {
    if sql {
        return matches!(
            word.to_ascii_lowercase().as_str(),
            "select"
                | "from"
                | "where"
                | "as"
                | "order"
                | "by"
                | "limit"
                | "group"
                | "inner"
                | "join"
                | "create"
                | "table"
                | "set"
                | "delete"
                | "update"
                | "into"
                | "values"
                | "insert"
                | "distinct"
                | "count"
                | "and"
                | "or"
                | "not"
                | "end"
                | "case"
                | "when"
                | "then"
                | "having"
                | "with"
        );
    }
    matches!(
        word,
        "if" | "else"
            | "for"
            | "while"
            | "switch"
            | "break"
            | "continue"
            | "case"
            | "return"
            | "match"
            | "mod"
            | "fn"
            | "pub"
            | "impl"
            | "struct"
            | "enum"
            | "let"
            | "mut"
            | "async"
            | "await"
            | "loop"
            | "use"
            | "self"
            | "in"
            | "const"
            | "var"
            | "try"
            | "catch"
            | "function"
            | "class"
            | "def"
            | "except"
            | "export"
            | "yield"
            | "import"
            | "from"
            | "as"
            | "package"
            | "func"
            | "type"
            | "interface"
            | "new"
            | "and"
            | "or"
            | "not"
            | "pass"
            | "throw"
            | "with"
            | "then"
            | "fi"
            | "do"
            | "done"
            | "go"
            | "range"
            | "defer"
    )
}

pub(super) fn code_runs(block: &Value, p: Palette) -> Vec<TextRun> {
    let (_, lang, s) = resolved(block);
    syntax_runs(lang, s, p)
}
pub(super) fn syntax_runs(lang: &str, mut s: &str, p: Palette) -> Vec<TextRun> {
    if lang == "plain" || s.len() > 256 * 1024 {
        return vec![];
    }
    let [key, string, number, word, comment] = if p.bg == DARK.bg {
        [0xaac6e6, 0xdfb998, 0xcfb1df, 0xc5b6f2, 0x95959e]
    } else {
        [0x225785, 0x7f4b23, 0x814b79, 0x5e4291, 0x656970]
    };
    let mut parts: Vec<TextRun> = vec![];
    let face = font(if cfg!(windows) {
        "Consolas"
    } else {
        "monospace"
    });
    let hash = matches!(lang, "shell" | "python" | "powershell" | "yaml");
    let mut previous = None;
    while !s.is_empty() {
        let c = s.as_bytes()[0];
        let (len, color) = if (hash && c == b'#')
            || (!hash && s.starts_with("//"))
            || (lang == "sql" && s.starts_with("--"))
        {
            (s.find('\n').unwrap_or(s.len()), comment)
        } else if s.starts_with("/*") {
            (s[2..].find("*/").map_or(s.len(), |i| i + 4), comment)
        } else if lang == "html" && s.starts_with('<') {
            (s.find('>').map_or(s.len(), |i| i + 1), key)
        } else if matches!(c, b'"' | b'\'' | 96) {
            let n = quoted(s);
            (
                n,
                if s[n..].trim_start().starts_with(':') {
                    key
                } else {
                    string
                },
            )
        } else if c.is_ascii_digit()
            || c == b'-' && s.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
        {
            (
                s.bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
                    .count(),
                number,
            )
        } else if c.is_ascii_alphabetic() || matches!(c, b'_' | b'$') {
            let n = s
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
                .count();
            let id = &s[..n];
            (
                n,
                if matches!(
                    id,
                    "true"
                        | "false"
                        | "null"
                        | "True"
                        | "False"
                        | "None"
                        | "nil"
                        | "NULL"
                        | "undefined"
                ) {
                    number
                } else if keyword(id, lang == "sql") {
                    word
                } else if s[n..].trim_start().starts_with(':') || c == b'$' {
                    key
                } else {
                    p.text
                },
            )
        } else {
            (s.chars().next().unwrap().len_utf8(), p.text)
        };
        if previous == Some(color) {
            parts.last_mut().unwrap().len += len
        } else {
            if parts.len() >= 16000 {
                return vec![];
            }
            parts.push(TextRun {
                len,
                font: face.clone(),
                color: rgb(color).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            });
            previous = Some(color);
        }
        s = &s[len..]
    }
    parts
}

fn code_control(id: &'static str, row: usize, p: Palette) -> crate::session_panel::Control {
    let button = control((id, row), p, false).h(px(26.));
    #[cfg(feature = "screenshots")]
    let button = crate::library_tools::tracked(button, format!("{id}-{row}"));
    button
}

impl Editor {
    pub(crate) fn code_alert(&self) -> Option<SharedString> {
        match self.code_feedback.as_ref()? {
            Feedback::Json { line, column } => Some(
                crate::tr_format(
                    "Ошибка JSON · строка {line}, столбец {column}",
                    &[("line", &line.to_string()), ("column", &column.to_string())],
                )
                .into(),
            ),
            Feedback::Limit => Some(crate::tr("JSON слишком большой для форматирования")),
            Feedback::CopyFailed(message) => Some(crate::tr(message)),
            Feedback::Copied { .. } => None,
        }
    }

    fn copy_code(&mut self, row: usize, cx: &mut Context<Self>) {
        if crate::session::pending(cx) {
            return;
        }
        let Some(text) = self
            .doc
            .body
            .get(row)
            .filter(|b| b["type"] == "code")
            .and_then(|b| b["text"].as_str())
        else {
            return;
        };
        self.code_menu = None;
        self.code_feedback = None;
        self.code_feedback = Some(match self.widgets.write_plain(text.to_owned(), cx) {
            Outcome::Failed => Feedback::CopyFailed("Не удалось скопировать"),
            #[cfg(not(windows))]
            Outcome::Unconfirmed => Feedback::CopyFailed("Копирование не подтверждено"),
            Outcome::Copied => {
                let delay = cx.background_executor().timer(CONFIRMATION);
                Feedback::Copied {
                    row,
                    _timer: cx.spawn(async move |owner, cx| {
                        delay.await;
                        let _ = owner.update(cx, |v, cx| {
                            v.code_feedback = None;
                            cx.notify();
                        });
                    }),
                }
            }
        });
        cx.notify();
    }

    pub(super) fn code_header(&self, row: usize, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal;
        let (raw, lang, text) = resolved(&self.doc.body[row]);
        let open = self.code_menu == Some(row);
        let copied = matches!(&self.code_feedback, Some(Feedback::Copied { row: index, .. }) if *index == row);
        let label = if raw == "auto" && lang != "plain" {
            crate::tr_format(
                "Авто · {language}  ⌄",
                &[("language", &crate::tr(name(lang)))],
            )
        } else {
            format!("{}  ⌄", crate::tr(name(raw)))
        };
        let narrow = self.content_width() < 470.;
        let show_json =
            lang == "json" || (raw == "auto" && text.trim_start().starts_with(['[', '{']));
        let controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(
                control(("code-lang", row), p, open)
                    .h(px(26.))
                    .child(label)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.code_menu = (!open).then_some(row);
                        cx.notify()
                    })),
            )
            .child(div().flex_1())
            .when(show_json, |d| {
                d.children([true, false].into_iter().map(|pretty| {
                    let title = match (pretty, narrow) {
                        (true, false) => "Форматировать",
                        (false, false) => "Сжать",
                        (true, true) => "{ … }",
                        _ => "{}",
                    };
                    code_control(if pretty { "code-format" } else { "code-min" }, row, p)
                        .child(crate::tr(title))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            let Some(block) = v.doc.body.get(row).filter(|b| b["type"] == "code")
                            else {
                                return;
                            };
                            let old = block["text"].as_str().unwrap_or_default();
                            match format_json(old, pretty) {
                                Ok(formatted) => {
                                    v.code_feedback = None;
                                    if formatted != old {
                                        let mut next = block.clone();
                                        next["text"] = formatted.into();
                                        v.doc.update(row, next);
                                    }
                                }
                                Err(FormatError::Syntax(byte)) => {
                                    let (line, column) = coordinates(old, byte);
                                    let at = Pos { row, byte };
                                    v.doc.select(at, at);
                                    v.code_feedback = Some(Feedback::Json { line, column });
                                }
                                Err(FormatError::Limit) => v.code_feedback = Some(Feedback::Limit),
                            }
                            v.code_menu = None;
                            v.focus.focus(w, cx);
                            v.changed(cx);
                        }))
                }))
            })
            .child(
                code_control("code-copy", row, p)
                    .role(accesskit::Role::Button)
                    .aria_label(crate::tr(if copied {
                        "Код скопирован"
                    } else {
                        "Копировать"
                    }))
                    .child(
                        div()
                            .when(copied, |d| d.invisible())
                            .child(crate::tr("Копировать")),
                    )
                    .relative()
                    .when(copied, |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(rgb(p.outline[2]))
                                .child("✓"),
                        )
                    })
                    .on_click(cx.listener(move |v, _, _, cx| v.copy_code(row, cx))),
            )
            .child(
                control(("code-continue", row), p, false)
                    .h(px(26.))
                    .child("↵")
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.doc.leave_code(row);
                        v.code_menu = None;
                        v.focus.focus(w, cx);
                        v.changed(cx);
                    })),
            );
        div()
            .id(("code-controls", row))
            .mb_1()
            .flex()
            .flex_col()
            .text_size(px(12.))
            .text_color(rgb(p.muted))
            .child(controls)
            .when(open, |d| {
                d.on_mouse_down_out(cx.listener(|v, _, _, cx| {
                    v.code_menu = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .py_1()
                        .gap_1()
                        .border_t_1()
                        .border_color(rgb(p.line))
                        .children(LANGS.iter().enumerate().map(|(i, &(id, label))| {
                            control(("code-language", i), p, id == raw)
                                .h(px(26.))
                                .child(if id == "auto" && raw == "auto" && lang != "plain" {
                                    format!("{} · {}", crate::tr(label), crate::tr(name(lang)))
                                        .into()
                                } else {
                                    crate::tr(label)
                                })
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if let Some(b) =
                                        v.doc.body.get(row).filter(|b| b["type"] == "code")
                                    {
                                        let mut next = b.clone();
                                        next["language"] = id.into();
                                        v.doc.update(row, next);
                                    }
                                    v.code_menu = None;
                                    v.focus.focus(w, cx);
                                    v.changed(cx);
                                }))
                        })),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{FormatError, code_runs, coordinates, detect, format_json, pasted_code};
    use crate::draw::{DARK, LIGHT};
    use serde_json::json;

    #[test]
    fn json_layout_preserves_numbers_escapes_and_duplicate_keys() {
        let raw = r#"{"id":90071992547409935000,"id":2.3100e-03,"x":[{},[],"A  B\"\\\u2122"]}"#;
        let pretty = format_json(raw, true).unwrap();
        assert!(pretty.contains("\n  \"id\": 90071992547409935000,"));
        assert_eq!(format_json(&pretty, false).unwrap(), raw);
        assert!(format_json("{\"日\":}", true).is_err());
    }
    #[test]
    fn json_deep_layout_caps_indentation_without_losing_tokens() {
        let raw = format!("{}[42]{}", "[".repeat(4096), "]".repeat(4096));
        let pretty = format_json(&raw, true).unwrap();
        assert_eq!(
            pretty
                .lines()
                .map(|line| line.len() - line.trim_start().len())
                .max(),
            Some(80)
        );
        assert_eq!(format_json(&pretty, false).unwrap(), raw);
    }
    #[test]
    fn json_error_points_to_the_cursor_after_unicode_and_at_eof() {
        for (text, at, expected) in [
            ("[\n  {\"👩‍💻\":\"да\",\"x\":}\n]", "}", (2, 17)),
            ("{\"日\":}", "}", (1, 6)),
            ("[\r\n  \"я\",\r\n  ]", "]", (3, 3)),
            ("{\"ключ\":\n", "", (2, 1)),
            ("[\"🏔️\"", "", (1, 5)),
        ] {
            let byte = if at.is_empty() {
                text.len()
            } else {
                text.find(at).unwrap()
            };
            for pretty in [false, true] {
                assert_eq!(
                    format_json(text, pretty),
                    Err(FormatError::Syntax(byte)),
                    "{text}"
                );
            }
            assert_eq!(coordinates(text, byte), expected, "{text}");
        }
    }

    #[test]
    fn auto_recognition_is_limited_to_fenced_code_or_complete_json() {
        assert_eq!(
            pasted_code("~~~py\r\nprint('Hi')\r\n~~~", false).unwrap()["language"],
            "python"
        );
        assert_eq!(pasted_code(" {\"a\":1}", true).unwrap()["language"], "json");
        assert!(pasted_code("{}", false).is_none());
        assert!(pasted_code("[oops]", true).is_none());
        for (text, expected) in [
            ("fn main(){println!(\"Привет\");}", "rust"),
            ("def f():", "python"),
            ("SELECT * FROM log", "sql"),
            ("func main(){}", "go"),
        ] {
            assert_eq!(detect(text), expected)
        }
    }
    #[test]
    fn fence_languages_survive_reload_and_only_auto_tracks_source_changes() {
        for (alias, expected) in [
            ("js", "javascript"),
            ("jsx", "javascript"),
            ("tsx", "typescript"),
            ("py", "python"),
            ("ps1", "powershell"),
            ("rs", "rust"),
            ("svg", "html"),
            ("bash", "shell"),
            ("yml", "yaml"),
        ] {
            let code = pasted_code(&format!("~~~{alias}\nsource\n~~~"), true).unwrap();
            let reloaded: serde_json::Value =
                serde_json::from_slice(&serde_json::to_vec(&code).unwrap()).unwrap();
            assert_eq!(super::resolved(&reloaded), (expected, expected, "source"));
        }
        let mut code = json!({"language":"auto","text":"fn main() {}"});
        assert_eq!(super::resolved(&code).1, "rust");
        code["text"] = "def main():".into();
        assert_eq!(super::resolved(&code).1, "python");
        code["language"] = "go".into();
        assert_eq!(super::resolved(&code).1, "go");
        for (text, empty) in [
            ("42", true),
            ("[", true),
            ("null", true),
            ("{}", false),
            ("[42]", false),
        ] {
            assert!(pasted_code(text, empty).is_none());
        }
    }

    #[test]
    fn json_layout_roundtrips_original_lexemes_through_the_workspace_file() {
        use videron_map::{save_layout::Layout, storage::Store};
        let raw = r#"{"id":9007199254740993,"id":2.3100e-03,"x":"\u0061"}"#;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("library.json");
        let project = json!({"version":3,"active":"a","spaces":{"a":{"areas":[],"notes":[{"id":"draft","body":[]}]}}});
        std::fs::write(&path, project.to_string()).unwrap();
        let mut file = Store::open(&path, None).unwrap();
        let mut block = pasted_code(raw, true).unwrap();
        block["text"] = format_json(raw, true).unwrap().into();
        file.store.edit_note("draft", "JSON", &[block]).unwrap();
        file.store.save(&Layout::capture(&file.file.maps)).unwrap();
        let reopened = Store::open(&path, None).unwrap();
        let block = &reopened.store.editor_note("draft").unwrap()["body"][0];
        let (raw_lang, detected, text) = super::resolved(block);
        assert_eq!((raw_lang, detected), ("json", "json"));
        assert_eq!(format_json(text, false).unwrap(), raw);
    }

    #[test]
    fn tokens_cover_utf8_bytes_including_incomplete_input_in_both_themes() {
        for p in [DARK, LIGHT] {
            for s in [
                "{\"имя\":\"Привет\", \"x\":true}",
                "fn a(){ /*水*/ let b=42; }",
                "print('hello 🎵",
                "select x -- имя\nfrom t",
            ] {
                let runs = code_runs(&json!({"text":s,"language":"auto"}), p);
                assert!(runs.len() > 1);
                let mut end = 0;
                for r in runs {
                    end += r.len;
                    assert!(r.len > 0 && s.is_char_boundary(end))
                }
                assert_eq!(end, s.len());
            }
        }
    }
}
