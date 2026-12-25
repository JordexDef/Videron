//! Search is ephemeral per open canvas. Only a successful replacement enters
//! the normal document history and autosave stream.
use super::*;
use crate::editor::find::job::{self, Running};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use videron_map::canvas_find::{self, Field, Hit, LIMIT};

type Response = Result<(canvas_find::Query, Vec<Hit>), &'static str>;

struct Projection {
    revision: u64,
    scoped: bool,
    large: bool,
    fields: Arc<canvas_find::Snapshot>,
}

pub(in crate::editor) struct Find {
    pub(super) fields: [Entity<CaptionInput>; 2],
    pub(super) expanded: bool,
    pub(super) preserve_case: bool,
    pub(super) history: crate::find_history::FindHistory,
    pub(super) hits: Vec<Hit>,
    pub(super) active: usize,
    pub(super) editable: usize,
    pub(super) overflow: bool,
    pub(super) query: String,
    pub(super) options: videron_map::note_find::Options,
    pub(super) error: Option<&'static str>,
    compiled: Option<canvas_find::Query>,
    snapshot: Option<Projection>,
    running: Option<Running<Hit>>,
    message: Option<Status>,
    context: String,
    suffix: Option<&'static str>,
    origin: Camera,
    pub(super) selection: Vec<usize>,
    pub(super) cells: Option<canvas_find::CellScope>,
    pub(super) scoped: bool,
    reveal: bool,
    // Only intercept the fields' native undo after an actual canvas edit.
    undo: usize,
    redo: usize,
    replacement: String,
}

enum Status {
    Label(&'static str),
    Replaced(usize, usize),
}

impl Find {
    pub(super) fn owns_undo(&self, redo: bool) -> bool {
        if redo { self.redo > 0 } else { self.undo > 0 }
    }
    fn new(
        fields: [Entity<CaptionInput>; 2],
        origin: Camera,
        selection: Vec<usize>,
        query: String,
    ) -> Self {
        Self {
            fields,
            origin,
            selection,
            query,
            expanded: false,
            scoped: false,
            cells: None,
            preserve_case: false,
            history: Default::default(),
            hits: vec![],
            active: 0,
            editable: 0,
            overflow: false,
            options: Default::default(),
            error: None,
            compiled: None,
            snapshot: None,
            running: None,
            message: None,
            suffix: None,
            context: String::new(),
            reveal: false,
            undo: 0,
            redo: 0,
            replacement: String::new(),
        }
    }

    pub(in crate::editor) fn pending(&self) -> bool {
        self.running.is_some()
    }

    fn current(&self, editor: &Editor, cx: &App) -> bool {
        self.snapshot
            .as_ref()
            .is_some_and(|s| s.revision == editor.doc.revision() && s.scoped == self.scoped)
            && self.fields[0].read(cx).as_str() == self.query
    }

    fn invalidate(&mut self) {
        self.running = None;
        self.hits.clear();
        self.active = 0;
        self.editable = 0;
        self.overflow = false;
        self.error = None;
        self.message = None;
        self.suffix = None;
        self.context.clear();
        self.reveal = false;
    }

