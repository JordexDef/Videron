use super::actions::ResultEdit;
use super::*;
use regex::{Regex, RegexBuilder};

#[derive(Default)]
pub(super) struct Search {
    pub hits: Arc<Vec<Range<usize>>>,
    overflow: bool,
    pub query: String,
    pub current: usize,
    pub exact: bool,
    pub whole: bool,
    pub expression: bool,
    pub error: Option<&'static str>,
    pub(super) task: Option<Running>,
    replacing: Option<std::sync::Weak<AtomicBool>>,
    pub compiled: Option<Regex>,
}
const LIMIT: usize = 1_000_000;
impl Search {
    pub fn label(&self) -> String {
        if let Some(e) = self.error {
            return crate::tr_owned(e);
        }
        if self.task.is_some() {
            return crate::tr_owned("Поиск…");
        }
        if self.query.is_empty() {
            return String::new();
        }
        if self.hits.is_empty() {
            return crate::tr_owned("Нет совпадений");
        }
        format!(
            "{} / {}{}",
            self.current + 1,
            self.hits.len(),
            if self.overflow { "+" } else { "" }
        )
    }
    fn compile(
        query: String,
        expression: bool,
        whole: bool,
        exact: bool,
    ) -> Result<Regex, &'static str> {
        let mut pattern = if expression {
            query
        } else {
            regex::escape(&query)
        };
        if whole {
            pattern = format!(r"\b(?:{pattern})\b");
        }
        RegexBuilder::new(&pattern)
            .case_insensitive(!exact)
            .multi_line(true)
            .crlf(true)
            .size_limit(4 * 1024 * 1024)
            .build()
            .map_err(|_| "Проверьте выражение")
    }
}
impl Pane {
    pub(crate) fn find(&mut self, replace: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.hide_table(cx);
        let old = self.dialog.replace(if replace {
            Dialog::Replace
        } else {
            Dialog::Find
        });
        let sel = self.selection.range();
        let prefill = if !sel.is_empty() && sel.len() <= 1024 {
            let value = self.buffer.slice(sel);
            (!value.contains(['\n', '\r'])).then(|| value.into_owned())
        } else {
            None
        };
        self.query.update(cx, |field, cx| {
            if let Some(s) = prefill {
                field.set_display_value(&s, w, cx);
            } else if old == Some(Dialog::Line) {
                field.set_display_value("", w, cx);
            }
            field.focus_and_select(w, cx);
        });
        self.search.query = self.query.read(cx).value();
        self.refresh_search(true, cx);
        cx.notify();
    }
    pub(super) fn goto(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.cancel_replace();
        self.dialog = Some(Dialog::Line);
        self.search = Default::default();
        let line = self.buffer.line_of(self.selection.head) + 1;
        self.query.update(cx, |f, cx| {
            f.set_display_value(&line.to_string(), w, cx);
            f.focus_and_select(w, cx);
        });
        cx.notify();
    }
    pub(super) fn apply_line(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let s = self.query.read(cx).as_str().trim();
        let (num, col) = s.split_once(':').unwrap_or((s, "1"));
        let (line, col) = (
            num.parse::<usize>().unwrap_or(0),
            col.parse::<usize>().unwrap_or(0),
        );
        if line == 0 || line > self.buffer.line_count() || col == 0 {
            self.status = Some(StatusText::Count(
                "Введите строку от 1 до {count}",
                self.buffer.line_count(),
            ));
            cx.notify();
            return;
        }
        let offset = self.buffer.offset(line - 1, col - 1);
        self.status = None;
        self.close_find(w, cx);
        self.jump(offset..offset, w, cx);
    }
    pub(super) fn close_find(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.dialog == Some(Dialog::Line) {
            self.query
                .update(cx, |f, cx| f.set_display_value("", w, cx));
        }
        self.cancel_replace();
        self.dialog = None;
        self.search = Default::default();
        self.focus.focus(w, cx);
        cx.notify();
    }
    pub(super) fn query_changed(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.dialog, Some(Dialog::Find | Dialog::Replace)) {
            return;
        }
        let s = self.query.read(cx).as_str();
        if self.search.query != s {
            self.search.query = s.to_owned();
            self.refresh_search(true, cx);
            cx.notify();
        }
    }
    pub(super) fn start_search(&mut self, cx: &mut Context<Self>) {
        self.refresh_search(false, cx);
    }
    pub(super) fn refresh_search(&mut self, jump: bool, cx: &mut Context<Self>) {
        let initial = self.selection;
        if !matches!(self.dialog, Some(Dialog::Find | Dialog::Replace)) {
            return;
        }
        self.cancel_replace();
        let s = &mut self.search;
        s.hits = Default::default();
        s.overflow = false;
        s.error = None;
        s.task = None;
        s.compiled = None;
        if s.query.is_empty() {
            return;
        }
        let (query, expression, whole, exact) = (s.query.clone(), s.expression, s.whole, s.exact);
        let buffer = self.buffer.clone();
        let epoch = session::epoch(cx);
        let cancel = Arc::new(AtomicBool::new(false));
        let guard = cancel.clone();
        let task = cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(80))
                .await;
            let flag = guard.clone();
            let result = cx
                .background_spawn(async move {
                    check(&flag)?;
                    let re = Search::compile(query, expression, whole, exact)?;
                    check(&flag)?;
                    let (hits, overflow) = scan(&re, &buffer.slice(0..buffer.len()), LIMIT, &flag)?;
                    Ok::<_, &'static str>((re, hits, overflow))
                })
                .await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(epoch, cx)
                    || guard.load(Ordering::Acquire)
                    || v.search
                        .task
                        .as_ref()
                        .is_none_or(|job| !Arc::ptr_eq(&job.cancel, &guard))
                {
                    return;
                }
                let s = &mut v.search;
                s.task = None;
                let (re, hits, overflow) = match result {
                    Ok(x) => x,
                    Err(e) => {
                        s.error = Some(e);
                        cx.notify();
                        return;
                    }
                };
                s.compiled = Some(re);
                s.overflow = overflow;
                s.current = hits.partition_point(|r| r.start < v.selection.range().start);
                if s.current >= hits.len() {
                    s.current = 0;
                }
                s.hits = Arc::new(hits);
                if jump && v.selection == initial {
                    v.show_hit(cx);
                } else {
                    cx.notify();
                }
            });
        });
        self.search.task = Some(Running {
            label: "Поиск…",
            cancel,
            _task: task,
        });
    }
    fn show_hit(&mut self, cx: &mut Context<Self>) {
        if let Some(hit) = self.search.hits.get(self.search.current) {
            self.selection = Selection {
                anchor: hit.start,
                head: hit.end,
            };
            self.reveal = true;
            self.column = None;
        }
        cx.notify();
    }
    pub(super) fn move_hit(&mut self, back: bool, cx: &mut Context<Self>) {
        let len = self.search.hits.len();
        if len == 0 {
            return;
        }
        self.search.current = (self.search.current + if back { len - 1 } else { 1 }) % len;
        self.show_hit(cx);
    }
    // Changing the search must never cancel an unrelated import or sort.
    fn cancel_replace(&mut self) {
        if let Some(token) = self
            .search
            .replacing
            .take()
            .and_then(|token| token.upgrade())
            && self
                .job
                .as_ref()
                .is_some_and(|job| Arc::ptr_eq(&token, &job.cancel))
        {
            self.job = None;
        }
    }

    pub(super) fn replace_hit(&mut self, all: bool, cx: &mut Context<Self>) {
        if self.query.read(cx).as_str() != self.search.query {
            self.query_changed(cx);
            return;
        }
        let Some(re) = self.search.compiled.clone() else {
            return;
        };
        let Some(range) = self.search.hits.get(self.search.current).cloned() else {
            return;
        };
        let template = self.replacement.read(cx).value();
        let expand = self.search.expression;
        let hits = self.search.hits.clone();
        let overflow = self.search.overflow;
        self.work(
            "Замена…",
            move |buffer, cancel| {
                check(cancel)?;
                let scope = if all { 0..buffer.len() } else { range.clone() };
                let limit = MAX.saturating_sub(buffer.len() - scope.len());
                let (text, n) = if !(all || (expand && template.contains('$'))) {
                    if template.len() > limit {
                        return Err(TOO_BIG);
                    }
                    if buffer.range_eq(scope.clone(), &template) {
                        return Ok(None);
                    }
                    (template, 1)
                } else {
                    let source = buffer.slice(0..buffer.len());
                    let targets = if !all {
                        Some(std::slice::from_ref(&range))
                    } else if overflow {
                        None
                    } else {
                        Some(hits.as_slice())
                    };
                    let parts = parts(&re, &template, expand, cancel)?;
                    let (out, n) = replace_ranges(
                        &source,
                        scope.clone(),
                        &re,
                        targets,
                        &parts,
                        limit,
                        cancel,
                    )?;
                    if out == source[scope.clone()] {
                        return Ok(None);
                    }
                    (out, n)
                };
                Ok(Some(ResultEdit {
                    import: None,
                    change: data_ops::Change { range: scope, text },
                    language: None,
                    select: false,
                    preserve: all,
                    message: StatusText::Count("Заменено: {count}", n),
                }))
            },
            cx,
        );
        self.search.replacing = self.job.as_ref().map(|job| Arc::downgrade(&job.cancel));
    }
}

