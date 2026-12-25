use super::{Result, Scope, drawing, file_title, inline};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::collections::HashSet;

#[derive(Default)]
struct Front {
    title: Option<String>,
    tags: Vec<String>,
    other: String,
}

fn yaml_atom(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2 {
        if s.starts_with('"') && s.ends_with('"') {
            return serde_json::from_str::<String>(s)
                .unwrap_or_else(|_| s[1..s.len() - 1].to_owned());
        }
        if s.starts_with('\'') && s.ends_with('\'') {
            return s[1..s.len() - 1].replace("''", "'");
        }
    }
    let end = s
        .match_indices('#')
        .find_map(|(i, _)| s[..i].ends_with(char::is_whitespace).then_some(i))
        .unwrap_or(s.len());
    s[..end].trim_end().to_owned()
}

fn metadata(lines: &[&str], scope: &mut Scope<'_>) -> Result<(Front, usize)> {
    if lines.first().is_none_or(|s| s.trim() != "---") {
        return Ok((Front::default(), 0));
    }
    let Some(end) = lines
        .iter()
        .enumerate()
        .skip(1)
        .find_map(|(n, line)| matches!(line.trim_end(), "---" | "...").then_some(n))
    else {
        return Ok((Front::default(), 0));
    };
    if !lines[1..end].iter().any(|line| {
        line.split_once(':').is_some_and(|(key, _)| {
            !key.is_empty()
                && key
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
        })
    }) {
        return Ok((Front::default(), 0));
    }
    let mut front = Front::default();
    let mut tags = HashSet::new();
    let mut other = Vec::new();
    let mut i = 1;
    while i < end {
        let first = i;
        let line = lines[i];
        i += 1;
        if let Some((key, value)) = line.split_once(':') {
            let value = value.trim();
            if key.eq_ignore_ascii_case("title") {
                let title = yaml_atom(value);
                if !title.trim().is_empty()
                    && !title.starts_with(['|', '>'])
                    && !title.chars().any(char::is_control)
                    && title.chars().count() <= 500
                {
                    front.title = Some(title);
                    continue;
                }
            } else if key.eq_ignore_ascii_case("tags") {
                let mut complete = true;
                let mut add = |text: &str| -> Result<()> {
                    let text = yaml_atom(text);
                    let tag = text.strip_prefix('#').unwrap_or(&text);
                    if !tag.is_empty() {
                        scope.budget.count(1)?;
                        if tag.chars().enumerate().all(|(i, c)| {
                            c.is_alphanumeric() || c == '_' || (i > 0 && matches!(c, '/' | '-'))
                        }) {
                            let key = tag.to_lowercase();
                            if tags.insert(key.clone()) {
                                front.tags.push(key)
                            }
                        } else {
                            complete = false
                        }
                    }
                    Ok(())
                };
                if let Some(list) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
                    for name in list.split(',') {
                        add(name)?
                    }
                } else if value.is_empty() {
                    while i < end
                        && let Some(item) = lines[i].trim_start().strip_prefix('-')
                        && item.starts_with([' ', '\t'])
                    {
                        add(item)?;
                        i += 1;
                    }
                } else {
                    add(value)?
                }
                if complete {
                    continue;
                }
            }
        }
        other.extend_from_slice(&lines[first..i]);
    }
    front.other = other.join("\n").trim().to_owned();
    Ok((front, end + 1))
}

fn language(info: &str) -> &'static str {
    match info
        .split_ascii_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "js" | "jsx" | "mjs" | "cjs" | "javascript" => "javascript",
        "ts" | "tsx" | "typescript" => "typescript",
        "python" | "py" => "python",
        "ps1" | "pwsh" | "powershell" => "powershell",
        "golang" | "go" => "go",
        "rs" | "rust" => "rust",
        "xml" | "svg" | "html" => "html",
        "sh" | "zsh" | "bash" | "shell" => "shell",
        "yml" | "yaml" => "yaml",
        "txt" | "text" | "plaintext" | "plain" => "plain",
        "css" => "css",
        "sql" => "sql",
        "json" => "json",
        _ => "auto",
    }
}