    fn refresh(
        &mut self,
        editor: &Editor,
        after: Option<Hit>,
        typing: bool,
        cx: &mut Context<Editor>,
    ) {
        self.invalidate();
        if self.query.is_empty() {
            self.compiled = None;
            self.snapshot = None;
            self.reveal = true;
            return;
        }
        let revision = editor.doc.revision();
        // Object indices and selected cell axes are frozen at panel open.
        if self
            .snapshot
            .as_ref()
            .is_none_or(|s| s.revision != revision || s.scoped != self.scoped)
        {
            let scope = self.scoped.then(|| match &self.cells {
                Some(cells) => canvas_find::Scope::Cells(cells),
                None => canvas_find::Scope::Objects(&self.selection),
            });
            let fields = Arc::new(canvas_find::Snapshot::new(editor.scene(), scope));
            self.snapshot = Some(Projection {
                revision,
                scoped: self.scoped,
                large: job::large(fields.texts()),
                fields,
            });
        }
        let snapshot = self.snapshot.as_ref().unwrap();
        let fields = snapshot.fields.clone();
        let query = zeroize::Zeroizing::new(self.query.clone());
        let compiled = self.compiled.take();
        let options = self.options;
        let scan = move |cancel: &AtomicBool, deadline: Instant| {
            if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
                return Err(job::TOO_SLOW);
            }
            let compiled = match compiled {
                Some(q) => q,
                None => canvas_find::Query::new(&query, options)?,
            };
            let hits = fields.find(&compiled, cancel, deadline)?;
            Ok((compiled, hits))
        };
        if options.regex || snapshot.large {
            let mut job = Running::spawn(typing, cx, scan, Editor::finish_canvas_search);
            job.advance = after;
            self.running = Some(job);
        } else {
            let response = scan(
                &AtomicBool::new(false),
                Instant::now() + Duration::from_millis(500),
            );
            self.publish(editor.scene(), response, after);
        }
    }

    fn publish(&mut self, board: &Value, response: Response, after: Option<Hit>) {
        match response {
            Ok((query, hits)) => {
                self.compiled = Some(query);
                self.hits = hits;
            }
            Err(error) => {
                self.error = Some(error);
                return;
            }
        }
        self.overflow = self.hits.len() > LIMIT;
        self.hits.truncate(LIMIT);
        self.editable = self.hits.iter().filter(|h| !h.read_only).count();
        // After replacing a match, skip the newly inserted bytes, even if
        // the replacement itself contains the same search term.
        let index = after.map_or(0, |h| {
            let at = (h.index, h.field, h.range.end);
            self.hits
                .partition_point(|m| (m.index, m.field, m.range.start) < at)
        });
        self.activate(board, index);
    }

    fn activate(&mut self, board: &Value, index: usize) {
        self.active = if index < self.hits.len() { index } else { 0 };
        self.reveal = true;
        self.message = None;
        self.context.clear();
        self.suffix = None;
        let Some(hit) = self.hits.get(self.active) else {
            return;
        };
        let Some(source) = canvas_find::source(board, hit) else {
            return;
        };
        let from = source.ceil_char_boundary(hit.range.start.saturating_sub(35));
        let end =
            source.floor_char_boundary((hit.range.end + 60).min(source.len()).min(from + 220));
        if from > 0 {
            self.context.push('…')
        }
        self.context
            .push_str(&source[from..end].replace(['\r', '\n', '\t'], " "));
        if end < source.len() {
            self.context.push('…')
        }
        if hit.read_only {
            self.suffix = Some(
                if matches!(hit.field, Field::Cell(..)) && source.trim_start().starts_with('=') {
                    " · формула, только чтение"
                } else {
                    " · заблокировано"
                },
            );
        }
    }

    // Resolve only the chrome on render. The excerpt is still prepared once
    // per match, even if the user switches languages while the bar is open.
    pub(super) fn status(&self, board: &Value) -> String {
        if let Some(msg) = self.error {
            return crate::tr_owned(msg);
        }
        if self.overflow {
            return crate::tr_owned("Слишком много совпадений. Уточните запрос");
        }
        let mut result = match self.message {
            Some(Status::Label(label)) => crate::tr_owned(label),
            Some(Status::Replaced(count, skipped)) if skipped > 0 => crate::tr_format(
                "Заменено {count} · Пропущено {skipped}",
                &[
                    ("count", &count.to_string()),
                    ("skipped", &skipped.to_string()),
                ],
            ),
            Some(Status::Replaced(count, _)) => crate::tr_format(
                "Заменено {count} · Ctrl+Z",
                &[("count", &count.to_string())],
            ),
            None => String::new(),
        };
        let Some(hit) = self.hits.get(self.active) else {
            return result;
        };
        let el = &board["elements"][hit.index];
        let location = match hit.field {
            Field::Cell(r, c) => {
                let fallback = crate::tr("Таблица");
                let name = el["name"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&fallback);
                format!(
                    "{} · {}{}",
                    name.chars().take(24).collect::<String>(),
                    videron_map::legacy_table::column(c),
                    r + 1
                )
            }
            Field::Body(i) => {
                crate::tr_format("Текст · абзац {index}", &[("index", &(i + 1).to_string())])
            }
            Field::Text => crate::tr_owned("Текст"),
            Field::Label => crate::tr_owned("Подпись"),
        };
        if !result.is_empty() {
            result.push_str("   ·   ");
        }
        result.push_str(&location);
        if let Some(key) = self.suffix {
            result.push_str(&crate::tr(key));
        }
        result.push_str("   ");
        result.push_str(&self.context);
        result
    }