fn check(cancel: &AtomicBool) -> Result<(), &'static str> {
    if cancel.load(Ordering::Acquire) {
        Err(data_ops::CANCELLED)
    } else {
        Ok(())
    }
}

fn scan(
    re: &Regex,
    text: &str,
    limit: usize,
    cancel: &AtomicBool,
) -> Result<(Vec<Range<usize>>, bool), &'static str> {
    check(cancel)?;
    let mut hits = Vec::new();
    for m in re.find_iter(text) {
        check(cancel)?;
        if m.is_empty() {
            continue;
        }
        if hits.len() == limit {
            return Ok((hits, true));
        }
        hits.push(m.range());
    }
    Ok((hits, false))
}

const TOO_BIG: &str = "Слишком большой результат замены";
enum Part<'a> {
    Text(&'a str),
    Group(usize),
}

// Compile the template once. Expanding a repeated capture into an unbounded
// String before checking MAX could allocate far more than the document limit.
fn parts<'a>(
    re: &Regex,
    template: &'a str,
    expand: bool,
    cancel: &AtomicBool,
) -> Result<Vec<Part<'a>>, &'static str> {
    if !expand || !template.contains('$') {
        return Ok(vec![Part::Text(template)]);
    }
    let mut parts = Vec::new();
    let mut rest = template;
    let mut brace = true;
    while let Some((before, after)) = rest.split_once('$') {
        check(cancel)?;
        if parts.len() >= MAX / std::mem::size_of::<Part>() {
            return Err(TOO_BIG);
        }
        if !before.is_empty() {
            parts.push(Part::Text(before));
        }
        if let Some(tail) = after.strip_prefix('$') {
            parts.push(Part::Text("$"));
            rest = tail;
            continue;
        }
        let name = if brace && after.starts_with('{') {
            if let Some((name, tail)) = after[1..].split_once('}') {
                rest = tail;
                name
            } else {
                // There is no closing brace anywhere in the remaining input.
                brace = false;
                parts.push(Part::Text("$"));
                rest = after;
                continue;
            }
        } else {
            let len = after
                .bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                .count();
            if len == 0 {
                parts.push(Part::Text("$"));
                rest = after;
                continue;
            }
            rest = &after[len..];
            &after[..len]
        };
        if let Some(i) = name
            .parse::<usize>()
            .ok()
            .or_else(|| re.capture_names().position(|n| n == Some(name)))
            && i < re.captures_len()
        {
            parts.push(Part::Group(i));
        }
    }
    if !rest.is_empty() {
        parts.push(Part::Text(rest));
    }
    Ok(parts)
}