fn list<'a>(line: &'a str, indents: &mut Vec<usize>) -> Option<(Value, &'a str)> {
    let item = line.trim_start_matches([' ', '\t']);
    let (marker, raw) = item.split_once([' ', '\t'])?;
    let mut kind = match marker {
        "-" | "+" | "*" => "bullet",
        s if s.len() >= 2
            && s.len() <= 10
            && s.ends_with(['.', ')'])
            && s[..s.len() - 1].bytes().all(|b| b.is_ascii_digit()) =>
        {
            if s.ends_with('.') {
                "decimal"
            } else {
                "parenthesis"
            }
        }
        _ => return None,
    };
    let indent = line[..line.len() - item.len()]
        .bytes()
        .map(|b| if b == b'\t' { 4 } else { 1 })
        .sum();
    while indents.last().is_some_and(|n| *n > indent) {
        indents.pop();
    }
    if indents.last() != Some(&indent) {
        indents.push(indent)
    }
    let mut style = json!({"type":"paragraph"});
    if indents.len() > 1 {
        style["indent"] = (indents.len() - 1).min(8).into()
    }
    let mut text = raw.trim_start_matches([' ', '\t']);
    if let Some(mark @ ("[ ]" | "[x]" | "[X]" | "[-]")) = text.get(..3)
        && (text.len() == 3 || text[3..].starts_with([' ', '\t']))
    {
        kind = if mark == "[-]" { "task-choice" } else { "task" };
        if mark != "[ ]" {
            style["taskState"] = if mark == "[-]" { "cancelled" } else { "done" }.into()
        }
        text = text[3..].trim_start_matches([' ', '\t']);
    }
    style["listStyle"] = kind.into();
    Some((style, text))
}

fn flush(
    pending: &mut Vec<&str>,
    kind: &str,
    body: &mut Vec<Value>,
    scope: &mut Scope<'_>,
) -> Result<()> {
    if !pending.is_empty() {
        let text = if pending.len() == 1 {
            Cow::Borrowed(pending[0])
        } else {
            Cow::Owned(pending.join("\n"))
        };
        inline::parse(&text, json!({"type":kind}), body, scope)?;
        pending.clear()
    }
    Ok(())
}

