use super::*;
use crate::ink_text::CaptionInput;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Menu {
    Source,
    Table,
}

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Close,
    Apply,
    Unlink,
    Toggle(Menu),
    Choose(Menu, usize),
    Move(isize, isize),
}

#[derive(Clone, Copy)]
pub(crate) enum Target {
    Note(usize, usize),
    Folder(usize),
    Grid(u64),
}

pub(super) struct Picker {
    pub id: String,
    pub area: bool,
    pub name: String,
    pub saved: bool,
    pub sources: Vec<(String, String)>,
    pub current: Option<usize>,
    pub entries: Vec<Entry>,
    pub index: Option<usize>,
    pub menu: Option<Menu>,
    pub fields: [Entity<CaptionInput>; 2],
    pub error: Option<&'static str>,
    pub row: usize,
    pub col: usize,
    pub rows: usize,
    pub cols: usize,
    pub anchor: Option<(usize, usize)>,
    pub dragging: bool,
    last_text: String,
    last_cell: Option<(usize, usize)>,
    delta: Pos,
    _watch: Vec<Subscription>,
}

fn title(s: &str) -> String {
    if s.trim().is_empty() {
        crate::tr_owned("Без названия")
    } else {
        s.to_owned()
    }
}
impl Picker {
    pub fn entry(&self) -> Option<&Entry> {
        self.entries.get(self.index?)
    }
    pub fn area_label(&self) -> &'static str {
        if self.area {
            "Прогресс на карте"
        } else {
            "График заметки"
        }
    }
    pub fn selected(&self, menu: Menu) -> Option<usize> {
        match menu {
            Menu::Source => self.current,
            Menu::Table => self.index,
        }
    }
    pub fn select_name(&self, menu: Menu, i: usize) -> String {
        match menu {
            Menu::Source => self.sources[i].1.clone(),
            Menu::Table => {
                let e = &self.entries[i];
                let name = title(&e.table.name);
                match e.block {
                    Some(b) if self.entries.len() > 1 => crate::tr_format(
                        "{name} · блок {index}",
                        &[("name", &name), ("index", &(b + 1).to_string())],
                    ),
                    _ => name,
                }
            }
        }
    }
    pub fn choice(&self, cx: &App) -> Result<(Binding, Option<usize>), &'static str> {
        let Some(entry) = self.entry() else {
            return Err(if self.sources.is_empty() && !self.saved {
                "Добавьте таблицу в заметку или на холст."
            } else if self.current.is_none() {
                "Источник недоступен. Выберите другую заметку."
            } else {
                "Выберите таблицу с данными."
            });
        };
        let range = model::parse_range(&self.fields[0].read(cx).value(), &entry.table, self.area)
            .ok_or(if self.area {
            "Укажите одну ячейку, например A1."
        } else {
            "Выберите одну строку или столбец, например A1:A5."
        })?;
        let goal = if self.area {
            Some(
                self.fields[1]
                    .read(cx)
                    .value()
                    .trim()
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite() && *n > 0.)
                    .ok_or("Цель должна быть больше нуля.")?,
            )
        } else {
            None
        };
        let source_id = self.sources[self.current.unwrap()].0.clone();
        Ok((
            Binding {
                source_id,
                table_id: entry.table_id.clone(),
                block_id: entry.block_id.clone(),
                range: range.text,
                goal,
            },
            entry.block,
        ))
    }
    pub fn update_range(&mut self, cx: &App) -> Option<model::Range> {
        let text = self.fields[0].read(cx).value();
        let range = model::parse_range(&text, &self.entry()?.table, self.area);
        if self.last_text != text {
            self.last_text = text;
            self.error = None;
            if let Some(r) = &range {
                self.anchor = Some((r.row, r.col));
                self.reveal(r.row, r.col);
            }
        }
        range
    }
    fn reveal(&mut self, row: usize, col: usize) {
        let Some(e) = self.entry() else { return };
        let (nr, nc) = (e.table.rows, e.table.cols);
        if row < self.row || row >= self.row + self.rows {
            self.row = row.min(nr.saturating_sub(self.rows));
        }
        if col < self.col || col >= self.col + self.cols {
            self.col = col.min(nc.saturating_sub(self.cols));
        }
    }
    pub fn shift(&mut self, r: isize, c: isize) {
        let Some(e) = self.entry() else { return };
        let (nr, nc) = (e.table.rows, e.table.cols);
        self.row = self
            .row
            .saturating_add_signed(r)
            .min(nr.saturating_sub(self.rows));
        self.col = self
            .col
            .saturating_add_signed(c)
            .min(nc.saturating_sub(self.cols));
    }
    fn choose(
        &mut self,
        menu: Menu,
        i: usize,
        store: &Store,
        w: &mut Window,
        cx: &mut Context<MapView>,
    ) {
        self.menu = None;
        self.error = None;
        match menu {
            Menu::Source => {
                let Some((id, _)) = self.sources.get(i) else {
                    return;
                };
                self.entries = store.public_note(id).map(model::tables).unwrap_or_default();
                self.current = Some(i);
                self.index = (!self.entries.is_empty()).then_some(0);
            }
            Menu::Table if i < self.entries.len() => self.index = Some(i),
            _ => return,
        }
        self.row = 0;
        self.col = 0;
        self.anchor = None;
        self.last_text.clear();
        let s = self
            .entry()
            .map(|e| model::suggested(e, self.area))
            .unwrap_or_default();
        self.fields[0].update(cx, |field, cx| field.set_display_value(&s, w, cx));
    }
}

