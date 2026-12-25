//! One immutable projection per revision and search scope. Only editable
//! text crosses the thread boundary, never the document or input entities.
use super::*;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use videron_map::canvas_find::LIMIT;
use zeroize::Zeroizing;

#[cfg(test)]
use job::{LARGE, TIMEOUT};
use job::{Running, TOO_SLOW};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Scope {
    revision: u64,
    entry: Option<usize>,
    selection: Option<SelectionScope>,
}

pub(super) struct Rows {
    scope: Scope,
    text: Vec<(usize, Zeroizing<String>)>,
    large: bool,
}

impl Rows {
    fn new(doc: &Doc, scope: Scope) -> Self {
        let mut range = scope
            .entry
            .map_or(0..doc.body.len(), |i| i..(i + 1).min(doc.body.len()));
        if let Some(s) = scope.selection {
            range.start = range.start.max(s.start.row);
            range.end = range.end.min(s.end.row + 1);
        }
        let text: Vec<_> = range
            .filter(|&i| editable(&doc.body[i]) && !videron_map::legacy_note::private(&doc.body[i]))
            .map(|i| (i, Zeroizing::new(doc.text(i))))
            .collect();
        let large = job::large(text.iter().map(|(_, s)| s.as_str()));
        Self { scope, text, large }
    }
}

struct Request {
    rows: Arc<Rows>,
    pattern: Option<Regex>,
    query: Zeroizing<String>,
    options: pattern::Options,
}

struct Matches {
    pattern: Regex,
    hits: Vec<(Pos, Pos)>,
    empty_only: bool,
}
type Response = Result<Matches, &'static str>;

impl Request {
    fn background(&self) -> bool {
        self.options.regex || self.rows.large
    }

    fn scan(self, cancelled: &AtomicBool, deadline: Instant) -> Response {
        let check = || {
            if cancelled.load(Ordering::Relaxed) || Instant::now() >= deadline {
                return Err(TOO_SLOW);
            }
            Ok(())
        };
        check()?;
        let pattern = match self.pattern {
            Some(pattern) => pattern,
            None => self.options.compile(&self.query)?,
        };
        let mut hits = Vec::new();
        let mut has_text = false;
        for (row, text) in &self.rows.text {
            check()?;
            let row = *row;
            // Keep the entire row for anchors and word boundaries.
            for (i, m) in pattern.find_iter(text).enumerate() {
                if i % 64 == 0 {
                    check()?;
                }
                if let Some(s) = self.rows.scope.selection
                    && ((row == s.start.row && m.start() < s.start.byte)
                        || (row == s.end.row && m.end() > s.end.byte))
                {
                    continue;
                }
                has_text |= !m.is_empty();
                if hits.len() == LIMIT {
                    return Err("Слишком много совпадений. Уточните запрос");
                }
                hits.push((
                    Pos {
                        row,
                        byte: m.start(),
                    },
                    Pos { row, byte: m.end() },
                ));
            }
        }
        check()?;
        Ok(Matches {
            pattern,
            empty_only: !has_text && !hits.is_empty(),
            hits,
        })
    }
}

impl Finder {
    fn prepare(&mut self, doc: &Doc, entry: Option<usize>, query: &str) -> Option<Request> {
        self.running = None;
        self.hits.clear();
        self.empty_only = false;
        self.error = None;
        self.replacement_error = None;
        self.scanned_revision = doc.revision();
        if self.selection.is_some_and(|s| s.revision != doc.revision()) {
            self.selection = None;
        }
        if self.replay.revision != doc.revision() || self.query != query {
            self.replay = Replay::default();
        }
        if self.query != query {
            self.query = query.to_owned();
            self.pattern = None;
        }
        if query.is_empty() {
            self.rows = None;
            return None;
        }
        if self.scoped && self.selection.is_none() {
            self.rows = None;
            self.error = Some("Выделите фрагмент заново или отключите поиск в выделении");
            return None;
        }
        let scope = Scope {
            revision: doc.revision(),
            entry,
            selection: if self.scoped { self.selection } else { None },
        };
        if self.rows.as_ref().is_none_or(|rows| rows.scope != scope) {
            self.rows = Some(Arc::new(Rows::new(doc, scope)));
        }
        Some(Request {
            rows: self.rows.as_ref().unwrap().clone(),
            query: Zeroizing::new(self.query.clone()),
            pattern: self.pattern.take(),
            options: self.options,
        })
    }

    fn publish(&mut self, response: Response) {
        // Neither partial hits nor an older pattern are valid replace targets.
        match response {
            Ok(found) => {
                self.hits = found.hits;
                self.pattern = Some(found.pattern);
                self.empty_only = found.empty_only;
            }
            Err(message) => self.error = Some(message),
        }
    }

    #[cfg(test)]
    pub(super) fn refresh(&mut self, doc: &Doc, entry: Option<usize>, query: &str) {
        if let Some(request) = self.prepare(doc, entry, query) {
            self.publish(request.scan(&AtomicBool::new(false), Instant::now() + TIMEOUT));
        }
    }
}