fn blocks(lines: &[&str], body: &mut Vec<Value>, scope: &mut Scope<'_>) -> Result<()> {
    let mut kind = "paragraph";
    let mut pending = Vec::new();
    let mut indents = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if i % 256 == 0 {
            scope.check()?
        }
        let line = lines[i];
        i += 1;
        let short = line.trim();
        if short.is_empty() {
            flush(&mut pending, kind, body, scope)?;
            kind = "paragraph";
            continue;
        }
        let trimmed = line.trim_start_matches(' ');
        let spaces = line.len() - trimmed.len();
        if spaces <= 3 {
            let marker = trimmed.as_bytes()[0];
            if marker == b'`' || marker == b'~' {
                let fence = trimmed.bytes().take_while(|&b| b == marker).count();
                if fence >= 3 {
                    flush(&mut pending, kind, body, scope)?;
                    kind = "paragraph";
                    indents.clear();
                    let mut code = Vec::new();
                    while i < lines.len() {
                        let row = lines[i];
                        i += 1;
                        let s = row.trim_start_matches(' ');
                        let end = s.trim_end();
                        if row.len() - s.len() <= 3
                            && end.len() >= fence
                            && end.bytes().all(|b| b == marker)
                        {
                            break;
                        }
                        code.push(row.strip_prefix(&line[..spaces]).unwrap_or(row))
                    }
                    scope.budget.count(1)?;
                    body.push(json!({"type":"code","language":language(&trimmed[fence..]),"text":code.join("\n")}));
                    continue;
                }
            }
            if !pending.is_empty()
                && kind == "paragraph"
                && matches!(marker, b'=' | b'-')
                && short.bytes().all(|b| b == marker)
            {
                flush(
                    &mut pending,
                    if marker == b'=' {
                        "heading"
                    } else {
                        "subheading"
                    },
                    body,
                    scope,
                )?;
                continue;
            }
            if matches!(marker, b'_' | b'*' | b'-')
                && short
                    .bytes()
                    .all(|b| b == marker || matches!(b, b' ' | b'\t'))
                && short.bytes().filter(|&b| b == marker).count() >= 3
            {
                flush(&mut pending, kind, body, scope)?;
                kind = "paragraph";
                indents.clear();
                scope.budget.count(1)?;
                body.push(json!({"type":"divider"}));
                continue;
            }
            if marker == b'#' {
                let depth = trimmed.bytes().take_while(|&b| b == b'#').count();
                if depth <= 6
                    && (depth == trimmed.len() || trimmed[depth..].starts_with([' ', '\t']))
                {
                    flush(&mut pending, kind, body, scope)?;
                    kind = "paragraph";
                    indents.clear();
                    let title = trimmed[depth..].trim();
                    let interior = title.trim_end_matches('#');
                    let title = if interior.ends_with([' ', '\t']) {
                        interior.trim_end()
                    } else {
                        title
                    };
                    inline::parse(
                        title,
                        json!({"type":if depth<=2{"heading"}else{"subheading"}}),
                        body,
                        scope,
                    )?;
                    continue;
                }
            }
            if let Some(content) = trimmed.strip_prefix('>') {
                if kind != "quote" {
                    flush(&mut pending, kind, body, scope)?
                }
                kind = "quote";
                indents.clear();
                pending.push(content.strip_prefix([' ', '\t']).unwrap_or(content));
                continue;
            }
        }
        if let Some((mut style, text)) = list(line, &mut indents) {
            flush(&mut pending, kind, body, scope)?;
            kind = "paragraph";
            if text.is_empty() {
                scope.budget.count(1)?;
                style["runs"] = json!([]);
                body.push(style)
            } else {
                inline::parse(text, style, body, scope)?
            }
            continue;
        }
        if kind != "paragraph" {
            flush(&mut pending, kind, body, scope)?
        }
        kind = "paragraph";
        indents.clear();
        pending.push(line);
    }
    flush(&mut pending, kind, body, scope)
}

pub(super) fn read(scope: &mut Scope<'_>, source: &str) -> Result<Value> {
    let text = source.trim_start_matches('\u{feff}');
    let normalized = if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    };
    let drawing = drawing::read(scope, &normalized, source)?;
    let lines: Vec<_> = drawing
        .as_ref()
        .map_or(normalized.as_ref(), |d| d.before)
        .split('\n')
        .collect();
    let (front, start) = metadata(&lines, scope)?;
    let title = front
        .title
        .unwrap_or_else(|| file_title(scope.path, drawing.is_some()));
    let mut body = Vec::new();
    if !front.other.is_empty() {
        body.push(json!({"type":"code","text":front.other,"language":"yaml"}))
    }
    blocks(&lines[start..], &mut body, scope)?;
    if let Some(scene) = drawing {
        body.extend(scene.blocks);
        if !scene.after.is_empty() {
            blocks(
                &scene.after.split('\n').collect::<Vec<_>>(),
                &mut body,
                scope,
            )?
        }
    }
    if body.is_empty() && front.tags.is_empty() {
        body.push(json!({"type":"paragraph","runs":[]}))
    }
    let mut note = crate::storage::import_text(&title, body)?;
    if !front.tags.is_empty() {
        let existing: HashSet<_> = note["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let tags = front
            .tags
            .iter()
            .filter(|tag| !existing.contains(tag.as_str()))
            .map(|t| format!("#{t}"))
            .collect::<Vec<_>>()
            .join(" ");
        if !tags.is_empty() {
            let Value::Array(mut body) = note["body"].take() else {
                unreachable!()
            };
            body.insert(0, json!({"type":"paragraph","runs":[{"text":tags}]}));
            note = crate::storage::import_text(&title, body)?;
        }
    }
    Ok(note)
}
