//! Qualified references are scoped to this board. Only rewrite formula tokens,
//! never literal text, strings inside formulas, or similarly named sheets.
use super::*;
use regex::Regex;
use std::{ops::Range, sync::LazyLock};

/// One cell token. Both byte ranges use the original UTF-8 formula, including '='.
/// `range` covers the optional sheet qualifier and `address` just the cell.
pub struct Reference<'a> {
    pub range: Range<usize>,
    pub address: Range<usize>,
    pub sheet: Option<String>,
    pub cell: &'a str,
}

pub fn refs(formula: &str) -> impl Iterator<Item = Reference<'_>> {
    static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
        r#""(?:[^"]|"")*"|"#,
        // Consume an entire exponent before looking for a cell like E4.
        r"(?:[0-9]+(?:[.,][0-9]*)?|[.,][0-9]+)[Ee][+-]?[0-9]+|",
        r"(?:(?:'((?:[^']|'')*)'|([\p{L}_][\p{L}\p{N}_.]*(?:[ \t]+[\p{L}\p{N}_.]+)*))\s*(?:::|!)\s*)?",
        r"(\$?[A-Za-z]+\$?[1-9][0-9]*)|[\p{L}_][\p{L}\p{N}_.]*"
    )).unwrap()
    });
    TOKENS
        .captures_iter(if formula.starts_with('=') {
            formula
        } else {
            ""
        })
        .filter_map(move |m| {
            let cell = m.get(3)?;
            if formula[cell.end()..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '$'))
            {
                return None;
            }
            let sheet = m
                .get(1)
                .map(|name| name.as_str().replace("''", "'"))
                .or_else(|| m.get(2).map(|n| n.as_str().to_owned()));
            Some(Reference {
                range: m.get(0)?.range(),
                address: cell.range(),
                sheet,
                cell: cell.as_str(),
            })
        })
}

/// UTF-8 byte ranges of addresses, including $ markers but excluding sheet prefixes.
pub fn formula_refs(formula: &str) -> Vec<(Range<usize>, Option<String>)> {
    refs(formula).map(|r| (r.address, r.sheet)).collect()
}

pub(super) type Names = HashMap<String, Option<String>>;

pub(super) fn rewrite(tables: &mut [Value], names: &Names) {
    if names.is_empty() {
        return;
    }
    for table in tables.iter_mut().filter(|t| t["type"] == "table") {
        let Some(cells) = table.get_mut("cells").and_then(Value::as_object_mut) else {
            continue;
        };
        for cell in cells.values_mut() {
            rewrite_cell(cell, names);
        }
    }
}

pub(super) fn rewrite_cell(cell: &mut Value, names: &Names) {
    let Some(formula) = cell.as_str().filter(|s| s.starts_with('=')) else {
        return;
    };
    let mut out = String::new();
    let mut last = 0;
    for r in refs(formula) {
        let Some(name) = r.sheet.and_then(|s| names.get(&s.to_lowercase())) else {
            continue;
        };
        out.push_str(&formula[last..r.range.start]);
        match name {
            Some(to) => {
                out.push('\'');
                out.push_str(&to.replace('\'', "''"));
                out.push_str("'::");
                out.push_str(r.cell);
            }
            None => out.push_str("#REF!"),
        }
        last = r.range.end;
    }
    if last != 0 {
        out.push_str(&formula[last..]);
        *cell = out.into();
    }
}

pub fn table_name(e: &Value) -> &str {
    e["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Table")
}

pub(crate) fn unique(used: &mut HashSet<String>, preferred: &str) -> String {
    if used.insert(preferred.to_lowercase()) {
        return preferred.to_owned();
    }
    let (base, mut index) = preferred
        .rsplit_once(' ')
        .and_then(|(base, suffix)| {
            if suffix.len() > 8 {
                return None;
            }
            Some((base, suffix.parse::<u32>().ok()? + 1))
        })
        .unwrap_or((preferred, 2));
    loop {
        let suffix = format!(" {index}");
        let mut len = suffix.len();
        let mut name = base
            .chars()
            .take_while(|c| {
                len += c.len_utf16();
                len <= 80
            })
            .collect::<String>();
        name.push_str(&suffix);
        if used.insert(name.to_lowercase()) {
            return name;
        }
        index += 1;
    }
}

pub fn rename_table(board: &mut Value, index: usize, name: &str) -> bool {
    let name = name.trim();
    if name.is_empty() || name.encode_utf16().count() > 80 {
        return false;
    }
    let Some(items) = elements_mut(board) else {
        return false;
    };
    let Some(e) = items.get(index) else {
        return false;
    };
    if e["type"] != "table" || e["locked"] == true || table_name(e) == name {
        return false;
    }
    if items.iter().enumerate().any(|(i, e)| {
        i != index && e["type"] == "table" && table_name(e).to_lowercase() == name.to_lowercase()
    }) {
        return false;
    }
    let changes = Names::from([(table_name(e).to_lowercase(), Some(name.to_owned()))]);
    items[index]["name"] = name.into();
    rewrite(items, &changes);
    true
}