    fn focus(&self, replace: bool, w: &mut Window, cx: &mut Context<Editor>) {
        self.fields[usize::from(replace)].update(cx, |field, cx| field.focus_and_select(w, cx));
    }
}

impl Editor {
    fn finish_canvas_search(
        &mut self,
        token: &job::Token,
        response: Response,
        cx: &mut Context<Self>,
    ) {
        let Some(mut f) = self.state_mut().find.take() else {
            return;
        };
        if let Some(mut job) = Running::claim(&mut f.running, token, cx)
            && f.current(self, cx)
        {
            // The replacement or undo feedback was set after starting the scan.
            let message = f.message.take();
            f.publish(self.scene(), response, job.advance.take());
            f.message = message;
            cx.notify();
        }
        self.state_mut().find = Some(f);
    }

    pub(crate) fn open_canvas_find(
        &mut self,
        replace: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state().drag.is_some() || !crate::session::user_activity(cx) {
            return;
        }
        if self.state().find.is_none() {
            let seed = match &self.state().editing {
                Some(TextEdit::Body(_, child)) => {
                    let doc = &child.read(cx).doc;
                    if doc.anchor.row == doc.caret.row
                        && doc.anchor.byte.abs_diff(doc.caret.byte) <= 512
                    {
                        doc.selected()
                    } else {
                        String::new()
                    }
                }
                _ => String::new(),
            };
            let query = cx.new(|cx| {
                CaptionInput::single_line(seed, cx)
                    .placeholder("Найти на холсте")
                    .limit(2048)
            });
            let replacement = cx.new(|cx| {
                CaptionInput::single_line(String::new(), cx)
                    .placeholder("Заменить на")
                    .limit(4096)
            });
            let seed = query.read(cx).value();
            for (index, field) in [&query, &replacement].into_iter().enumerate() {
                cx.observe(field, move |v, field, cx| {
                    let Some(f) = v.state().find.as_ref() else {
                        return;
                    };
                    if f.fields[index] != field {
                        return;
                    }
                    if field.read(cx).composing() {
                        if index == 0 && !f.query.is_empty() {
                            let f = v.state_mut().find.as_mut().unwrap();
                            f.invalidate();
                            f.query.clear();
                            f.compiled = None;
                            f.snapshot = None;
                            cx.notify();
                        }
                        return;
                    }
                    let value = field.read(cx).value();
                    let previous = if index == 0 { &f.query } else { &f.replacement };
                    if *previous == value {
                        return;
                    }
                    let mut f = v.state_mut().find.take().unwrap();
                    f.message = None;
                    // A field edit now owns Ctrl+Z until the next successful replacement.
                    f.undo = 0;
                    f.redo = 0;
                    if index == 0 {
                        f.compiled = None;
                        f.query = value;
                        f.refresh(v, None, true, cx);
                    } else {
                        f.replacement = value;
                    }
                    v.state_mut().find = Some(f);
                    cx.notify()
                })
                .detach();
            }
            let cells = self.find_cells();
            self.finish_edit(w, cx);
            self.widgets.notice = None;
            let s = self.state_mut();
            s.files = false;
            s.styles = false;
            s.task = None;
            s.space = false;
            s.hand_watch = None;
            let mut f = Find::new(
                [query, replacement],
                s.camera,
                std::mem::take(&mut s.selection),
                seed,
            );
            f.cells = cells;
            f.refresh(self, None, false, cx);
            self.state_mut().find = Some(f);
        }
        let f = self.state_mut().find.as_mut().unwrap();
        f.reveal |= replace && !f.expanded;
        f.expanded |= replace;
        f.focus(replace && !f.query.is_empty(), w, cx);
        cx.notify();
    }