fn replace_ranges(
    text: &str,
    scope: Range<usize>,
    re: &Regex,
    hits: Option<&[Range<usize>]>,
    parts: &[Part<'_>],
    limit: usize,
    cancel: &AtomicBool,
) -> Result<(String, usize), &'static str> {
    check(cancel)?;
    let mut out = String::with_capacity(scope.len().min(limit));
    let mut last = scope.start;
    let mut n = 0;
    let mut locations = parts
        .iter()
        .any(|p| matches!(p,Part::Group(i) if *i>0))
        .then(|| re.capture_locations());
    let mut push = |s: &str| {
        if s.len() > limit - out.len() {
            return Err(TOO_BIG);
        }
        out.push_str(s);
        Ok(())
    };
    let mut add = |range: Range<usize>| {
        check(cancel)?;
        if range.is_empty() {
            return Ok(());
        }
        if let Some(loc) = locations.as_mut()
            && re
                .captures_read_at(loc, text, range.start)
                .is_none_or(|m| m.range() != range)
        {
            return Err("Повторите поиск");
        }
        push(&text[last..range.start])?;
        for part in parts {
            check(cancel)?;
            match part {
                Part::Text(value) => push(value)?,
                Part::Group(0) => push(&text[range.clone()])?,
                Part::Group(i) => {
                    if let Some((start, end)) = locations.as_ref().and_then(|loc| loc.get(*i)) {
                        push(&text[start..end])?;
                    }
                }
            }
        }
        last = range.end;
        n += 1;
        Ok(())
    };
    if let Some(hits) = hits {
        for range in hits {
            add(range.clone())?;
        }
    } else {
        // The highlight cap never limits Replace All.
        for m in re.find_iter(text) {
            add(m.range())?;
        }
    }
    check(cancel)?;
    push(&text[last..scope.end])?;
    Ok((out, n))
}
#[cfg(test)]
mod tests {
    use super::{Search, TOO_BIG, parts, replace_ranges, scan};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn literal_case_words_and_nonoverlapping_matches() {
        let flag = AtomicBool::new(false);
        let text = "Ёж ёж Ёжик\r\nЁЖ";
        let re = Search::compile("ёж".into(), false, true, false).unwrap();
        let (hits, overflow) = scan(&re, text, 3, &flag).unwrap();
        assert!(!overflow);
        let template = parts(&re, "$0", false, &flag).unwrap();
        assert_eq!(
            replace_ranges(text, 0..text.len(), &re, Some(&hits), &template, 256, &flag).unwrap(),
            ("$0 $0 Ёжик\r\n$0".into(), 3)
        );
        let exact = Search::compile("ёж".into(), false, true, true).unwrap();
        assert_eq!(scan(&exact, text, 3, &flag).unwrap().0.len(), 1);
        let aa = Search::compile("aa".into(), false, false, true).unwrap();
        assert_eq!(
            scan(&aa, "aaaaa", 2, &flag).unwrap(),
            (vec![0..2, 2..4], false)
        );
    }