impl MapView {
    pub(crate) fn open_metric(&mut self, target: Target, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_connect()
            || self.preview.is_some()
            || self.access.menu
            || self.archive.open
            || self.explorer.routes.open()
            || session::pending(cx)
            || self.drawing.editing()
        {
            return;
        }
        let Some(store) = self.io.store.as_ref() else {
            return;
        };
        let (area, id, name) = match target {
            Target::Note(page, i) => {
                let Some(n) = self.maps.get(page).and_then(|m| m.scene.nodes.get(i)) else {
                    return;
                };
                if n.locked || store.public_note(&n.id).is_none() {
                    return;
                }
                (false, n.id.clone(), title(&n.title))
            }
            Target::Folder(page) => {
                let Some(m) = self.maps.get(page).filter(|m| !m.id.is_empty()) else {
                    return;
                };
                (true, m.id.clone(), title(&m.title))
            }
            Target::Grid(id) => {
                let Some(g) = self.maps[self.idx].grids.iter().find(|g| g.id == id) else {
                    return;
                };
                (true, store.grid_metric_id(id), title(&g.title))
            }
        };
        if id.is_empty() {
            return;
        }
        let saved = store.metric(area, &id);
        let mut sources: Vec<_> = store
            .public_notes()
            .filter(|n| model::has_tables(n))
            .filter_map(|n| {
                Some((
                    n["id"].as_str()?.to_owned(),
                    title(n["title"].as_str().unwrap_or_default()),
                ))
            })
            .collect();
        sources.sort_by_cached_key(|s| s.1.to_lowercase());
        let current = if let Some(b) = &saved {
            sources.iter().position(|(id, _)| id == &b.source_id)
        } else {
            sources
                .iter()
                .position(|(source, _)| !area && source == &id)
                .or_else(|| (!sources.is_empty()).then_some(0))
        };
        let entries = current
            .and_then(|i| store.public_note(&sources[i].0))
            .map(model::tables)
            .unwrap_or_default();
        let index = if let Some(b) = &saved {
            model::source(&entries, b)
        } else {
            (!entries.is_empty()).then_some(0)
        };
        let range = saved
            .as_ref()
            .map(|s| s.range.clone())
            .or_else(|| index.map(|i| model::suggested(&entries[i], area)))
            .unwrap_or_default();
        let goal = saved
            .as_ref()
            .and_then(|s| s.goal)
            .unwrap_or(100.)
            .to_string()
            .replace('.', ",");
        let fields = [range, goal]
            .map(|s| cx.new(|cx| CaptionInput::single_line(s, cx).limit(32).compact(120.)));
        let watch = fields
            .iter()
            .map(|field| cx.observe(field, |_, _, cx| cx.notify()))
            .collect();
        self.cancel_drag();
        self.finish_board();
        self.sync_metrics();
        self.metrics.picker = Some(Picker {
            area,
            id,
            name,
            saved: saved.is_some(),
            sources,
            current,
            entries,
            index,
            menu: None,
            fields,
            error: None,
            row: 0,
            col: 0,
            rows: 6,
            cols: 6,
            anchor: None,
            dragging: false,
            last_text: String::new(),
            last_cell: None,
            delta: Pos::default(),
            _watch: watch,
        });
        self.assignment = None;
        self.tools = None;
        self.connect = None;
        self.notice = None;
        self.explorer.reading.reset();
        self.clear_hover(cx);
        self.space = false;
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(crate) fn metric_command(&mut self, cmd: Command, w: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.metrics.picker else {
            return;
        };
        if session::pending(cx) || self.io.blocked() || self.access.menu {
            return;
        }
        let Some(store) = self.io.store.as_mut() else {
            return;
        };
        self.focus.focus(w, cx);
        cx.notify();
        match cmd {
            Command::Close => self.metrics.picker = None,
            Command::Toggle(m) => {
                picker.menu = if picker.menu == Some(m) {
                    None
                } else {
                    Some(m)
                }
            }
            Command::Choose(m, i) => picker.choose(m, i, store, w, cx),
            Command::Move(r, c) => picker.shift(r, c),
            Command::Apply | Command::Unlink => {
                let (binding, block) = if matches!(cmd, Command::Apply) {
                    let Ok((b, block)) = picker.choice(cx) else {
                        return;
                    };
                    (Some(b), block)
                } else {
                    (None, None)
                };
                if self.metrics.revision != Some((store.metrics_revision(), self.board.revision()))
                {
                    self.metrics.picker = None;
                    self.notice = Some("Данные изменились. Откройте настройки заново");
                    return;
                }
                let revision = store.metrics_revision();
                let message = if binding.is_none() {
                    "Связь с таблицей удалена"
                } else if picker.area {
                    "Прогресс привязан к таблице"
                } else {
                    "График привязан к таблице"
                };
                if let Err(e) = store.set_metric(picker.area, &picker.id, binding, block) {
                    picker.error = Some(e);
                    return;
                }
                let changed = store.metrics_revision() != revision;
                self.metrics.picker = None;
                self.notice = Some(message);
                if changed {
                    self.schedule_save(cx);
                }
            }
        }
    }

    pub(crate) fn metric_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.metrics.picker else {
            return;
        };
        match k.key.as_str() {
            "escape" if d.menu.is_some() => {
                d.menu = None;
                cx.notify();
            }
            "escape" => self.metric_command(Command::Close, w, cx),
            "enter" if d.menu.is_none() && !d.fields.iter().any(|f| f.read(cx).composing()) => {
                self.metric_command(Command::Apply, w, cx)
            }
            "tab" if d.menu.is_none() => {
                let i = usize::from(d.area && d.fields[0].read(cx).focus_handle(cx).is_focused(w));
                d.fields[i].update(cx, |f, cx| f.focus_and_select(w, cx));
            }
            _ => return,
        }
        cx.stop_propagation();
        w.prevent_default();
    }