    pub(super) fn close_canvas_find(
        &mut self,
        restore: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dismiss_canvas_find(restore) {
            self.focus.focus(w, cx);
            cx.notify();
        }
    }

    pub(in crate::editor) fn dismiss_canvas_find(&mut self, restore: bool) -> bool {
        let Some(s) = &mut self.board else {
            return false;
        };
        let Some(f) = s.find.take() else { return false };
        if restore {
            s.camera = f.origin;
            s.selection = f.selection;
        } else {
            s.preserve_center = true;
        }
        true
    }

    pub(super) fn toggle_canvas_scope(&mut self, cx: &mut Context<Self>) {
        if let Some(mut f) = self.state_mut().find.take() {
            f.scoped = !f.scoped;
            f.refresh(self, None, false, cx);
            self.state_mut().find = Some(f);
            cx.notify();
        }
    }

    pub(super) fn toggle_canvas_find(&mut self, option: Toggle, cx: &mut Context<Self>) {
        if let Some(mut f) = self.state_mut().find.take() {
            option.apply(&mut f.options);
            f.compiled = None;
            f.refresh(self, None, false, cx);
            self.state_mut().find = Some(f);
            cx.notify();
        }
    }

    pub(super) fn find_step(&mut self, back: bool, cx: &mut Context<Self>) {
        if !self
            .state()
            .find
            .as_ref()
            .is_some_and(|f| !f.pending() && f.current(self, cx))
            || crate::session::pending(cx)
        {
            return;
        }
        let Some(mut f) = self.state_mut().find.take() else {
            return;
        };
        f.history.remember(false, &f.query);
        let n = f.hits.len();
        if n > 0 {
            let next = if back {
                (f.active + n - 1) % n
            } else {
                (f.active + 1) % n
            };
            f.activate(self.scene(), next);
        }
        self.state_mut().find = Some(f);
        cx.notify();
    }