    #[test]
    fn expansion_matches_regex_and_preserves_surrounding_context() {
        let flag = AtomicBool::new(false);
        let re = Search::compile(r"(?P<word>ёж)(\d+)?".into(), true, true, false).unwrap();
        let text = "Ёж ёж1 ЁЖ3";
        let (hits, _) = scan(&re, text, 3, &flag).unwrap();
        for template in [
            "$word=${2}:$0",
            "$$${word}$2:$3",
            "$1a$2$0$$",
            "${missing}$1${",
            "${word}$2$2$1",
        ] {
            let parts = parts(&re, template, true, &flag).unwrap();
            let expected = re.replace_all(text, template);
            let actual =
                replace_ranges(text, 0..text.len(), &re, Some(&hits), &parts, 256, &flag).unwrap();
            assert_eq!(actual.0, expected, "{template}");
            assert_eq!(actual.1, 3);
        }
        let parts = parts(&re, "$2$word", true, &flag).unwrap();
        let (single, n) = replace_ranges(
            text,
            hits[1].clone(),
            &re,
            Some(&hits[1..2]),
            &parts,
            256,
            &flag,
        )
        .unwrap();
        assert_eq!((single, n), ("1ёж".into(), 1));
    }

    #[test]
    fn replace_all_includes_uncached_hits_but_ignores_zero_width() {
        let flag = AtomicBool::new(false);
        let re = Search::compile("a*".into(), true, false, true).unwrap();
        let text = "a-aa-a-aaa";
        let (hits, overflow) = scan(&re, text, 2, &flag).unwrap();
        assert_eq!(hits, vec![0..1, 2..4]);
        assert!(overflow);
        let template = parts(&re, "X", true, &flag).unwrap();
        let (out, n) =
            replace_ranges(text, 0..text.len(), &re, None, &template, 256, &flag).unwrap();
        assert_eq!((out, n), ("X-X-X-X".into(), 4));
    }

    #[test]
    fn cancellation_and_bounded_repeated_captures() {
        let flag = AtomicBool::new(false);
        let stop = AtomicBool::new(true);
        let re = Search::compile("(a+)".into(), true, false, true).unwrap();
        let text = "a".repeat(8192) + "!";
        let template = "$1".repeat(8192);
        let parts = parts(&re, &template, true, &flag).unwrap();
        assert_eq!(
            replace_ranges(&text, 0..text.len(), &re, None, &parts, 65536, &flag),
            Err(TOO_BIG)
        );
        assert_eq!(
            replace_ranges(&text, 0..text.len(), &re, None, &parts[..1], 8192, &flag),
            Err(TOO_BIG)
        );
        assert!(scan(&re, &text, 2, &stop).is_err());
        assert!(replace_ranges(&text, 0..text.len(), &re, None, &parts, 65536, &stop).is_err());
    }
}
