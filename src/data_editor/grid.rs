//! A viewport onto the editor's one source document. The index is disposable.
//! Long-running work can only install its result in the originating session.
use super::*;
use videron_map::delimited::{self, Index, Operation as TableOp, ParseError};
mod input;
mod tools;
mod viewport;

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct View {
    row: usize,
    col: usize,
    // f32 no longer addresses individual pixels near the millionth row.
    top: f64,
    left: f64,
    keys: Vec<usize>,
    sort: Option<(usize, bool)>,
}
struct Editing {
    field: Entity<CaptionInput>,
    _blur: Subscription,
}
#[derive(Clone, Copy)]
enum Drag {
    Vertical(f32),
    Horizontal(f32),
}

#[derive(Default)]
pub(crate) struct Grid {
    pub(crate) header: bool,
    pub(super) active: bool,
    pub(super) view: View,
    pub(super) index: Option<Arc<Index>>,
    pub(super) error: Option<ParseError>,
    editing: Option<Editing>,
    comparing: bool,
    header_focus: bool,
    drag: Option<Drag>,
    bounds: Bounds<Pixels>,
    follow: Option<usize>,
    last_head: Option<usize>,
    pub(super) reveal: bool,
}
impl Grid {
    pub(super) fn local_escape(&self) -> bool {
        self.active && (self.comparing || self.header_focus || self.editing_cell())
    }
    pub(super) fn editing_cell(&self) -> bool {
        self.editing.is_some()
    }
    pub(super) fn new(header: bool) -> Self {
        Self {
            header,
            ..Self::default()
        }
    }
    pub(super) fn leave(&mut self) {
        self.index = None;
        self.drag = None;
        self.editing = None;
        self.header_focus = false;
        self.error = None;
        self.comparing = false;
    }
    pub(super) fn invalidate(&mut self) {
        self.leave();
        self.view = View::default();
        self.last_head = None;
        self.follow = None;
        self.reveal = true;
    }
    fn first(&self) -> usize {
        usize::from(self.header)
    }
    fn count(&self) -> usize {
        self.index
            .as_ref()
            .map_or(0, |t| t.rows().saturating_sub(self.first()))
    }
    fn clamp(&mut self) {
        let first = self.first();
        let Some(t) = &self.index else { return };
        let view = &mut self.view;
        if let Some(at) = self.follow.take() {
            (view.row, view.col) = t.at(at.min(t.source().len()));
            self.reveal = true;
        }
        view.row = view.row.max(first).min(t.rows().saturating_sub(1));
        view.col = view.col.min(t.cols().saturating_sub(1));
        view.keys.retain(|&col| col < t.cols());
        if view.sort.is_some_and(|(col, _)| col >= t.cols()) {
            view.sort = None;
        }
    }
    fn position(&self) -> Option<Range<usize>> {
        let t = self.index.as_ref()?;
        if t.rows() == 0 {
            return None;
        }
        Some(t.range(self.view.row, self.view.col))
    }
    fn title(&self, col: usize) -> String {
        if self.header
            && let Some(t) = &self.index
            && t.rows() > 0
        {
            let name = t.preview(0, col);
            if !name.trim().is_empty() {
                return name;
            }
        }
        let mut i = col + 1;
        let mut label = String::new();
        while i > 0 {
            i -= 1;
            label.insert(0, (b'A' + (i % 26) as u8) as char);
            i /= 26;
        }
        label
    }
    fn toggle(&mut self, c: usize) {
        match self.view.keys.binary_search(&c) {
            Ok(pos) => {
                self.view.keys.remove(pos);
            }
            Err(pos) => self.view.keys.insert(pos, c),
        }
    }
}

pub(super) fn parse_message(error: &ParseError) -> String {
    if !error.has_location() {
        return crate::tr_owned(error.reason());
    }
    crate::tr_format(
        "{error} в записи {record} (байт {offset})",
        &[
            ("error", &crate::tr(error.reason())),
            ("record", &(error.row + 1).to_string()),
            ("offset", &(error.offset + 1).to_string()),
        ],
    )
}