    pub(super) fn replace_on_canvas(&mut self, all: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mut f) = self.state_mut().find.take() else {
            return;
        };
        if let Some(hit) = f.hits.get(f.active)
            && !f.pending()
            && f.current(self, cx)
            && f.fields[1].read(cx).as_str() == f.replacement
            && crate::session::user_activity(cx)
            && !f.overflow
            && let Some(compiled) = &f.compiled
            && f.editable > 0
            && (all || !hit.read_only)
            && !f.fields.iter().any(|e| e.read(cx).composing())
        {
            let targets = if all {
                f.hits.as_slice()
            } else {
                std::slice::from_ref(hit)
            };
            let mut board = self.scene().clone();
            match compiled.replace_with_case(&mut board, targets, &f.replacement, f.preserve_case) {
                Err(msg) => f.message = Some(Status::Label(msg)),
                Ok(result) if result.count > 0 => {
                    frames::fit_replacements(&mut board, self.scene(), targets, self.pal, w);
                    let after = (!all).then(|| {
                        let mut h = hit.clone();
                        h.range.end = result.next.unwrap_or(h.range.end);
                        h
                    });
                    self.commit_board(board, vec![], None, cx);
                    f.history.remember_both(&f.query, &f.replacement);
                    f.undo += 1;
                    f.redo = 0;
                    f.refresh(self, after, false, cx);
                    f.message = Some(Status::Replaced(result.count, result.skipped));
                }
                Ok(result) if result.skipped > 0 => {
                    f.message = Some(Status::Label(
                        "Проверьте длину текста и начало ячейки со знаком =",
                    ))
                }
                Ok(_) => f.message = Some(Status::Label("Без изменений")),
            }
        }
        self.state_mut().find = Some(f);
        cx.notify();
    }

    pub(super) fn undo_from_toolbar(&mut self, redo: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(event) = self.doc.replay_location(redo) {
            cx.emit(event);
            return;
        }
        let owned = self
            .state()
            .find
            .as_ref()
            .is_some_and(|f| f.owns_undo(redo));
        if !owned {
            self.board_undo(redo, w, cx);
            return;
        }
        if !self.doc.can_undo(redo) {
            return;
        }
        let mut f = self.state_mut().find.take().unwrap();
        self.doc.undo(redo);
        self.changed(cx);
        if redo {
            f.redo -= 1;
            f.undo += 1;
        } else {
            f.undo -= 1;
            f.redo += 1;
        }
        f.refresh(self, None, false, cx);
        f.message = Some(Status::Label(if redo {
            "Замена повторена"
        } else {
            "Замена отменена"
        }));
        self.state_mut().find = Some(f);
    }

    // Wait until the search strip and toolbars have been laid out so the
    // sheet's origin and the viewport dimensions refer to the same frame.
    pub(super) fn reveal_canvas_find(&mut self, bounds: Bounds<Pixels>, w: &mut Window) {
        let (original, hit) = if let Some(f) = self.state_mut().find.as_mut() {
            if !std::mem::take(&mut f.reveal) {
                return;
            }
            let original = f.origin;
            let Some(hit) = f.hits.get(f.active).cloned() else {
                if f.query.is_empty() {
                    self.state_mut().camera = original;
                }
                return;
            };
            (original, hit)
        } else if self.reveal
            && let Some(hit) = self.destination.as_ref().and_then(|d| d.hit.clone())
        {
            self.reveal = false;
            (self.state().camera, hit)
        } else {
            return;
        };
        self.viewport = bounds;
        let Some((lo, hi)) = cm::bounds(self.scene(), &[hit.index]) else {
            return;
        };
        let available =
            (pos(bounds.bottom_right() - bounds.origin) - p(88., 104.)).max(p(32., 32.));
        let fit =
            |extent: Pos| (available.x / extent.x.max(1.)).min(available.y / extent.y.max(1.));
        let desired = original.zoom.max(1.);
        let camera = if fit(hi - lo) >= 0.72 {
            Camera {
                center: (lo + hi) * 0.5,
                zoom: desired.min(fit(hi - lo)),
            }
        } else {
            // A whole spreadsheet can be thousands of pixels tall. Fit its
            // active cell or text fragment at a readable scale instead.
            let (a, b) = self.find_bounds(&hit, w).unwrap_or((lo, hi));
            Camera {
                center: (a + b) * 0.5,
                zoom: desired.min(fit(b - a)).max(0.1),
            }
        };
        let s = self.state_mut();
        s.camera = camera;
        s.ready = true;
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_select_for_find(&mut self, indices: Vec<usize>) {
        self.state_mut().selection = indices;
    }
    #[cfg(feature = "screenshots")]
    pub(crate) fn check_canvas_find_error(&self) -> bool {
        self.state()
            .find
            .as_ref()
            .is_some_and(|f| f.error.is_some())
    }
    pub(crate) fn check_canvas_find(&self) -> Option<([Entity<CaptionInput>; 2], usize, usize)> {
        let f = self.state().find.as_ref()?;
        Some((f.fields.clone(), f.active, f.hits.len()))
    }
    #[cfg(feature = "screenshots")]
    pub(crate) fn check_canvas_screen(&self, world: Pos) -> Point<Pixels> {
        pt(self.screen(world))
    }
}
