//! Transient commands for the map headers. Editing a name or choosing
//! a destination never mutates the board until the user confirms.
use super::*;
use crate::{
    grid_ui::{Geometry, Handle},
    ink_text::CaptionInput,
};
use videron_map::{board::Command, grid::Grid};

mod grid_form;
pub(crate) use grid_form::{DEFAULT_COLOR, swatches};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Grid,
    Create,
    Title,
    Menu(usize),
    Insert(usize),
    Rename(usize),
    Remove(usize),
}

struct Destination {
    column: Option<usize>,
    rows: usize,
}

pub(super) struct Popup {
    mode: Mode,
    form: Option<grid_form::Form>,
    // Stage names may repeat. Never apply a stale index to another track.
    page: usize,
    original: Option<Grid>,
    anchor: Pos,
    pub input: Option<Entity<CaptionInput>>,
    pub stages: Option<Entity<CaptionInput>>,
    pub error: Option<&'static str>,
    choices: Vec<Destination>,
    cursor: usize,
    scroll: ScrollHandle,
    _watch: Vec<Subscription>,
}

const WIDTH: f32 = 344.;
const ROW: f32 = 34.;
const VISIBLE: usize = 6;
const MAX: usize = 100;

fn stage_actions(g: &Grid, i: usize) -> [(&'static str, Mode, bool); 4] {
    [
        ("Переименовать", Mode::Rename(i), true),
        ("Вставить слева", Mode::Insert(i), g.cols < MAX),
        ("Вставить справа", Mode::Insert(i + 1), g.cols < MAX),
        (
            if g.cols == 1 {
                "Последний этап"
            } else if g.stage_count(i) > 0 {
                "Удалить этап…"
            } else {
                "Удалить пустой этап"
            },
            Mode::Remove(i),
            g.cols > 1,
        ),
    ]
}

fn next_available(key: &str, cursor: usize, len: usize, enabled: impl Fn(usize) -> bool) -> usize {
    // Both menus always have a safe fallback (Rename or Move to map).
    let index = match key {
        "home" => (0..len).find(|&i| enabled(i)),
        "end" => (0..len).rfind(|&i| enabled(i)),
        "up" => (1..=len)
            .map(|d| (cursor + len - d) % len)
            .find(|&i| enabled(i)),
        _ => (1..=len).map(|d| (cursor + d) % len).find(|&i| enabled(i)),
    };
    index.unwrap_or(cursor)
}

fn destinations(g: &Grid, from: usize) -> (Vec<Destination>, usize) {
    let mut list: Vec<_> = (0..g.cols)
        .filter(|&i| i != from)
        .map(|i| Destination {
            column: Some(i),
            rows: g.rows_after_merge(from, i),
        })
        .collect();
    // Prefer the nearest viable neighbour, on the right in a tie.
    let cursor = list
        .iter()
        .enumerate()
        .filter(|(_, d)| d.rows <= MAX)
        .min_by_key(|(_, d)| {
            let i = d.column.unwrap();
            (i.abs_diff(from), i < from)
        })
        .map_or(list.len(), |(i, _)| i);
    list.push(Destination {
        column: None,
        rows: g.rows,
    });
    (list, cursor)
}

fn initial_stages(raw: &str) -> board::Result<Vec<String>> {
    let names = raw
        .split(',')
        .take(MAX + 1)
        .map(board::stage_name)
        .collect::<board::Result<Vec<_>>>()?;
    if names.len() > MAX {
        return Err("В дорожке может быть до 100 этапов");
    }
    Ok(names)
}

impl Popup {
    fn new(
        mode: Mode,
        page: usize,
        original: Option<Grid>,
        anchor: Pos,
        dark: bool,
        w: &mut Window,
        cx: &mut Context<MapView>,
    ) -> Self {
        let field = |value: String, cx: &mut Context<MapView>| {
            cx.new(|cx| {
                let mut input = CaptionInput::single_line(value, cx);
                if mode == Mode::Grid {
                    input = input.placeholder("Название · необязательно");
                }
                input.dark = dark;
                input
            })
        };
        let mut choices = Vec::new();
        let mut cursor = 0;
        let mut stages = None;
        let form = (mode == Mode::Grid).then(|| grid_form::Form::new(original.as_ref(), dark, cx));
        let input = match mode {
            Mode::Grid => Some(
                original
                    .as_ref()
                    .map(|g| g.title.clone())
                    .unwrap_or_default(),
            ),
            Mode::Create => {
                stages = Some(field(crate::tr_owned("Идеи, В работе, Готово"), cx));
                Some(crate::tr_owned("Задачи"))
            }
            Mode::Title => Some(original.as_ref().unwrap().title.clone()),
            Mode::Rename(col) => Some(original.as_ref().unwrap().stages[col].clone()),
            Mode::Insert(gap) => Some(crate::tr_format(
                "Этап {index}",
                &[("index", &(gap + 1).to_string())],
            )),
            Mode::Menu(_) => None,
            Mode::Remove(from) => {
                (choices, cursor) = destinations(original.as_ref().unwrap(), from);
                None
            }
        }
        .map(|s| field(s, cx));
        let scroll = ScrollHandle::new();
        if let Some(form) = &form
            && original.is_some()
        {
            form.focus_step(w, cx);
        } else if let Some(editor) = &input {
            editor.read(cx).focus_handle(cx).focus(w, cx);
        } else if choices.get(cursor).is_some_and(|d| d.column.is_some()) {
            scroll.scroll_to_item(cursor);
        }
        let watch = input
            .iter()
            .chain(&stages)
            .chain(form.iter().flat_map(|f| f.fields.iter()))
            .map(|editor| {
                let mut value = editor.read(cx).value();
                cx.observe(editor, move |view, field, cx| {
                    let text = field.read(cx).as_str();
                    if value != text
                        && let Some(popup) = view.stage_popup.as_mut()
                    {
                        text.clone_into(&mut value);
                        popup.error = None;
                    }
                    cx.notify();
                })
            })
            .collect();
        Self {
            _watch: watch,
            mode,
            form,
            page,
            original,
            anchor,
            input,
            stages,
            error: None,
            choices,
            cursor,
            scroll,
        }
    }

    pub fn column(&self) -> Option<usize> {
        match self.mode {
            Mode::Rename(i) | Mode::Remove(i) | Mode::Menu(i) => Some(i),
            _ => None,
        }
    }
    pub fn gap(&self) -> Option<usize> {
        if let Mode::Insert(i) = self.mode {
            Some(i)
        } else {
            None
        }
    }

    fn width(&self) -> f32 {
        if matches!(self.mode, Mode::Menu(_)) {
            212.
        } else {
            WIDTH
        }
    }
    pub fn origin(&self, w: &Window) -> Pos {
        let window = w.viewport_size();
        let width = self.width();
        let height = match self.mode {
            Mode::Menu(_) => 146.,
            Mode::Create => 274.,
            Mode::Remove(_) => 158. + ROW * self.choices.len().min(VISIBLE) as f32,
            _ => 166.,
        };
        let x = self
            .anchor
            .x
            .min(f32::from(window.width) - width - 10.)
            .max(10.);
        let y = if self.anchor.y + height <= f32::from(window.height) - 8. {
            self.anchor.y
        } else {
            (self.anchor.y - height - 38.).max(8.)
        };
        p(x, y)
    }
    fn select(&mut self, i: usize) {
        if self.choices.get(i).is_some_and(|d| d.rows <= MAX) {
            self.cursor = i;
            if self.choices[i].column.is_some() {
                self.scroll.scroll_to_item(i);
            }
        }
    }
    fn command(&self, center: Pos, cx: &App) -> board::Result<Command> {
        let text = || self.input.as_ref().unwrap().read(cx).value();
        if let Some(form) = &self.form {
            return form.command(&text(), self.original.as_ref(), center, cx);
        }
        if self.mode == Mode::Create {
            let names = self.stages.as_ref().unwrap().read(cx).value();
            return Ok(Command::Track {
                center,
                title: board::grid_name(&text())?,
                stages: initial_stages(&names)?,
                rows: 4,
            });
        }
        let g = self.original.as_ref().unwrap();
        Ok(match self.mode {
            Mode::Title => Command::RenameGrid(g.id, text()),
            Mode::Rename(i) => Command::RenameStage(g.id, i, text()),
            Mode::Insert(gap) => Command::InsertStage(g.id, gap, text()),
            Mode::Remove(i) => Command::DeleteStage(g.id, i, self.choices[self.cursor].column),
            _ => unreachable!(),
        })
    }
}

impl MapView {
    // Opening a menu temporarily highlights the addressed grid. Dismissing it
    // restores the selection without adding an undo record.
    pub(super) fn visible_grid(&self) -> Option<u64> {
        self.stage_popup
            .as_ref()
            .and_then(|popup| popup.original.as_ref())
            .map(|g| g.id)
            .or(self.selected_grid)
    }

    pub(super) fn stage_toolbar(&mut self, a: Action, w: &mut Window, cx: &mut Context<Self>) {
        let anchor = self.center(w)
            + p(
                self.extent(w).x * 0.5 - WIDTH - 16.,
                62. - self.extent(w).y * 0.5,
            );
        if matches!(a, Action::NewTrack) {
            self.open_stage(Mode::Create, None, anchor, w, cx);
            return;
        }
        let Some(g) = self.maps[self.idx]
            .grids
            .iter()
            .find(|g| Some(g.id) == self.selected_grid)
        else {
            return;
        };
        let mode = if matches!(a, Action::NameGrid) {
            Mode::Title
        } else if !g.stages.is_empty() && g.cols < MAX {
            Mode::Insert(g.cols)
        } else {
            return;
        };
        self.open_stage(mode, Some(g.clone()), anchor, w, cx);
    }

    pub(super) fn stage_click(
        &mut self,
        at: Pos,
        e: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.drawing.editing()
            || self.grid_drag.is_some()
            || self.draft.is_some()
            || self.scene().active()
        {
            return false;
        }
        let Some(hit) = self.grid_hit(at) else {
            return false;
        };
        let Some(g) = self.maps[self.idx].grids.iter().find(|g| g.id == hit.id) else {
            return false;
        };
        let geo = Geometry::new(g, self.scene().camera);
        let right = e.button == MouseButton::Right;
        if right && hit.column.is_none() && hit.handle.is_some() {
            self.grid_settings(Some(hit.id), Some(self.scene().camera.world(at)), w, cx);
            return true;
        }
        let (mode, anchor) = if let Some(gap) = hit.insert {
            (Mode::Insert(gap), geo.plus(gap) + p(-32., 14.))
        } else if let Some(i) = hit.column {
            let mode = if right || hit.menu {
                Mode::Menu(i)
            } else if e.click_count == 2 && hit.handle == Some(Handle::Move) {
                Mode::Rename(i)
            } else {
                return false;
            };
            (mode, geo.header(i) + p(-34., 20.))
        } else if hit.handle == Some(Handle::Move) && e.click_count == 2 {
            (Mode::Title, geo.title + p(-64., 18.))
        } else {
            return false;
        };
        self.open_stage(mode, Some(g.clone()), self.center(w) + anchor, w, cx);
        true
    }

    fn open_stage(
        &mut self,
        mode: Mode,
        original: Option<Grid>,
        anchor: Pos,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_drag();
        self.finish_board();
        self.space = false;
        self.preview = None;
        self.notice = None;
        self.clear_hover(cx);
        w.prevent_default();
        self.focus.focus(w, cx);
        let popup = Popup::new(mode, self.idx, original, anchor, self.dark(w), w, cx);
        let empty =
            matches!(mode,Mode::Remove(i) if popup.original.as_ref().unwrap().stage_count(i)==0);
        self.stage_popup = Some(popup);
        if empty {
            self.submit_stage(w, cx);
        }
        cx.notify();
    }

    fn stage_option(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(old) = self.stage_popup.take() {
            self.open_stage(mode, old.original, old.anchor, w, cx);
        }
    }

    fn dismiss_stage(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.stage_popup = None;
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn submit_stage(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mut popup) = self.stage_popup.take() else {
            return;
        };
        self.focus.focus(w, cx);
        if popup.page != self.idx
            || popup
                .original
                .as_ref()
                .is_some_and(|old| !self.maps[self.idx].grids.contains(old))
        {
            self.notice = Some(if popup.mode == Mode::Grid {
                "Сетка изменилась. Повторите выбор"
            } else {
                "Дорожка изменилась. Повторите действие"
            });
            cx.notify();
            return;
        }
        let result = popup
            .command(self.scene().camera.center, cx)
            .and_then(|cmd| {
                self.board
                    .run(&mut self.maps[FOLDERS..], self.idx - FOLDERS, cmd)
            });
        match result {
            Ok(outcome) => {
                self.hand = false;
                self.drawing.close();
                if popup.mode == Mode::Grid {
                    self.clear_selection();
                }
                let fit = popup.mode == Mode::Create
                    || (popup.mode == Mode::Grid && popup.original.is_none());
                self.result(Ok(outcome), w, fit);
                match popup.mode {
                    Mode::Create => self.reveal_stage(0, w),
                    Mode::Insert(col) => self.reveal_stage(col, w),
                    _ => {}
                }
            }
            Err(error) if popup.input.is_some() => {
                let mut field = popup.input.as_ref().unwrap();
                if let Some(names) = &popup.stages
                    && board::grid_name(&field.read(cx).value()).is_ok()
                {
                    field = names;
                }
                if let Some(form) = &mut popup.form {
                    form.focus_error(field, error, w, cx);
                } else {
                    field.read(cx).focus_handle(cx).focus(w, cx);
                }
                popup.error = Some(error);
                self.stage_popup = Some(popup);
            }
            Err(error) => self.notice = Some(error),
        }
        cx.notify();
    }

    // On a very wide track, "fit" can hide the labels entirely. Keep the
    // inserted header reachable without moving an already visible one.
    fn reveal_stage(&mut self, col: usize, w: &Window) {
        let half = self.extent(w) * 0.5;
        let page = &mut self.maps[self.idx];
        let Some(g) = page.grids.iter().find(|g| Some(g.id) == self.selected_grid) else {
            return;
        };
        let cam = &mut page.scene.camera;
        if g.step.x * cam.zoom < 40. {
            cam.zoom = (84. / g.step.x).min(5.);
        }
        let geo = Geometry::new(g, *cam);
        let at = geo.header(col);
        let x = (half.x - 64.).max(0.);
        let y = (half.y - 32.).max(0.);
        let visible = p(at.x.clamp(-x, x), at.y.clamp((94. - half.y).min(y), y));
        cam.center = cam.center + (at - visible) * (1. / cam.zoom);
    }

    pub(super) fn stage_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.stage_popup.as_mut() else {
            return;
        };
        match (k.key.as_str(), panel.mode) {
            ("escape", _) => self.dismiss_stage(w, cx),
            ("tab" | "up" | "down", Mode::Grid) => {
                panel
                    .form
                    .as_mut()
                    .unwrap()
                    .key(panel.input.as_ref().unwrap(), k, w, cx);
            }
            ("tab", Mode::Create) => {
                let a = panel.input.as_ref().unwrap().read(cx).focus_handle(cx);
                let b = panel.stages.as_ref().unwrap().read(cx).focus_handle(cx);
                if a.is_focused(w) {
                    b.focus(w, cx)
                } else {
                    a.focus(w, cx)
                }
            }
            ("delete" | "backspace", Mode::Menu(i))
                if panel.original.as_ref().unwrap().cols > 1 =>
            {
                self.stage_option(Mode::Remove(i), w, cx)
            }
            ("f2", Mode::Menu(i)) => self.stage_option(Mode::Rename(i), w, cx),
            ("up" | "down" | "home" | "end" | "tab", Mode::Menu(i)) => {
                let actions = stage_actions(panel.original.as_ref().unwrap(), i);
                let key = if k.key == "tab" && k.modifiers.shift {
                    "up"
                } else {
                    k.key.as_str()
                };
                panel.cursor = next_available(key, panel.cursor, actions.len(), |j| actions[j].2);
            }
            ("enter" | "space", Mode::Menu(i)) => {
                let (_, mode, enabled) =
                    stage_actions(panel.original.as_ref().unwrap(), i)[panel.cursor];
                if enabled {
                    self.stage_option(mode, w, cx);
                }
            }
            ("enter", _) => self.submit_stage(w, cx),
            ("up" | "down" | "home" | "end" | "tab", Mode::Remove(_)) => {
                let key = if k.key == "tab" && k.modifiers.shift {
                    "up"
                } else {
                    k.key.as_str()
                };
                let index = next_available(key, panel.cursor, panel.choices.len(), |i| {
                    panel.choices[i].rows <= MAX
                });
                panel.select(index);
            }
            ("tab", _) => {}
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}
impl Popup {
    fn menu(&self, i: usize, pal: Palette, cx: &mut Context<MapView>) -> Div {
        let g = self.original.as_ref().unwrap();
        let mut menu = div().flex().flex_col().p(px(6.));
        let actions = stage_actions(g, i);
        for (index, (label, action, enabled)) in actions.into_iter().enumerate() {
            let row = div()
                .id(("stage-action", index))
                .flex()
                .items_center()
                .justify_between()
                .h(px(31.))
                .px_2()
                .rounded_md()
                .when(index == self.cursor, |d| {
                    d.bg(rgb(pal.active)).font_weight(FontWeight::SEMIBOLD)
                })
                .when(index == 3, |d| d.text_color(rgb(pal.outline[3])))
                .child(crate::tr(label))
                .when(index == 0, |d| {
                    d.child(div().text_color(rgb(pal.muted)).child("F2"))
                })
                .when(!enabled, |d| d.opacity(0.55))
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .hover(move |d| d.bg(rgb(pal.active)))
                        .on_click(cx.listener(move |v, _, w, cx| v.stage_option(action, w, cx)))
                });
            if index == 3 {
                menu = menu.child(div().my(px(3.)).h(px(1.)).bg(rgb(pal.line)));
            }
            menu = menu.child(row);
        }
        menu
    }

    fn remove(&self, from: usize, pal: Palette, cx: &mut Context<MapView>) -> Div {
        let g = self.original.as_ref().unwrap();
        let n = g.stage_count(from);
        let mut map_row = None;
        let mut list = div()
            .id("stage-destinations")
            .flex()
            .flex_col()
            .h(px(ROW * (self.choices.len().min(VISIBLE) - 1) as f32))
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        for (i, d) in self.choices.iter().enumerate() {
            let selected = i == self.cursor;
            let enabled = d.rows <= MAX;
            let (number, label) = match d.column {
                Some(to) => ((to + 1).to_string(), g.stages[to].clone()),
                None => ("↗".to_owned(), crate::tr_owned("На карту")),
            };
            let hint = if !enabled {
                crate::tr_owned("Больше 100 рядов")
            } else if d.rows > g.rows {
                format!("+{}", quantity(d.rows - g.rows, ["ряд", "ряда", "рядов"]))
            } else {
                String::new()
            };
            let row = div()
                .id(("stage-target", i))
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_2()
                .h(px(ROW))
                .px_2()
                .rounded_md()
                .when(selected, |d| {
                    d.bg(rgb(pal.active)).text_color(rgb(pal.highlight))
                })
                .when(!selected && enabled, |d| {
                    d.hover(move |d| d.bg(rgb(pal.hover())))
                })
                .when(!enabled, |d| d.opacity(0.6))
                .when(enabled, |d| {
                    d.cursor_pointer().on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(panel) = v.stage_popup.as_mut() {
                            panel.select(i);
                        }
                        cx.notify();
                    }))
                })
                .child(
                    div()
                        .text_color(rgb(pal.muted))
                        .text_center()
                        .w(px(21.))
                        .child(number),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_ellipsis_middle()
                        .child(label),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(rgb(pal.muted))
                        .child(hint),
                )
                .child(div().w(px(14.)).child(if selected { "✓" } else { "" }));
            if d.column.is_none() {
                map_row = Some(row);
            } else {
                list = list.child(row);
            }
        }
        let prompt = crate::tr_format(
            "Куда перенести {count}?",
            &[("count", &quantity(n, ["заметку", "заметки", "заметок"]))],
        );
        div()
            .flex()
            .flex_col()
            .p_3()
            .gap_2()
            .child(heading(crate::tr_format(
                "Удалить этап {index} «{name}»?",
                &[
                    ("index", &(from + 1).to_string()),
                    ("name", &g.stages[from]),
                ],
            )))
            .child(div().text_color(rgb(pal.muted)).child(prompt))
            .child(div().child(list).children(map_row))
            .child(self.actions("Перенести и удалить этап", pal, cx))
    }

    fn actions(&self, label: &'static str, pal: Palette, cx: &mut Context<MapView>) -> Div {
        div()
            .flex()
            .justify_end()
            .items_center()
            .gap_2()
            .pt_1()
            .child(
                div()
                    .id("stage-cancel")
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .px_3()
                    .rounded_md()
                    .cursor_pointer()
                    .text_color(rgb(pal.muted))
                    .hover(move |d| d.bg(rgb(pal.hover())))
                    .on_click(cx.listener(|v, _, w, cx| v.dismiss_stage(w, cx)))
                    .child(crate::tr("Отмена")),
            )
            .child(
                div()
                    .id("stage-accept")
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .px_3()
                    .rounded_md()
                    .cursor_pointer()
                    .font_weight(FontWeight::MEDIUM)
                    .bg(rgb(pal.highlight))
                    .text_color(rgb(pal.panel))
                    .hover(|d| d.opacity(0.88))
                    .on_click(cx.listener(|v, _, w, cx| v.submit_stage(w, cx)))
                    .child(crate::tr(label)),
            )
    }

    fn edit(&self, w: &Window, pal: Palette, cx: &mut Context<MapView>) -> Div {
        let (title, action) = match self.mode {
            Mode::Create => ("Новая дорожка", "Создать"),
            Mode::Title => {
                if self.original.as_ref().unwrap().stages.is_empty() {
                    ("Название сетки", "Сохранить")
                } else {
                    ("Название дорожки", "Сохранить")
                }
            }
            Mode::Rename(_) => ("Переименовать этап", "Сохранить"),
            Mode::Insert(_) => ("Новый этап", "Вставить"),
            _ => unreachable!(),
        };
        let field = |input: &Entity<CaptionInput>| {
            let focused = input.read(cx).focus_handle(cx).is_focused(w);
            div()
                .px_2()
                .py_1()
                .bg(rgb(pal.bg))
                .rounded_md()
                .border_1()
                .border_color(rgb(if focused { pal.highlight } else { pal.line }))
                .child(input.clone())
        };
        let mut form = div()
            .flex()
            .flex_col()
            .p_3()
            .gap_2()
            .child(heading(crate::tr_owned(title)))
            .when(self.mode == Mode::Create, |d| {
                d.child(
                    div()
                        .text_color(rgb(pal.muted))
                        .child(crate::tr("Название · необязательно")),
                )
            })
            .child(field(self.input.as_ref().unwrap()));
        if let Some(names) = &self.stages {
            form = form
                .child(
                    div()
                        .text_color(rgb(pal.muted))
                        .child(crate::tr("Этапы через запятую")),
                )
                .child(field(names));
        }
        form.when_some(self.error, |d, message| {
            d.child(
                div()
                    .text_color(rgb(pal.outline[3]))
                    .child(crate::tr(message)),
            )
        })
        .child(self.actions(action, pal, cx))
    }
    pub fn render(
        &self,
        view: &MapView,
        w: &Window,
        pal: Palette,
        cx: &mut Context<MapView>,
    ) -> AnyElement {
        let origin = self
            .form
            .as_ref()
            .map_or_else(|| self.origin(w), |f| f.origin(self, view, w));
        let body = match self.mode {
            Mode::Grid => self.form.as_ref().unwrap().render(self, w, pal, cx),
            Mode::Menu(i) => self.menu(i, pal, cx),
            Mode::Remove(i) => self.remove(i, pal, cx),
            _ => self.edit(w, pal, cx),
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .when(self.form.is_some(), |d| {
                d.on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, w, cx| {
                    v.spacing_drag(
                        e.pressed_button == Some(MouseButton::Left),
                        pos(e.position).x,
                        w,
                        cx,
                    );
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|v, e: &MouseUpEvent, w, cx| {
                        v.spacing_drag(false, pos(e.position).x, w, cx);
                    }),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| v.dismiss_stage(w, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|v, _, w, cx| v.dismiss_stage(w, cx)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(origin.y))
                    .left(px(origin.x))
                    .w(px(self.width()))
                    .rounded_lg()
                    .shadow_md()
                    .border_1()
                    .border_color(rgb(pal.line))
                    .bg(rgb(pal.panel))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .child(body),
            )
            .into_any_element()
    }
}

fn heading(title: String) -> Div {
    div()
        .text_size(px(14.))
        .truncate()
        .text_ellipsis_middle()
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}
#[cfg(test)]
mod tests {
    use super::{Grid, destinations, initial_stages, next_available, p, stage_actions};

    #[test]
    fn stage_menu_wraps_over_disabled_commands_and_full_destinations() {
        for (columns, order) in [(1, vec![0, 1, 2]), (3, vec![0, 1, 2, 3]), (100, vec![0, 3])] {
            let g = Grid::new(1, p(0., 0.), columns, 1);
            let actions = stage_actions(&g, 0);
            let step = |key, current| next_available(key, current, actions.len(), |i| actions[i].2);
            assert_eq!(step("home", 0), 0);
            assert_eq!(step("end", 0), *order.last().unwrap());
            for (i, &from) in order.iter().enumerate() {
                let to = order[(i + 1) % order.len()];
                assert_eq!(step("down", from), to);
                assert_eq!(step("up", to), from);
            }
        }
        for key in ["up", "down", "home", "end"] {
            assert_eq!(next_available(key, 3, 4, |i| i == 3), 3);
        }
    }

    #[test]
    fn new_track_names_allow_duplicates_but_not_holes_or_overflow() {
        assert_eq!(initial_stages(" A , A , Б ").unwrap(), ["A", "A", "Б"]);
        assert!(initial_stages("A, ,Б").is_err());
        assert!(initial_stages("Идеи,").is_err());
        assert!(initial_stages(&vec!["Э"; 100].join(",")).is_ok());
        assert!(initial_stages(&vec!["Э"; 101].join(",")).is_err());
    }

    #[test]
    fn picker_skips_full_columns_and_keeps_map_available() {
        let mut g = Grid::new(1, p(0., 0.), 4, 100);
        g.stages = vec!["Повтор".into(); 4];
        g.slots[1] = Some("source".into());
        let (list, pick) = destinations(&g, 1);
        assert_eq!(list[pick].column, Some(2));
        for col in [2, 0, 3] {
            for r in 0..100 {
                g.slots[r * 4 + col] = Some(format!("{r}/{col}"));
            }
            let (list, pick) = destinations(&g, 1);
            let target = match col {
                2 => Some(0),
                0 => Some(3),
                _ => None,
            };
            assert_eq!(list[pick].column, target);
            assert_eq!(
                list.iter().find(|d| d.column == Some(col)).unwrap().rows,
                101
            );
        }
    }
}
