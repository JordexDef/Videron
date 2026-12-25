//! Native data editor. The map only receives committed edits. Scrolling and
//! selection keep byte positions in the source, including mixed line endings.
use crate::{
    draw::{DARK, Palette},
    ink_text::CaptionInput,
    session,
    session_panel::control,
};
use gpui::{prelude::*, *};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    ops::Range,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use videron_map::{
    data_buffer::Buffer,
    data_ops::{self, Operation},
};

mod actions;
mod grid;
mod input;
mod paint;
mod search;
mod terminal;
mod toolbar;

const FORMATS: [(&str, &str); 11] = [
    ("text", "Текст"),
    ("csv", "CSV"),
    ("tsv", "TSV"),
    ("json", "JSON"),
    ("jsonl", "JSON Lines"),
    ("javascript", "JavaScript"),
    ("typescript", "TypeScript"),
    ("python", "Python"),
    ("sql", "SQL"),
    ("html", "HTML"),
    ("css", "CSS"),
];
const MAX: usize = 32 * 1024 * 1024;
const ROW: f32 = 22.;
const FONT_SIZE: f32 = 14.;
const PAD: f32 = 12.;
const MAX_HISTORY: usize = 256;

pub(crate) struct Edited;
impl EventEmitter<Edited> for Pane {}