impl Editor {
    pub(super) fn run_find(&mut self, typing: bool, cx: &mut Context<Self>) {
        if self.menu != Some(Menu::Find) {
            return;
        }
        let Some(input) = &self.query else { return };
        let Some(request) =
            self.finder
                .prepare(&self.doc, self.quick_scope, input.read(cx).as_str())
        else {
            return;
        };
        if !request.background() {
            let deadline = Instant::now() + Duration::from_millis(350);
            self.finder
                .publish(request.scan(&AtomicBool::new(false), deadline));
            return;
        }
        self.finder.running = Some(Running::spawn(
            typing,
            cx,
            move |token, deadline| request.scan(token, deadline),
            Self::finish_find,
        ));
    }

    fn finish_find(&mut self, token: &job::Token, response: Response, cx: &mut Context<Self>) {
        let Some(job) = Running::claim(&mut self.finder.running, token, cx) else {
            return;
        };
        if !self.find_query_current(cx) {
            return;
        }
        self.finder.publish(response);
        if job.advance == Some((self.doc.anchor, self.doc.caret)) && !self.finder.hits.is_empty() {
            self.find(false, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn block(text: &str) -> Value {
        json!({"type":"paragraph","runs":[{"text":text}]})
    }

    #[test]
    fn threshold_uses_searchable_utf16_per_entry_and_reuses_the_projection() {
        let exact = "я".repeat(LARGE - 2) + "🍐";
        let doc = Doc::new(vec![
            block(&exact),
            block("x"),
            json!({"type":"code","text":"hidden","sealed":{}}),
            json!({"type":"paragraph","runs":[{"text":"private"}],"password":"hidden"}),
            json!({"type":"credentials","entries":[{"password":"hidden"}]}),
            json!({"type":"image","alt":"irrelevant"}),
        ]);
        let mut f = Finder::default();
        let entry = f.prepare(&doc, Some(0), "я").unwrap();
        assert!(!entry.background());
        let full = f.prepare(&doc, None, "x").unwrap();
        assert!(full.background());
        assert_eq!(full.rows.text.len(), 2);
        assert_eq!(full.rows.text[1].0, 1);
        let next = f.prepare(&doc, None, "changed").unwrap();
        assert!(Arc::ptr_eq(&full.rows, &next.rows));
        let short = f.prepare(&doc, Some(1), "x").unwrap();
        assert!(!short.background());
        f.options.regex = true;
        assert!(f.prepare(&doc, Some(1), "x").unwrap().background());
        assert!(f.prepare(&doc, Some(1), "").is_none());
        assert!(f.rows.is_none());
    }

    #[test]
    fn scoped_regex_respects_whole_row_anchors_and_drops_old_text_after_edit() {
        let mut doc = Doc::new(vec![block("x море море")]);
        let start = Pos { row: 0, byte: 2 };
        let end = Pos {
            row: 0,
            byte: "x море".len(),
        };
        doc.select(end, start);
        let mut f = Finder::default();
        f.remember_selection(&doc);
        f.scoped = true;
        f.options.regex = true;
        f.refresh(&doc, None, "^море");
        assert!(f.hits.is_empty());
        f.refresh(&doc, None, "море");
        assert_eq!(f.hits, [(start, end)]);
        assert!(f.replace(&mut doc, false, "океан"));
        f.refresh(&doc, None, "море");
        assert!(f.hits.is_empty());
        f.refresh(&doc, None, "океан");
        assert_eq!(f.hits.len(), 1);
        doc.undo(false);
        f.refresh(&doc, None, "море");
        assert!(f.error.is_some() && f.hits.is_empty() && f.rows.is_none());
    }

    #[test]
    fn cancellation_timeout_and_limit_never_leave_replace_targets() {
        let mut doc = Doc::new(vec![block(&"x".repeat(LIMIT + 1))]);
        let mut f = Finder::default();
        f.options.regex = true;
        f.refresh(&doc, None, "^x");
        assert_eq!(f.hits.len(), 1);
        let deadline = Instant::now() + Duration::from_secs(30);
        for (cancelled, until) in [(true, deadline), (false, Instant::now())] {
            let request = f.prepare(&doc, None, "x").unwrap();
            assert!(f.hits.is_empty() && f.pattern.is_none());
            assert_eq!(
                request.scan(&AtomicBool::new(cancelled), until).err(),
                Some(TOO_SLOW)
            );
        }
        let request = f.prepare(&doc, None, "x").unwrap();
        f.publish(request.scan(&AtomicBool::new(false), deadline));
        assert_eq!(f.error, Some("Слишком много совпадений. Уточните запрос"));
        assert!(f.hits.is_empty());
        assert!(!f.replace(&mut doc, true, "y"));
        assert_eq!(doc.revision(), 0);
    }
}
