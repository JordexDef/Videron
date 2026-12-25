use super::{Result, Scope, filename};
use base64::prelude::*;
use regex::Regex;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::sync::LazyLock;
use url::Url;

fn web_url(address: &str) -> Option<String> {
    let (scheme, rest) = address.split_once(':')?;
    if address.chars().any(char::is_control) {
        return None;
    }
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" if rest.starts_with("//") => {}
        "mailto" if !rest.is_empty() => {}
        _ => return None,
    }
    Url::parse(address).ok().map(String::from)
}

fn destination(raw: &str) -> Cow<'_, str> {
    let raw = raw.trim();
    if let Some((target, _)) = raw.strip_prefix('<').and_then(|s| s.split_once('>')) {
        return target.into();
    }
    let mut path = raw;
    if let Some(quote @ ('\'' | '"')) = raw.chars().last()
        && let Some((head, _)) = raw[..raw.len() - 1].rsplit_once(quote)
        && head.ends_with([' ', '\t'])
    {
        path = head.trim_end()
    }
    if !path.contains('\\') {
        return path.into();
    }
    static ESCAPES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\([()\[\]<> ])").unwrap());
    ESCAPES.replace_all(path, "$1")
}

fn push(runs: &mut Vec<Value>, scope: &mut Scope<'_>, value: Value) -> Result<()> {
    scope.budget.count(1)?;
    if scope.budget.nodes.is_multiple_of(256) {
        scope.check()?
    }
    // Each emphasized fragment of a web link keeps a separate URL.
    if let Some(href) = value.get("href").and_then(Value::as_str) {
        scope.budget.href_bytes = scope
            .budget
            .href_bytes
            .checked_sub(href.len())
            .ok_or(super::TOO_LARGE)?;
    }
    runs.push(value);
    Ok(())
}

fn emphasis(
    text: &str,
    runs: &mut Vec<Value>,
    scope: &mut Scope<'_>,
    href: Option<&str>,
) -> Result<()> {
    static MARKS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\*\*\*[^*\n]+\*\*\*|\*\*[^*\n]+\*\*|__[^_\n]+__|\*[^*\n]+\*|_[^_\n]+_")
            .unwrap()
    });
    static ESCAPES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\([[:punct:]])").unwrap());
    if text.is_empty() {
        return Ok(());
    }
    let mut append = |s: &str, bold: bool, italic: bool| -> Result<()> {
        if s.is_empty() {
            return Ok(());
        }
        let mut run = json!({});
        run["text"] = if s.contains('\\') {
            ESCAPES
                .replace_all(s, |m: &regex::Captures| {
                    if &m[1] == "#" && href.is_none() {
                        m[0].to_owned()
                    } else {
                        m[1].to_owned()
                    }
                })
                .into_owned()
                .into()
        } else {
            s.into()
        };
        if bold {
            run["bold"] = true.into()
        }
        if italic {
            run["italic"] = true.into()
        }
        if let Some(url) = href {
            run["href"] = url.into()
        }
        push(runs, scope, run)
    };
    if memchr::memchr2(b'*', b'_', text.as_bytes()).is_none() {
        return append(text, false, false);
    }
    let mask = if text.contains('\\') {
        ESCAPES.replace_all(text, "::")
    } else {
        Cow::Borrowed(text)
    };
    let mut start = 0;
    for m in MARKS.find_iter(&mask) {
        let s = m.as_str();
        let width = if s.starts_with("***") {
            3
        } else if s.starts_with("**") || s.starts_with("__") {
            2
        } else {
            1
        };
        if width == 1
            && s.starts_with('_')
            && (text[..m.start()]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric)
                || text[m.end()..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric))
        {
            continue;
        }
        let value = &text[m.start() + width..m.end() - width];
        if value.trim() != value {
            continue;
        }
        append(&text[start..m.start()], false, false)?;
        append(value, width > 1, width != 2)?;
        start = m.end()
    }
    append(&text[start..], false, false)
}

struct Link<'a> {
    wiki: bool,
    address: Cow<'a, str>,
    display: &'a str,
    end: usize,
}