#[derive(Default, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Selection {
    anchor: usize,
    head: usize,
}
impl Selection {
    fn at(i: usize) -> Self {
        Self { anchor: i, head: i }
    }
    fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.head.max(self.anchor)
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct Edit {
    at: usize,
    removed: String,
    inserted: String,
    before: Selection,
    after: Selection,
    format: [String; 2],
    imported_name: Option<String>,
    // A table reorder swaps persistent roots. Keep a single counterpart, not
    // two flattened copies of a potentially multi-million-record document.
    counterpart: Option<Buffer>,
    header: Option<[bool; 2]>,
    grid: Option<Box<[grid::View; 2]>>,
}
impl Edit {
    fn weight(&self) -> usize {
        self.removed.len() + self.inserted.len() + self.counterpart.as_ref().map_or(0, Buffer::len)
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
struct History {
    #[serde(skip)]
    placements: crate::editor_location::Marks,
    back: VecDeque<Edit>,
    forward: Vec<Edit>,
    weight: usize,
}
impl History {
    fn push(&mut self, edit: Edit) {
        self.placements.edit(self.back.len());
        self.forward.clear();
        self.weight += edit.weight();
        self.back.push_back(edit);
        // A common workflow is sort, remove duplicates, then undo both.
        // Keep those two roots even for tables close to the document limit.
        let min_keep = if self
            .back
            .iter()
            .rev()
            .take(2)
            .all(|e| e.counterpart.is_some())
        {
            2
        } else {
            1
        };
        while self.back.len() > MAX_HISTORY || (self.back.len() > min_keep && self.weight > MAX) {
            self.placements.trim();
            self.weight -= self.back.pop_front().unwrap().weight();
        }
    }
}
#[derive(Serialize, Deserialize)]
pub(crate) struct Saved {
    history: History,
    digest: [u8; 32],
    selection: Selection,
    scroll: (f64, f32),
    table: Option<grid::View>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Format,
    Lines,
    Separator,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Dialog {
    Find,
    Replace,
    Line,
}

struct Running {
    label: &'static str,
    cancel: Arc<AtomicBool>,
    _task: Task<()>,
}
impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
// Workers return UI keys and counts. Only the foreground window has the
// current dictionary, and the language can change while a job runs.
enum StatusText {
    Plain(String),
    Parse(videron_map::delimited::ParseError),
    Count(&'static str, usize),
}
impl From<&str> for StatusText {
    fn from(text: &str) -> Self {
        Self::Plain(text.to_owned())
    }
}
impl StatusText {
    fn label(&self) -> String {
        match self {
            Self::Plain(text) => crate::tr_owned(text),
            Self::Parse(error) => grid::parse_message(error),
            Self::Count(key, n) => crate::tr_format(key, &[("count", &n.to_string())]),
        }
    }
}
pub(crate) struct Pane {
    pub(crate) buffer: Buffer,
    pub(crate) chrome: crate::focus_mode::Chrome,
    pub(crate) language: String,
    pub(crate) grid: grid::Grid,
    focus: FocusHandle,
    palette: Palette,
    width: f32,
    bounds: Bounds<Pixels>,
    selection: Selection,
    marked: Option<Range<usize>>,
    column: Option<usize>,
    history: History,
    // Local to the active editor. A reopened tab always starts a new typing run.
    last_typed: Option<std::time::Instant>,
    pending: Option<(Buffer, Selection, String, bool)>,
    pub(crate) proposed_title: Option<(String, String)>,
    scroll: (f64, f32),
    reveal: bool,
    rows: Vec<paint::Row>,
    longest: f32,
    drag: Option<paint::Drag>,
    menu: Option<Menu>,
    dialog: Option<Dialog>,
    query: Entity<CaptionInput>,
    replacement: Entity<CaptionInput>,
    search: search::Search,
    status: Option<StatusText>,
    job: Option<Running>,
    terminal: Option<Entity<terminal::Terminal>>,
}
fn source(note: &serde_json::Value) -> (&str, &str) {
    (
        note["dataText"].as_str().unwrap_or_default(),
        note["dataLanguage"].as_str().unwrap_or("text"),
    )
}
impl Pane {
    pub fn new(
        note: &serde_json::Value,
        focus: FocusHandle,
        palette: Palette,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Self {
        let (text, language) = source(note);
        let query = cx.new(|cx| CaptionInput::single_line(String::new(), cx).placeholder("Найти"));
        let replacement =
            cx.new(|cx| CaptionInput::single_line(String::new(), cx).placeholder("Заменить на"));
        cx.observe(&query, |v, _, cx| v.query_changed(cx)).detach();
        Self {
            buffer: Buffer::from(text),
            chrome: Default::default(),
            language: language.into(),
            grid: grid::Grid::new(note["dataHasHeader"].as_bool().unwrap_or(true)),
            focus,
            palette,
            width,
            bounds: Default::default(),
            selection: Default::default(),
            marked: None,
            column: None,
            history: Default::default(),
            last_typed: None,
            pending: None,
            proposed_title: None,
            scroll: (0., 0.),
            reveal: true,
            rows: Vec::new(),
            longest: 0.,
            drag: None,
            menu: None,
            dialog: None,
            query,
            replacement,
            search: Default::default(),
            status: None,
            job: None,
            terminal: None,
        }
    }
    pub fn resize(&mut self, p: Palette, width: f32, cx: &mut Context<Self>) {
        if p.bg != self.palette.bg || width != self.width {
            self.palette = p;
            self.width = width;
            if let Some(term) = &self.terminal {
                term.update(cx, |t, cx| t.resize(width, p, cx));
            }
            cx.notify();
        }
    }
    pub(crate) fn pinned_tools(&self) -> Option<bool> {
        if self.dialog.is_some() || self.grid.editing_cell() {
            return Some(false);
        }
        self.menu.map(|_| self.chrome.top() > 0.)
    }
    pub(crate) fn sync_placements(&mut self, heads: [Option<u64>; 2], cx: &mut Context<Self>) {
        if self.history.placements.sync(heads) {
            cx.notify();
        }
    }
    pub(crate) fn placement_boundary(&mut self, token: u64) {
        self.last_typed = None;
        self.history.forward.clear();
        self.history
            .placements
            .record(self.history.back.len(), token);
    }

    pub(crate) fn placement_at(&self, token: u64) -> bool {
        self.history.placements.at(self.history.back.len(), token)
    }

    pub(crate) fn placement_replayed(&mut self, token: u64, redo: bool) {
        self.last_typed = None;
        self.history.placements.replayed(token, redo);
    }

    pub(crate) fn composing_text(&self) -> bool {
        self.marked.is_some()
    }
    pub(crate) fn local_escape(&self) -> bool {
        self.menu.is_some()
            || self.dialog.is_some()
            || self.job.is_some()
            || self.grid.local_escape()
            || self.drag.is_some()
    }
    pub(crate) fn delay_sync(&self) -> bool {
        self.has_pending()
            || self.job.is_some()
            || self.terminal.is_some()
            || self.marked.is_some()
            || self.grid.editing_cell()
    }
    pub(crate) fn has_pending(&self) -> bool {
        self.pending.is_some()
    }
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.last_typed = None;
        self.end_python(cx);
        self.grid.leave();
        self.job = None;
        self.drag = None;
        self.marked = None;
        self.menu = None;
        self.dialog = None;
        self.search = Default::default();
        self.rows.clear();
        cx.notify();
    }
    pub fn matches(&self, n: &serde_json::Value) -> bool {
        let (s, lang) = source(n);
        n["type"] == "data"
            && lang == self.language
            && n["dataHasHeader"].as_bool().unwrap_or(true) == self.grid.header
            && self.buffer.range_eq(0..self.buffer.len(), s)
    }
    fn digest(&self) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(self.language.as_bytes());
        h.update([0, self.grid.header as u8]);
        self.buffer
            .for_each_chunk(|chunk| h.update(chunk.as_bytes()));
        h.finalize().into()
    }
    pub fn snapshot(&self) -> Saved {
        Saved {
            history: self.history.clone(),
            digest: self.digest(),
            selection: self.selection,
            scroll: self.scroll,
            table: self.grid.active.then(|| self.grid.view.clone()),
        }
    }
    pub fn restore(&mut self, saved: Saved) -> bool {
        if saved.digest != self.digest() {
            return false;
        }
        self.history = saved.history;
        self.selection = saved.selection;
        self.scroll = saved.scroll;
        if let Some(view) = saved.table {
            self.grid.active = true;
            self.grid.view = view;
        }
        self.reveal = false;
        true
    }
    pub fn jump(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) -> bool {
        self.last_typed = None;
        if r.end > self.buffer.len()
            || r.start > r.end
            || !self.buffer.is_char_boundary(r.start)
            || !self.buffer.is_char_boundary(r.end)
        {
            return false;
        }
        self.hide_table(cx);
        self.focus.focus(w, cx);
        self.selection = Selection {
            anchor: r.start,
            head: r.end,
        };
        self.scroll.0 = (self.buffer.line_of(r.start).saturating_sub(4)) as f64 * ROW as f64;
        self.reveal = true;
        cx.notify();
        true
    }
    pub fn accepted(&mut self, renamed: bool) {
        if let Some((from, name)) = self.proposed_title.take()
            && renamed
            && from.is_empty()
            && let Some(edit) = self.history.back.back_mut()
        {
            edit.imported_name = Some(name);
        }
        self.pending = None;
    }
    pub fn rejected(&mut self, reason: &str, cx: &mut Context<Self>) {
        self.last_typed = None;
        self.proposed_title = None;
        if let Some((buf, sel, lang, header)) = self.pending.take() {
            self.grid.header = header;
            self.grid.invalidate();
            self.buffer = buf;
            self.selection = sel;
            self.language = lang;
            if self.language != "python" {
                self.end_python(cx);
            }
            self.history = Default::default();
            self.marked = None;
            self.reveal = true;
            self.start_search(cx);
        }
        self.status = Some(reason.into());
        cx.notify();
    }
    fn begin_change(&mut self) {
        self.last_typed = None;
        self.job = None;
        self.longest = 0.;
        self.marked = None;
        self.status = None;
        self.column = None;
        if self.pending.is_none() {
            self.pending = Some((
                self.buffer.clone(),
                self.selection,
                self.language.clone(),
                self.grid.header,
            ));
        }
    }
    fn changed(&mut self, cx: &mut Context<Self>) {
        if self.language != "python" {
            self.end_python(cx);
        }
        if !self.grid.active {
            self.grid.invalidate();
        }
        self.reveal = true;
        self.start_search(cx);
        cx.emit(Edited);
        cx.notify();
    }
    fn apply(
        &mut self,
        range: Range<usize>,
        inserted: String,
        format: Option<String>,
        after: Selection,
        cx: &mut Context<Self>,
    ) -> bool {
        if range.start > range.end
            || range.end > self.buffer.len()
            || !self.buffer.is_char_boundary(range.start)
            || !self.buffer.is_char_boundary(range.end)
        {
            return false;
        }
        if self.buffer.len() - range.len() + inserted.len() > MAX {
            self.status = Some("Документ превышает 32 МиБ".into());
            cx.notify();
            return false;
        }
        let lang = format.unwrap_or_else(|| self.language.clone());
        if lang == self.language && self.buffer.range_eq(range.clone(), &inserted) {
            self.selection = after;
            self.reveal = true;
            cx.notify();
            return false;
        }
        self.begin_change();
        let removed = self.buffer.slice(range.clone()).into_owned();
        let at = range.start;
        if !range.is_empty() || !inserted.is_empty() {
            self.buffer.replace(range, &inserted);
        }
        let old = std::mem::replace(&mut self.language, lang);
        self.history.push(Edit {
            at,
            removed,
            inserted,
            format: [old, self.language.clone()],
            imported_name: None,
            grid: None,
            counterpart: None,
            header: None,
            before: self.selection,
            after,
        });
        self.selection = after;
        self.changed(cx);
        true
    }
    fn insert(&mut self, text: &str, cx: &mut Context<Self>) {
        let range = self.selection.range();
        let after = Selection::at(range.start + text.len());
        self.apply(range, text.into(), None, after, cx);
    }
    fn undo(&mut self, redo: bool, cx: &mut Context<Self>) {
        self.last_typed = None;
        let Some(mut edit) = (if redo {
            self.history.forward.pop()
        } else {
            self.history.back.pop_back()
        }) else {
            return;
        };
        let (from, to) = if redo {
            (&edit.removed, &edit.inserted)
        } else {
            (&edit.inserted, &edit.removed)
        };
        let end = edit.at + from.len();
        if end > self.buffer.len() || !self.buffer.range_eq(edit.at..end, from) {
            self.status = Some("Текст изменился. Отмена недоступна".into());
            cx.notify();
            return;
        }
        let weight = edit.weight();
        self.begin_change();
        let mut existing = None;
        if let Some(header) = edit.header {
            self.grid.header = header[usize::from(redo)];
            existing = self.grid.index.take();
        } else if let Some(buffer) = edit.counterpart.as_mut() {
            std::mem::swap(buffer, &mut self.buffer);
        } else {
            self.buffer.replace(edit.at..end, to);
        }
        self.grid.invalidate();
        if self.grid.active
            && let Some(view) = &edit.grid
        {
            self.grid.view = view[usize::from(redo)].clone();
            self.grid.reveal = false;
            self.grid.index = existing;
        }
        if let Some(name) = &edit.imported_name {
            self.proposed_title = Some(if redo {
                (String::new(), name.clone())
            } else {
                (name.clone(), String::new())
            });
        }
        self.language = edit.format[usize::from(redo)].clone();
        if !matches!(self.language.as_str(), "csv" | "tsv") {
            self.grid.active = false;
        }
        if redo {
            self.selection = edit.after;
            self.history.weight += edit.weight();
            self.history.back.push_back(edit);
        } else {
            self.selection = edit.before;
            self.history.weight -= weight;
            self.history.forward.push(edit);
        }
        self.changed(cx);
    }
    fn cancel(&mut self, cx: &mut Context<Self>) -> bool {
        if self.job.take().is_none() {
            return false;
        }
        if self.grid.active && self.grid.index.is_none() {
            self.hide_table(cx);
        }
        self.status = Some("Действие отменено".into());
        cx.notify();
        true
    }
}

#[cfg(feature = "screenshots")]
impl Pane {
    pub(crate) fn check_position(&self) -> (Range<usize>, usize, usize) {
        (
            self.selection.range(),
            self.rows.len(),
            self.buffer.line_of(self.selection.head),
        )
    }
    pub(crate) fn check_input(&self, replace: bool) -> Entity<CaptionInput> {
        if replace {
            self.replacement.clone()
        } else {
            self.query.clone()
        }
    }
    pub(crate) fn check_idle(&self) -> bool {
        self.job.is_none() && self.search.task.is_none()
    }
    pub(crate) fn check_sort(&mut self, cx: &mut Context<Self>) {
        self.transform(Operation::Ascending, cx)
    }
    pub(crate) fn check_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.file(path, cx)
    }
}
