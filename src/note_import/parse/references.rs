use super::{Result, extension};
use icu_normalizer::ComposingNormalizer;
use percent_encoding::percent_decode_str;
use std::collections::HashMap;

pub(super) fn filename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

fn fold(value: &str) -> String {
    if value.is_ascii() {
        value.to_ascii_lowercase()
    } else {
        ComposingNormalizer::new_nfc()
            .normalize(value)
            .to_lowercase()
    }
}

fn unique(index: &mut HashMap<String, Option<usize>>, key: &str, i: usize) {
    index
        .entry(fold(key))
        .and_modify(|slot| *slot = None)
        .or_insert(Some(i));
}

#[derive(Default)]
pub(super) struct Index<'a> {
    paths: HashMap<&'a str, usize>,
    folded: HashMap<String, Option<usize>>,
    basenames: HashMap<String, Option<usize>>,
}

fn clean(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for piece in path.split('/') {
        match piece {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(piece),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

impl<'a> Index<'a> {
    pub fn insert(&mut self, path: &'a str, i: usize, note: bool) -> Result<()> {
        if self.paths.insert(path, i).is_some() {
            return Err("Одно имя файла встречается дважды в одной папке");
        }
        unique(&mut self.folded, path, i);
        let name = filename(path);
        unique(&mut self.basenames, name, i);
        if note
            && let Some((stem, ext)) = name.rsplit_once('.')
            && (ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
        {
            unique(&mut self.basenames, stem, i);
        }
        Ok(())
    }

    fn exact(&self, path: &str) -> Option<usize> {
        self.paths
            .get(path)
            .copied()
            .or_else(|| self.folded.get(&fold(path)).copied().flatten())
    }

    fn lookup(&self, name: &str, from: &str, wiki: bool, note: bool) -> Option<usize> {
        let name = name.trim();
        // No drive letters, schemes, UNC names or paths outside the batch.
        if name.is_empty()
            || name.contains([':', '\0'])
            || name.starts_with("//")
            || name.len() > 4096
        {
            return None;
        }
        let search = |path: String| -> Option<usize> {
            self.exact(&path).or_else(|| {
                if !note
                    || matches!(
                        extension(&path).to_ascii_lowercase().as_str(),
                        "md" | "markdown" | "csv" | "tsv"
                    )
                {
                    return None;
                }
                [".md", ".markdown", ".excalidraw"]
                    .iter()
                    .find_map(|s| self.exact(&format!("{path}{s}")))
            })
        };
        let root = || clean(name).and_then(search);
        let relative = || {
            let (dir, _) = from.rsplit_once('/')?;
            clean(&format!("{dir}/{name}")).and_then(search)
        };
        if name.starts_with('/') {
            return root();
        }
        if name.starts_with("./") || name.starts_with("../") {
            return if from.contains('/') {
                relative()
            } else {
                root()
            };
        }
        let found = if wiki {
            root().or_else(relative)
        } else {
            relative().or_else(root)
        };
        found.or_else(|| {
            if name.contains('/') {
                return None;
            }
            self.basenames.get(&fold(name)).copied().flatten()
        })
    }

    pub fn resolve(&self, address: &str, from: &str, wiki: bool, note: bool) -> Option<usize> {
        if self.paths.is_empty() {
            return None;
        }
        let raw = address.split('#').next()?.trim();
        if raw.len() > 4096 {
            return None;
        }
        let find = |value: &str| {
            if value.contains('\\') {
                self.lookup(&value.replace('\\', "/"), from, wiki, note)
            } else {
                self.lookup(value, from, wiki, note)
            }
        };
        // A percent sign is normally literal in a wiki name, but encoded in
        // a Markdown destination. Try the other spelling only after a miss.
        if !raw.contains('%') {
            return find(raw);
        }
        let decoded = || {
            percent_decode_str(raw)
                .decode_utf8()
                .ok()
                .and_then(|path| find(&path))
        };
        if wiki {
            find(raw).or_else(decoded)
        } else {
            decoded().or_else(|| find(raw))
        }
    }
}