fn parse_link(s: &str) -> Option<Link<'_>> {
    if let Some(rest) = s.strip_prefix("[[") {
        let end = rest
            .as_bytes()
            .iter()
            .take(8193)
            .position(|c| matches!(c, b'[' | b']' | b'\n'))?;
        if end == 0 || !rest[end..].starts_with("]]") {
            return None;
        }
        let (name, display) = rest[..end].split_once('|').unwrap_or((&rest[..end], ""));
        return Some(Link {
            wiki: true,
            address: name.into(),
            display,
            end: end + 4,
        });
    }
    let bytes = s.as_bytes();
    let mut i = 1;
    while i < bytes.len().min(4098) {
        match bytes[i] {
            b'\\' => i += 2,
            b'[' | b'\n' => return None,
            b']' => break,
            _ => i += 1,
        }
    }
    if bytes.get(i..i + 2)? != b"](" {
        return None;
    }
    let display = &s[1..i];
    let start = i + 2;
    i = start;
    let mut depth = 0;
    let mut angle = bytes.get(i) == Some(&b'<');
    while i < bytes.len().min(start + 8192) {
        match bytes[i] {
            b'\n' => return None,
            b'\\' => {
                i += 2;
                continue;
            }
            b'>' => angle = false,
            b'(' if !angle => {
                depth += 1;
                if depth > 4 {
                    return None;
                }
            }
            b')' if !angle => {
                if depth == 0 {
                    return Some(Link {
                        wiki: false,
                        address: destination(&s[start..i]),
                        display,
                        end: i + 1,
                    });
                }
                depth -= 1;
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Reuse exactly the vault's Markdown/wiki destination rules for drawings.
/// Accept a trailing Obsidian annotation after the first complete link.
pub(super) fn embedded_file(raw: &str) -> Option<(Cow<'_, str>, bool)> {
    let source = raw.trim_start();
    let source = source.strip_prefix('!').unwrap_or(source);
    if !source.starts_with('[') {
        return None;
    }
    let link = parse_link(source)?;
    Some((link.address, link.wiki))
}

fn flush(
    body: &mut Vec<Value>,
    runs: &mut Vec<Value>,
    style: &Value,
    scope: &mut Scope<'_>,
) -> Result<()> {
    if !runs.is_empty() {
        scope.budget.count(1)?;
        let mut block = style.clone();
        block["runs"] = std::mem::take(runs).into();
        body.push(block)
    }
    Ok(())
}

fn insert(
    body: &mut Vec<Value>,
    runs: &mut Vec<Value>,
    style: &Value,
    scope: &mut Scope<'_>,
    raw: &str,
    link: Link<'_>,
) -> Result<()> {
    let image = raw.starts_with('!');
    let address = link.address.as_ref();
    let label = link.display;
    if !image && let Some(href) = web_url(address) {
        if label.is_empty() || link.wiki {
            return push(
                runs,
                scope,
                json!({"text":if label.is_empty(){address}else{label},"href":href}),
            );
        }
        return emphasis(label, runs, scope, Some(&href));
    }
    if image
        && let Some(i) = scope
            .batch
            .images
            .resolve(address, scope.path, link.wiki, false)
    {
        let file = &scope.batch.files[i];
        if let Some(src) = file.image.as_deref()
            && src.len() <= scope.budget.image_bytes
        {
            let size = link.wiki
                && (label.bytes().all(|c| c.is_ascii_digit())
                    || label.split_once(['x', 'X']).is_some_and(|(x, y)| {
                        [x, y]
                            .iter()
                            .all(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
                    }));
            let alt = if label.is_empty() || size {
                filename(&file.path)
            } else {
                label
            };
            flush(body, runs, style, scope)?;
            scope.budget.count(1)?;
            scope.budget.images += 1;
            scope.budget.image_bytes -= src.len();
            body.push(json!({"type":"image","src":src,"alt":alt}));
            return Ok(());
        }
    }
    // PDFs and Videron binary exports can be links or embeds. Keep the file name
    // and a distinct link caption in the surrounding text. No path is
    // opened here, and unreferenced binaries never become notes.
    let batch = scope.batch;
    if let Some(i) = batch
        .attachments
        .resolve(address, scope.path, link.wiki, false)
        && let Some(bytes) = batch.files[i].attachment.as_deref()
    {
        let size = bytes.len().div_ceil(3) * 4;
        if size > scope.budget.attachment_bytes {
            scope.budget.skipped += 1;
            return push(runs, scope, json!({"text":raw}));
        }
        let file = filename(&batch.files[i].path);
        // Only the exporter's reserved directory admits inert .bin payloads.
        let name = file
            .strip_suffix(".bin")
            .filter(|s| !s.is_empty())
            .unwrap_or(file);
        if !label.is_empty() && label != name && !image {
            emphasis(label, runs, scope, None)?;
        }
        flush(body, runs, style, scope)?;
        scope.budget.count(1)?;
        scope.budget.attachment_bytes -= size;
        let mut block = json!({"type":"attachment","name":name});
        block["data"] = BASE64_STANDARD.encode(bytes).into();
        body.push(block);
        return Ok(());
    }
    let resolved = (!image || link.wiki) && scope.link(address, link.wiki)?;
    if !image && resolved {
        if !label.is_empty() && !link.wiki {
            return emphasis(label, runs, scope, None);
        }
        return push(
            runs,
            scope,
            json!({"text":if label.is_empty(){address}else{label}}),
        );
    }
    if !resolved {
        if image {
            scope.budget.skipped += 1
        } else if !address.starts_with('#') {
            scope.budget.unresolved += 1
        }
    }
    push(runs, scope, json!({"text":raw}))
}

pub(super) fn parse(
    text: &str,
    style: Value,
    body: &mut Vec<Value>,
    scope: &mut Scope<'_>,
) -> Result<()> {
    let mut runs = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if bytes.get(i + 1).is_some_and(u8::is_ascii_punctuation) => i += 2,
            b'`' => {
                // Inline code is literal. In particular a pair of square
                // brackets or an exclamation mark here is not a reference.
                let marker = i;
                while bytes.get(i) == Some(&b'`') {
                    i += 1
                }
                if let Some(end) = memchr::memchr2(b'`', b'\n', &bytes[i..])
                    && bytes[i + end] == b'`'
                {
                    emphasis(&text[start..marker], &mut runs, scope, None)?;
                    i += end;
                    while bytes.get(i) == Some(&b'`') {
                        i += 1
                    }
                    push(&mut runs, scope, json!({"text":&text[marker..i]}))?;
                    start = i
                }
            }
            b'[' | b'!' => {
                let bracket = i + usize::from(bytes[i] == b'!');
                if bytes.get(bracket) == Some(&b'[')
                    && let Some(link) = parse_link(&text[bracket..])
                {
                    emphasis(&text[start..i], &mut runs, scope, None)?;
                    let end = bracket + link.end;
                    insert(body, &mut runs, &style, scope, &text[i..end], link)?;
                    start = end;
                    i = end
                } else {
                    i += 1
                }
            }
            _ => i += 1,
        }
    }
    emphasis(&text[start..], &mut runs, scope, None)?;
    flush(body, &mut runs, &style, scope)
}
