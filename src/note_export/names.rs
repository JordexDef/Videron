//! Build the whole tree before writing links. Obsidian treats # and ^ as
//! anchors. Keep generated paths portable even when exporting from Linux.
use super::{ASSETS, LIMIT, Result};
use icu_normalizer::ComposingNormalizer;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use regex::Regex;
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

pub(super) fn key(value: &str) -> String {
    if value.is_ascii() {
        return value.to_ascii_lowercase();
    }
    ComposingNormalizer::new_nfc()
        .normalize(&value.to_uppercase().to_lowercase().replace('ß', "ss"))
        .into_owned()
}

fn fit(value: &str, limit: usize) -> &str {
    value[..value.floor_char_boundary(limit)].trim_end_matches(['.', ' '])
}

pub(super) fn safe(value: &str) -> String {
    static BAD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"[<>:"/\\|?*#^\[\]%\p{Cc}\p{Cf}\s]+"#).unwrap());
    static DEVICE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(con|prn|aux|nul|clock\$|conin\$|conout\$|(?:com|lpt)[0-9¹²³])$").unwrap()
    });
    let name = ComposingNormalizer::new_nfc().normalize(value);
    let name = BAD.replace_all(&name, " ");
    let mut name = fit(name.trim_start_matches(['.', ' ']), 120).to_owned();
    if name.is_empty() {
        return "Без названия".into();
    }
    if DEVICE.is_match(name.split('.').next().unwrap_or_default().trim_end())
        || name.eq_ignore_ascii_case("__MACOSX")
    {
        name.insert(0, '_');
        name.truncate(name.floor_char_boundary(120));
        name.truncate(name.trim_end_matches(['.', ' ']).len());
    }
    name
}

pub(super) fn archive_name(title: &str) -> String {
    format!("{}.zip", fit(&safe(title), 116))
}

#[derive(Default)]
struct Slots {
    used: HashSet<String>,
    next: HashMap<String, usize>,
}

#[derive(Default)]
pub(super) struct Names(HashMap<String, Slots>);

impl Names {
    pub fn path(&mut self, parent: &str, name: &str, ext: &str) -> Result<String> {
        let slots = self.0.entry(parent.to_owned()).or_insert_with(|| {
            let mut s = Slots::default();
            if parent.is_empty() {
                s.used.insert(ASSETS.into());
            }
            s
        });
        let stem = safe(name);
        let first = format!("{}{ext}", fit(&stem, 120 - ext.len()));
        let index = slots.next.entry(key(&first)).or_insert(1);
        loop {
            let i = *index;
            *index += 1;
            let file = if i == 1 {
                first.clone()
            } else {
                let suffix = format!(" ({i}){ext}");
                format!("{}{suffix}", fit(&stem, 120 - suffix.len()))
            };
            if slots.used.insert(key(&file)) {
                let path = if parent.is_empty() {
                    file
                } else {
                    format!("{parent}/{file}")
                };
                if path.len() > 4096 || path.split('/').count() > 64 {
                    return Err(LIMIT);
                }
                return Ok(path);
            }
        }
    }
}

pub(super) fn relative(from: &str, to: &str) -> String {
    const ESCAPE: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~')
        .remove(b'/');
    let mut prefix = 0;
    for (a, b) in from.split_inclusive('/').zip(to.split_inclusive('/')) {
        if a != b || !a.ends_with('/') {
            break;
        }
        prefix += a.len();
    }
    let depth = from.as_bytes()[prefix..]
        .iter()
        .filter(|&&c| c == b'/')
        .count();
    let mut path = if depth == 0 {
        "./".into()
    } else {
        "../".repeat(depth)
    };
    path.extend(utf8_percent_encode(&to[prefix..], ESCAPE));
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_names() {
        let mut names = Names::default();
        for (input, expected) in [
            ("../CON:x?", "CON x"),
            ("prn.txt", "_prn.txt"),
            ("_Attachments", "_Attachments (2)"),
            ("a\u{301}", "á"),
            ("Á", "Á (2)"),
            ("Straße", "Straße"),
            ("strasse", "strasse (2)"),
        ] {
            assert_eq!(names.path("", input, "").unwrap(), expected)
        }
        let name = "海".repeat(80);
        for _ in 0..50 {
            assert!(names.path("", &name, ".md").unwrap().len() <= 120)
        }
        assert_eq!(relative("A/B/N.md", "A/X (2).md"), "../X%20%282%29.md");
        assert_eq!(relative("A/a.md", "A/Б.md"), "./%D0%91.md");
    }
}
