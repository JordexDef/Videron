//! Synchronous link and tag pickers only match titles and folder paths.
//! The read-only demo additionally searches the map's public plain text.
use super::*;

// Prefer exact titles, then title prefixes, other titles and finally note text.
// The excerpt offset counts characters so a lowercase expansion cannot split UTF-8.
fn match_note(title: &str, body: &str, query: &str) -> Option<(u8, Option<usize>)> {
    if query.is_empty() {
        return Some((0, None));
    }
    let title = title.to_lowercase();
    if let Some(at) = title.find(query) {
        return Some((
            if title == query {
                0
            } else if at == 0 {
                1
            } else {
                2
            },
            None,
        ));
    }
    if body.is_empty() {
        return None;
    }
    let lower = body.to_lowercase();
    let at = lower.find(query)?;
    // A lowercased prefix can contain more characters than the source.
    // Count original code points, even if a hit starts inside an expansion.
    let mut prefix = at;
    let offset = body
        .chars()
        .take_while(|c| {
            if prefix == 0 {
                return false;
            }
            let len = c.to_lowercase().map(char::len_utf8).sum::<usize>();
            let Some(rest) = prefix.checked_sub(len) else {
                return false;
            };
            prefix = rest;
            true
        })
        .count();
    Some((3, Some(offset)))
}

fn excerpt(body: &str, at: usize) -> String {
    let start = at.saturating_sub(24);
    let mut line = String::new();
    if start > 0 {
        line.push('…');
    }
    line.extend(
        body.chars()
            .skip(start)
            .take(112)
            .map(|c| if c.is_whitespace() { ' ' } else { c }),
    );
    line
}

impl MapView {
    pub(super) fn filter_notes(&mut self, query: String) {
        let excluded: std::collections::HashSet<&str> = match (&self.search.purpose, &self.io.store)
        {
            (Purpose::Link(id), Some(s)) => s.public_links(id).collect(),
            _ => Default::default(),
        };
        let mut matches = Vec::new();
        let hidden = crate::tr("Зашифрованная заметка");
        let pages = if self.idx < FOLDERS {
            self.idx..self.idx + 1
        } else {
            FOLDERS..self.maps.len()
        };
        let scoped = !matches!(self.search.purpose, Purpose::Search);
        for page in pages {
            let map = &self.maps[page];
            if scoped && (page < FOLDERS || !self.explorer.index.contains(page - FOLDERS)) {
                continue;
            }
            let path_match =
                scoped && !query.is_empty() && self.link_path(page).to_lowercase().contains(&query);
            for (index, note) in map.scene.nodes.iter().enumerate() {
                let found = match &self.search.purpose {
                    Purpose::Link(from) => {
                        if &note.id == from || excluded.contains(note.id.as_str()) {
                            continue;
                        }
                        let name = if note.locked {
                            hidden.as_str()
                        } else {
                            note.title.as_str()
                        };
                        match_note(name, "", &query).or_else(|| path_match.then_some((4, None)))
                    }
                    Purpose::Tag { source, tag, .. } => {
                        // public_tags checks visibility itself.
                        if &note.id == source
                            || !self
                                .io
                                .store
                                .as_ref()
                                .is_some_and(|s| s.public_tags(&note.id).contains(tag))
                        {
                            continue;
                        }
                        match_note(&note.title, "", &query)
                            .or_else(|| path_match.then_some((4, None)))
                    }
                    Purpose::Search if self.search_visible(note) => {
                        match_note(&note.title, &note.plain, &query)
                    }
                    _ => None,
                };
                if let Some((priority, body_at)) = found {
                    matches.push((
                        priority,
                        Hit {
                            page,
                            index,
                            id: note.id.clone(),
                            kind: Kind::Text,
                            first: None,
                            first_line: 1,
                            title: None,
                            excerpt: body_at.map(|at| Snippet {
                                text: excerpt(&note.plain, at),
                                highlight: 0..0,
                            }),
                        },
                    ));
                }
            }
        }
        // With an empty query every priority is identical. Preserve tree order.
        if !query.is_empty() {
            matches.sort_by_key(|item| item.0);
        }
        self.search.matches = Arc::new(matches.into_iter().map(|(_, hit)| hit).collect());
        self.search.query = query;
        self.search.cursor = 0;
        self.search.scroll = UniformListScrollHandle::default();
    }
}
#[cfg(test)]
mod tests {
    use super::{excerpt, match_note};
    #[test]
    fn exact_title_before_prefix_before_text() {
        assert_eq!(match_note("Контур", "", "контур"), Some((0, None)));
        assert_eq!(match_note("Контуры", "", "контур"), Some((1, None)));
        assert_eq!(match_note("Мой контур", "", "контур"), Some((2, None)));
        let body = format!("{} ✏ Контур\nкарты", "я".repeat(90));
        assert_eq!(match_note("Заметка", &body, "контур"), Some((3, Some(93))));
        assert!(excerpt(&body, 93).contains("Контур карты"));
        assert_eq!(match_note("Список", "Карта", "контур"), None);
    }

    #[test]
    fn expanding_lowercase_before_a_match_keeps_the_match_inside_the_excerpt() {
        let body = format!("{}маяк{}", "İ".repeat(90), "x".repeat(100));
        let (_, Some(offset)) = match_note("", &body, "маяк").unwrap() else {
            panic!("missing body match")
        };
        assert_eq!(offset, 90);
        assert!(excerpt(&body, offset).contains("маяк"));
        // The combining dot is the second half of a single source character.
        assert_eq!(match_note("", "AİB", "\u{307}"), Some((3, Some(1))));
    }
}