    pub(crate) fn metric_cell(
        &mut self,
        row: usize,
        col: usize,
        start: bool,
        shift: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = &mut self.metrics.picker else {
            return;
        };
        if d.menu.is_some() {
            return;
        }
        if start {
            self.focus.focus(w, cx);
            d.dragging = true;
            if !shift || d.anchor.is_none() {
                d.anchor = Some((row, col));
            }
        } else if !d.dragging || d.last_cell == Some((row, col)) {
            return;
        }
        d.last_cell = Some((row, col));
        let (a, b) = if d.area {
            (row, col)
        } else {
            d.anchor.unwrap_or((row, col))
        };
        let (row, col) = if row.abs_diff(a) >= col.abs_diff(b) {
            (row, b)
        } else {
            (a, col)
        };
        let mut text = model::address(a, b);
        if (row, col) != (a, b) {
            text.push(':');
            text.push_str(&model::address(row, col));
        }
        d.last_text = text.clone();
        d.error = None;
        d.fields[0].update(cx, |f, cx| f.set_display_value(&text, w, cx));
        cx.notify();
    }
    pub(super) fn metric_scroll(
        &mut self,
        e: &ScrollEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = &mut self.metrics.picker else {
            return;
        };
        let mut delta = pos(e.delta.pixel_delta(px(28.)));
        if e.modifiers.shift && delta.x == 0. {
            delta = p(delta.y, 0.)
        }
        d.delta = d.delta - delta;
        let (r, c) = ((d.delta.y / 24.) as isize, (d.delta.x / 24.) as isize);
        d.delta = d.delta - p(c as f32 * 24., r as f32 * 24.);
        if r != 0 || c != 0 {
            d.shift(r, c);
            cx.notify()
        }
        cx.stop_propagation();
    }
}