struct Ready {
    index: Arc<Index>,
    buffer: Option<Buffer>,
    sort: Option<(usize, bool)>,
    message: Option<StatusText>,
}
enum Failure {
    Parse(ParseError),
    Operation(&'static str),
}

impl Pane {
    pub(super) fn request_table(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(w, cx);
        if self.grid.active {
            return;
        }
        let format = match self.language.as_str() {
            "text" => {
                let mut end = self.buffer.len().min(32772);
                while !self.buffer.is_char_boundary(end) {
                    end -= 1;
                }
                delimited::detect(&self.buffer.slice(0..end))
            }
            "csv" => Some("csv"),
            "tsv" => Some("tsv"),
            _ => return,
        };
        if let Some(lang) = format {
            self.show_table(lang, cx);
        } else {
            self.menu = (self.menu != Some(Menu::Separator)).then_some(Menu::Separator);
            cx.notify();
        }
    }
    pub(super) fn show_table(&mut self, lang: &str, cx: &mut Context<Self>) {
        self.menu = None;
        self.job = None;
        self.dialog = None;
        self.search = Default::default();
        self.status = None;
        self.drag = None;
        self.marked = None;
        self.rows.clear();
        if self.language != lang {
            self.apply(
                0..0,
                String::new(),
                Some(lang.to_owned()),
                self.selection,
                cx,
            );
        }
        if self.grid.last_head != Some(self.selection.head) {
            self.grid.follow = Some(self.selection.head);
        }
        self.grid.active = true;
        self.build_table(None, cx);
    }
    pub(super) fn hide_table(&mut self, cx: &mut Context<Self>) {
        if !self.grid.active {
            return;
        }
        self.save_cell(cx);
        self.grid.last_head = Some(self.selection.head);
        self.grid.leave();
        self.grid.active = false;
        self.job = None;
        self.status = None;
        cx.notify();
    }
    pub(super) fn to_text(&mut self, select: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.save_cell(cx);
        let target = if select {
            self.grid
                .error
                .as_ref()
                .map(|e| e.offset..e.offset)
                .or_else(|| self.grid.position())
        } else {
            None
        };
        self.hide_table(cx);
        self.focus.focus(w, cx);
        if let Some(r) = target {
            self.jump(r, w, cx);
        }
    }
    pub(super) fn toggle_header(&mut self, cx: &mut Context<Self>) {
        if self.job.is_some() {
            return;
        }
        self.save_cell(cx);
        self.begin_change();
        let before = self.grid.view.clone();
        self.grid.header = !self.grid.header;
        self.grid.header_focus = false;
        self.grid.view.sort = None;
        self.grid.clamp();
        self.history.push(Edit {
            at: 0,
            removed: String::new(),
            inserted: String::new(),
            counterpart: None,
            header: Some([!self.grid.header, self.grid.header]),
            grid: Some(Box::new([before, self.grid.view.clone()])),
            before: self.selection,
            after: self.selection,
            format: [self.language.clone(), self.language.clone()],
            imported_name: None,
        });
        self.changed(cx);
    }
    fn sort_column(&mut self, column: usize, cx: &mut Context<Self>) {
        if self.job.is_some() {
            return;
        }
        self.save_cell(cx);
        self.grid.header_focus = true;
        self.grid.view.col = column;
        let descending = self.grid.view.sort == Some((column, false));
        self.build_table(Some(TableOp::Sort { column, descending }), cx);
    }
    fn deduplicate(&mut self, cx: &mut Context<Self>) {
        if self.job.is_some() {
            return;
        }
        self.save_cell(cx);
        self.grid.comparing = false;
        self.grid.header_focus = false;
        self.build_table(Some(TableOp::Unique(self.grid.view.keys.clone())), cx);
    }
    pub(super) fn build_table(&mut self, op: Option<TableOp>, cx: &mut Context<Self>) {
        let Some(sep) = (match self.language.as_str() {
            "csv" => Some(b','),
            "tsv" => Some(b'\t'),
            _ => None,
        }) else {
            self.grid.active = false;
            return;
        };
        let epoch = session::epoch(cx);
        let header = self.grid.header;
        let source = self.buffer.clone();
        let current = self.grid.index.clone();
        let label = match &op {
            None => "Чтение таблицы…",
            Some(TableOp::Sort { .. }) => "Сортировка…",
            Some(TableOp::Unique(_)) => "Поиск дубликатов…",
        };
        self.status = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let worker = cx.background_spawn(async move {
            let Some((index, op)) = current.zip(op) else {
                let t = Index::parse(source.text(), sep, &flag).map_err(Failure::Parse)?;
                return Ok(Ready {
                    index: Arc::new(t),
                    buffer: None,
                    sort: None,
                    message: None,
                });
            };
            let (sort, label) = match &op {
                TableOp::Sort { column, descending } => (
                    Some((*column, *descending)),
                    if *descending {
                        "По убыванию"
                    } else {
                        "По возрастанию"
                    },
                ),
                TableOp::Unique(_) => (None, "Дубликатов нет"),
            };
            let output = index
                .transform(header, op, &flag)
                .map_err(Failure::Operation)?;
            let Some(text) = output else {
                return Ok(Ready {
                    index,
                    buffer: None,
                    sort,
                    message: Some(label.into()),
                });
            };
            if text.len() > MAX {
                return Err(Failure::Operation("Документ превышает 32 МиБ"));
            }
            let next = Index::parse(text, sep, &flag).map_err(Failure::Parse)?;
            let message = if sort.is_some() {
                label.into()
            } else {
                StatusText::Count(
                    "Удалено повторов: {count}",
                    index.rows().saturating_sub(next.rows()),
                )
            };
            let buf = Buffer::from(next.source());
            Ok(Ready {
                index: Arc::new(next),
                buffer: Some(buf),
                sort,
                message: Some(message),
            })
        });
        let guard = cancel.clone();
        let task = cx.spawn(async move |view, cx| {
            let result = worker.await;
            let _ = view.update(cx, |v, cx| {
                if guard.load(Ordering::Acquire)
                    || !session::valid(epoch, cx)
                    || !v.grid.active
                    || v.job
                        .as_ref()
                        .is_none_or(|j| !Arc::ptr_eq(&j.cancel, &guard))
                {
                    return;
                }
                v.job = None;
                match result {
                    Ok(ready) => v.install_table(ready, cx),
                    Err(Failure::Parse(e)) => {
                        if v.grid.index.is_none() {
                            v.grid.error = Some(e);
                        } else {
                            v.status = Some(StatusText::Parse(e));
                        }
                    }
                    Err(Failure::Operation(e)) => v.status = Some(e.into()),
                }
                cx.notify();
            });
        });
        self.job = Some(Running {
            label,
            cancel,
            _task: task,
        });
        cx.notify();
    }
    fn install_table(&mut self, result: Ready, cx: &mut Context<Self>) {
        let before = self.grid.view.clone();
        self.grid.index = Some(result.index);
        if let Some(sort) = result.sort {
            self.grid.view.sort = Some(sort);
        }
        self.grid.clamp();
        if let Some(buffer) = result.buffer {
            self.begin_change();
            let previous = std::mem::replace(&mut self.buffer, buffer);
            self.grid.view.top = 0.;
            self.grid.view.row = self.grid.first();
            self.grid.clamp();
            let after = Selection::at(self.grid.position().map_or(0, |r| r.start));
            self.history.push(Edit {
                at: 0,
                removed: String::new(),
                inserted: String::new(),
                counterpart: Some(previous),
                header: None,
                grid: Some(Box::new([before, self.grid.view.clone()])),
                before: self.selection,
                after,
                format: [self.language.clone(), self.language.clone()],
                imported_name: None,
            });
            self.selection = after;
            self.changed(cx);
        }
        self.status = result.message;
    }
}

#[cfg(feature = "screenshots")]
impl Pane {
    pub(crate) fn grid_input(&self) -> Entity<CaptionInput> {
        self.grid
            .editing
            .as_ref()
            .expect("cell editor")
            .field
            .clone()
    }
    pub(crate) fn table_state(&self) -> (usize, usize, usize, Vec<usize>, Option<(usize, bool)>) {
        let s = &self.grid;
        assert!(s.active, "expected table view");
        assert!(s.error.is_none(), "{:?}", s.error);
        assert!(s.index.is_some(), "index not ready");
        (
            s.count(),
            s.view.row,
            s.view.col,
            s.view.keys.clone(),
            s.view.sort,
        )
    }
}

#[cfg(test)]
mod localization_tests {
    use super::{Index, StatusText};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn csv_diagnostic_relabels_location_only_for_malformed_records() {
        let error = |sep| {
            let input = "name,value\nЁ,\"open".to_owned();
            Index::parse(input, sep, &AtomicBool::new(false))
                .err()
                .unwrap()
        };
        let quoted = error(b',');
        let expected = format!(
            "Invalid quotation marks in record 2 (byte {})",
            quoted.offset + 1
        );
        let original = quoted.to_string();
        let status = StatusText::Parse(quoted);
        let mut language = crate::language_ui::State::default();
        language.start("en".to_owned());
        assert_eq!(status.label(), expected);
        let delimiter = error(b';');
        assert_eq!(
            StatusText::Parse(delimiter).label(),
            "Choose a comma or tab"
        );
        language.start("ru".to_owned());
        assert_eq!(status.label(), original);
    }
}
