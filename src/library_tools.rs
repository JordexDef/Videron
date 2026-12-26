//! The map's four floating controls. Only the controls themselves claim pointer
//! events. The space between them remains part of the editable map.
use super::*;

pub(crate) fn tracked<T: ParentElement + Styled>(d: T, id: impl Into<String>) -> T {
    #[cfg(feature = "screenshots")]
    return library_checks::watch_filter(d.relative(), id);
    #[cfg(not(feature = "screenshots"))]
    {
        let _ = id;
        d
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ToolsMenu {
    Create,
    View,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Icon {
    Quick,
    Data,
    Run,
    Stop,
    Console,
    Copy,
    Trash,
    Plus,
    Minus,
    Down,
    Sliders,
    Check,
    Select,
    Hand,
    Link,
    Pen,
    History(bool),
    Fit,
    Grid,
    Stages,
}

// All entry points offer the same set of editable note templates, in the same order.
pub(crate) const NOTE_TYPES: [(&str, &str, Icon, Action); 5] = [
    ("add-note", "Заметка", Icon::Pen, Action::NewNote),
    ("add-canvas", "Холст", Icon::Fit, Action::NewCanvas),
    ("data-new", "Данные", Icon::Data, Action::NewData("text")),
    (
        "python-new",
        "Python-скрипт",
        Icon::Console,
        Action::NewData("python"),
    ),
    (
        "quick-new",
        "Быстрая заметка",
        Icon::Quick,
        Action::NewQuick,
    ),
];

pub(crate) const LINK_GLYPH: &[&[(f32, f32)]] = &[
    &[
        (6.5, 4.7),
        (9., 2.2),
        (11., 1.6),
        (13.1, 2.4),
        (14.3, 4.5),
        (13.7, 6.7),
        (11.3, 9.1),
    ],
    &[
        (4.7, 6.9),
        (2.3, 9.3),
        (1.7, 11.5),
        (2.9, 13.6),
        (5., 14.4),
        (7., 13.8),
        (9.5, 11.3),
    ],
    &[(5.5, 10.5), (10.5, 5.5)],
];

// Use the line art from the Go client's map tools in a 16 px square.
pub(crate) fn icon(kind: Icon, color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let pt = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let mut path = PathBuilder::stroke(px(1.15));
            let lines: &[&[(f32, f32)]] = match kind {
                Icon::Data => &[
                    &[(5., 4.), (1., 8.), (5., 12.)],
                    &[(11., 4.), (15., 8.), (11., 12.)],
                    &[(9.5, 2.), (6.5, 14.)],
                ],
                Icon::Quick => &[&[
                    (9.5, 1.),
                    (2.5, 9.),
                    (7., 9.),
                    (6.5, 15.),
                    (13.5, 6.5),
                    (9., 6.5),
                    (9.5, 1.),
                ]],
                Icon::Run => &[&[(4., 2.5), (13., 8.), (4., 13.5), (4., 2.5)]],
                Icon::Stop => &[&[
                    (3.5, 3.5),
                    (12.5, 3.5),
                    (12.5, 12.5),
                    (3.5, 12.5),
                    (3.5, 3.5),
                ]],
                Icon::Console => &[&[(2., 4.), (6., 8.), (2., 12.)], &[(8., 12.), (14., 12.)]],
                Icon::Copy => &[
                    &[(5.5, 5.5), (14., 5.5), (14., 14.), (5.5, 14.), (5.5, 5.5)],
                    &[(2., 10.5), (2., 2.), (10.5, 2.), (10.5, 3.)],
                ],
                Icon::Trash => &[
                    &[(2., 4.), (14., 4.)],
                    &[(4., 4.), (4.5, 14.), (11.5, 14.), (12., 4.)],
                    &[(6., 4.), (6., 2.), (10., 2.), (10., 4.)],
                    &[(7., 6.), (7., 12.)],
                    &[(9., 6.), (9., 12.)],
                ],
                Icon::Plus => &[&[(2.5, 8.), (13.5, 8.)], &[(8., 2.5), (8., 13.5)]],
                Icon::Minus => &[&[(2.5, 8.), (13.5, 8.)]],
                Icon::Down => &[&[(4., 6.), (8., 10.), (12., 6.)]],
                Icon::Check => &[&[(2., 8.), (6., 12.), (14., 4.)]],
                Icon::Sliders => &[
                    &[(2., 5.), (5., 5.)],
                    &[(8., 5.), (14., 5.)],
                    &[(2., 11.), (8., 11.)],
                    &[(11., 11.), (14., 11.)],
                ],
                Icon::Fit => &[
                    &[(6., 2.5), (2.5, 2.5), (2.5, 6.)],
                    &[(10., 2.5), (13.5, 2.5), (13.5, 6.)],
                    &[(2.5, 10.), (2.5, 13.5), (6., 13.5)],
                    &[(10., 13.5), (13.5, 13.5), (13.5, 10.)],
                ],
                Icon::Select => &[
                    &[(6., 12.), (3., 12.), (3., 10.)],
                    &[(3., 8.), (3., 6.)],
                    &[(3., 5.), (3., 3.), (5., 3.)],
                    &[(6., 3.), (8., 3.)],
                    &[(10., 3.), (12., 3.), (12., 6.)],
                    &[(7.5, 7.), (14., 11.), (11., 11.5), (9.5, 14.), (7.5, 7.)],
                ],
                Icon::Link => LINK_GLYPH,
                Icon::Pen => &[
                    &[
                        (2.5, 13.5),
                        (3., 10.),
                        (11., 2.5),
                        (13.5, 5.),
                        (6., 13.),
                        (2.5, 13.5),
                    ],
                    &[(9.5, 4.), (12., 6.5)],
                ],
                Icon::Grid => &[
                    &[(2., 2.), (14., 2.), (14., 14.), (2., 14.), (2., 2.)],
                    &[(6., 2.), (6., 14.)],
                    &[(10., 2.), (10., 14.)],
                    &[(2., 6.), (14., 6.)],
                    &[(2., 10.), (14., 10.)],
                ],
                Icon::Stages => &[
                    &[(2., 13.), (2., 3.), (4., 3.), (4., 13.), (2., 13.)],
                    &[(7., 9.), (7., 3.), (9., 3.), (9., 9.), (7., 9.)],
                    &[(12., 11.), (12., 3.), (14., 3.), (14., 11.), (12., 11.)],
                ],
                Icon::Hand | Icon::History(_) => &[],
            };
            for line in lines {
                for (i, &(x, y)) in line.iter().enumerate() {
                    if i == 0 {
                        path.move_to(pt(x, y));
                    } else {
                        path.line_to(pt(x, y));
                    }
                }
            }
            match kind {
                Icon::Sliders => {
                    for (x, y) in [(6.5, 5.), (9.5, 11.)] {
                        path.move_to(pt(x - 1.5, y));
                        path.curve_to(pt(x, y - 1.5), pt(x - 1.5, y - 1.5));
                        path.curve_to(pt(x + 1.5, y), pt(x + 1.5, y - 1.5));
                        path.curve_to(pt(x, y + 1.5), pt(x + 1.5, y + 1.5));
                        path.curve_to(pt(x - 1.5, y), pt(x - 1.5, y + 1.5));
                    }
                }
                Icon::Hand => {
                    path.move_to(pt(5., 9.));
                    for (x, y, end) in [(5., 5., 7.), (7., 3., 7.), (9., 4., 8.), (11., 5.8, 10.)] {
                        path.line_to(pt(x, y));
                        path.curve_to(pt(x + 2., y), pt(x + 1., y - 2.));
                        path.line_to(pt(x + 2., end));
                    }
                    path.curve_to(pt(9., 14.), pt(13., 14.));
                    path.curve_to(pt(5., 12.), pt(6.5, 14.));
                    path.line_to(pt(2.7, 9.3));
                    path.curve_to(pt(4.3, 8.2), pt(2., 7.1));
                    path.line_to(pt(6., 10.));
                }
                Icon::History(redo) => {
                    let p = |x, y| pt(if redo { 16. - x } else { x }, y);
                    path.move_to(p(6., 2.5));
                    path.line_to(p(2.5, 6.));
                    path.line_to(p(6., 9.5));
                    path.move_to(p(2.5, 6.));
                    path.line_to(p(10., 6.));
                    path.curve_to(p(13.5, 9.5), p(13.5, 6.));
                    path.curve_to(p(10., 13.), p(13.5, 13.));
                    path.line_to(p(8., 13.));
                }
                _ => {}
            }
            if let Ok(path) = path.build() {
                w.paint_path(path, rgb(color));
            }
        },
    )
    .size(px(16.))
    .flex_shrink_0()
}

pub(crate) struct Hint(pub &'static str, pub Palette);
impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded_md()
            .shadow_sm()
            .border_1()
            .border_color(rgb(self.1.line))
            .bg(rgb(self.1.panel))
            .text_color(rgb(self.1.text))
            .font_family(ui_font())
            .text_size(px(12.))
            .px_2()
            .py_1()
            .child(crate::tr(self.0))
    }
}

fn surface(p: Palette) -> Div {
    crate::surfaces::toolbar(p)
        .absolute()
        .occlude()
        .cursor_default()
        .flex()
        .text_color(rgb(p.text))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
}

fn dock(p: Palette) -> Div {
    surface(p)
        .bottom(px(20.))
        .p(px(4.))
        .items_center()
        .gap(px(2.))
}

fn divider(p: Palette) -> Div {
    div().mx(px(3.)).w(px(1.)).h(px(17.)).bg(rgb(p.line))
}

fn control(id: &'static str, tip: &'static str, p: Palette) -> Stateful<Div> {
    crate::accessible_button(div().id(id), id, crate::tr(tip))
        .cursor_pointer()
        .flex()
        .justify_center()
        .items_center()
        .tooltip(move |_, cx| cx.new(move |_| Hint(tip, p)).into())
}

// The hand temporarily owns pointer input while Space is held, even when
// the link tool retains its first note.
fn pointer_tool(pan: bool, linking: bool) -> Icon {
    if pan {
        Icon::Hand
    } else if linking {
        Icon::Link
    } else {
        Icon::Select
    }
}

// Keep the selected tool distinct from a neighbouring hover in either
// theme. The underline is out of flow, so toggling never moves hit targets.
pub(super) fn tool_feedback(button: Stateful<Div>, active: bool, p: Palette) -> Stateful<Div> {
    if active {
        button
            .relative()
            .bg(rgb(p.selection()))
            .text_color(rgb(p.accent()))
            .child(
                div()
                    .absolute()
                    .bottom(px(2.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w(px(10.))
                            .h(px(2.))
                            .rounded_full()
                            .bg(rgb(p.accent())),
                    ),
            )
    } else {
        button
            .hover(move |b| b.bg(rgb(p.hover())))
            .active(move |b| b.bg(rgb(p.active)))
    }
}

fn action(
    id: &'static str,
    tip: &'static str,
    a: Action,
    active: bool,
    p: Palette,
    cx: &mut Context<MapView>,
) -> Stateful<Div> {
    control(id, tip, p)
        .when(matches!(a, Action::Hand(_) | Action::Connect), |b| {
            b.aria_toggled(active.into())
        })
        .min_w(px(29.))
        .h(px(29.))
        .rounded(px(7.))
        .map(|b| tool_feedback(b, active, p))
        .on_click(cx.listener(move |v, e: &ClickEvent, w, cx| {
            // The dock occludes the root's pointer-focus handler.
            if matches!(a, Action::Zoom(_) | Action::Reset | Action::Fit)
                && !matches!(e, ClickEvent::Keyboard(_))
            {
                v.folder_cursor = None;
                v.focus.focus(w, cx);
            }
            v.tools = None;
            v.act(a, w, cx);
        }))
}

fn toggle(which: ToolsMenu, open: bool, p: Palette, cx: &mut Context<MapView>) -> Stateful<Div> {
    let (id, tip) = match which {
        ToolsMenu::Create => ("map-add", "Выбрать, что создать   F10"),
        ToolsMenu::View => ("view", "Настроить вид карты   Shift+F10"),
    };
    let button = control(id, tip, p).aria_toggled(open.into());
    #[cfg(feature = "screenshots")]
    let button = if which == ToolsMenu::Create {
        library_checks::watch_filter(button.relative(), "quick-create-menu")
    } else {
        library_checks::watch_filter(button.relative(), "map-view-menu")
    };
    button
        .h(px(35.))
        .gap(px(6.))
        .on_click(cx.listener(move |v, _, w, cx| {
            v.tool_cursor = None;
            v.tools = (v.tools != Some(which)).then_some(which);
            v.focus.focus(w, cx);
            cx.notify();
        }))
}

impl MapView {
    pub(super) fn library_tools(
        &self,
        selected: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scene = self.scene();
        let tool = pointer_tool(self.hand || self.space, self.connect.is_some());
        let pick = tool == Icon::Select;
        let pan = tool == Icon::Hand;
        let link = tool == Icon::Link;
        let view_open = self.tools == Some(ToolsMenu::View);
        let compact = self.explorer.pane.open || self.selected_grid.is_some() || selected;
        let create = surface(p)
            .top(px(18.))
            .left(px(22.))
            .border(px(0.))
            .rounded(px(10.))
            .overflow_hidden()
            .bg(rgb(p.text))
            .text_color(rgb(p.bg))
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(
                control("new-note", "Создать заметку", p)
                    .h(px(35.))
                    .px(px(12.))
                    .gap(px(6.))
                    .hover(|b| b.bg(rgba(0x88888833)))
                    .child(icon(Icon::Plus, p.bg))
                    .child(crate::tr("Создать"))
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.tools = None;
                        v.act(Action::NewNote, w, cx);
                    })),
            )
            .child(
                toggle(
                    ToolsMenu::Create,
                    self.tools == Some(ToolsMenu::Create),
                    p,
                    cx,
                )
                .border_l_1()
                .border_color(rgba(0x88888866))
                .w(px(32.))
                .when(self.tools == Some(ToolsMenu::Create), |b| {
                    b.bg(rgba(0x88888844))
                })
                .when(self.tools != Some(ToolsMenu::Create), |b| {
                    b.hover(|b| b.bg(rgba(0x88888833)))
                })
                .child(icon(Icon::Down, p.bg)),
            );
        let view = surface(p)
            .top(px(18.))
            .right(px(22.))
            .rounded(px(10.))
            .overflow_hidden()
            .child(
                toggle(ToolsMenu::View, view_open, p, cx)
                    .h(px(33.))
                    .px(px(11.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(view_open, |b| {
                        b.bg(rgb(p.selection())).text_color(rgb(p.accent()))
                    })
                    .when(!view_open, |b| b.hover(move |b| b.bg(rgb(p.hover()))))
                    .child(icon(
                        Icon::Sliders,
                        if view_open { p.accent() } else { p.text },
                    ))
                    .child(crate::tr("Вид")),
            );
        let tool_ink = |active| if active { p.accent() } else { p.text };
        let mut left = dock(p)
            .left(px(23.))
            .child(
                action("pick", "Выделить", Action::Hand(false), pick, p, cx)
                    .child(icon(Icon::Select, tool_ink(pick)))
                    .when(!compact, |b| {
                        b.px(px(7.))
                            .gap(px(5.))
                            .text_size(px(11.5))
                            .child(crate::tr("Выделить"))
                    }),
            )
            .child(
                action(
                    "pan",
                    "Двигать карту · Пробел",
                    Action::Hand(true),
                    pan,
                    p,
                    cx,
                )
                .child(icon(Icon::Hand, tool_ink(pan))),
            )
            .when(self.can_connect(), |d| {
                d.child(
                    action(
                        "connect",
                        "Связать заметки · L",
                        Action::Connect,
                        link,
                        p,
                        cx,
                    )
                    .child(icon(Icon::Link, tool_ink(link))),
                )
            })
            .child(divider(p))
            .child(
                action(
                    "map-pen",
                    "Рисовать на карте",
                    Action::Ink(InkAction::Open),
                    false,
                    p,
                    cx,
                )
                .child(icon(Icon::Pen, p.text)),
            );
        let undo = self.board.can_undo() || self.can_undo_import();
        let redo = self.board.can_redo();
        if undo || redo {
            left = left.child(divider(p));
        }
        if undo {
            left = left.child(
                action(
                    "undo",
                    "Отменить · Ctrl+Z",
                    Action::Undo(false),
                    false,
                    p,
                    cx,
                )
                .child(icon(Icon::History(false), p.text)),
            );
        }
        if redo {
            left = left.child(
                action(
                    "redo",
                    "Повторить · Ctrl+Shift+Z",
                    Action::Undo(true),
                    false,
                    p,
                    cx,
                )
                .child(icon(Icon::History(true), p.text)),
            );
        }
        let right = dock(p)
            .right(px(23.))
            .child(
                action(
                    "minus",
                    "Отдалить · −",
                    Action::Zoom(self.zoom_step(false)),
                    false,
                    p,
                    cx,
                )
                .map(|d| self.camera_button(d, "minus", p))
                .child(icon(Icon::Minus, p.text)),
            )
            .child(
                action("reset", "Масштаб 100% · 0", Action::Reset, false, p, cx)
                    .map(|d| self.camera_button(d, "reset", p))
                    .w(px(38.))
                    .text_size(px(11.))
                    .child(format!("{:.0}%", scene.camera.zoom * 100.)),
            )
            .child(
                action(
                    "plus",
                    "Приблизить · +",
                    Action::Zoom(self.zoom_step(true)),
                    false,
                    p,
                    cx,
                )
                .map(|d| self.camera_button(d, "plus", p))
                .child(icon(Icon::Plus, p.text)),
            )
            .child(divider(p))
            .child(
                action("fit", "Уместить карту · F", Action::Fit, false, p, cx)
                    .map(|d| self.camera_button(d, "fit", p))
                    .child(icon(Icon::Fit, p.text)),
            );
        div()
            .absolute()
            .inset_0()
            .child(create)
            .when(
                self.explorer.tiles.view.is_some() && !self.folder_layout_in_header(),
                |d| d.child(self.map_tiles_button(p, cx)),
            )
            .child(view)
            .child(left)
            .child(right)
            .when_some(self.connect.as_ref(), |d, mode| {
                d.child(
                    surface(p)
                        .top(px(65.))
                        .left(px(22.))
                        .gap_2()
                        .px_2()
                        .py_1()
                        .text_size(px(12.))
                        .child(crate::tr(if mode.source.is_some() {
                            "Выберите вторую заметку"
                        } else {
                            "Выберите первую заметку"
                        }))
                        .when_some(mode.source.clone(), |d, from| {
                            d.child(
                                control("connect-search", "Найти в другой папке", p)
                                    .px_1()
                                    .rounded_sm()
                                    .bg(rgb(p.active))
                                    .child(crate::tr("Поиск…"))
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.link_picker(from.clone(), w, cx)
                                    })),
                            )
                        })
                        .child(
                            action(
                                "connect-end",
                                "Отменить · Esc",
                                Action::Connect,
                                false,
                                p,
                                cx,
                            )
                            .child("×"),
                        ),
                )
            })
            .when_some(self.tools, |root, which| {
                root.child(self.map_options(which, p, cx))
            })
            .into_any_element()
    }

    pub(super) fn create_items(
        &self,
    ) -> impl Iterator<Item = (&'static str, &'static str, Option<Icon>, Action)> {
        let tiles = self.show_tiles();
        let can_add = self.io.store.is_some();
        NOTE_TYPES
            .into_iter()
            .map(|(id, title, icon, action)| (id, title, Some(icon), action))
            .chain([
                (
                    "draft-note",
                    "Текст с заголовком",
                    Some(Icon::Plus),
                    Action::DraftNote,
                ),
                ("add-folder", "Папка", None, Action::Edit(Edit::NewFolder)),
                (
                    "add-grid",
                    "Сетка",
                    Some(Icon::Grid),
                    Action::Edit(Edit::NewGrid),
                ),
                ("add-track", "Этапы", Some(Icon::Stages), Action::NewTrack),
                (
                    "add-files",
                    "Добавить файлы…",
                    Some(Icon::Plus),
                    Action::AddFiles,
                ),
            ])
            .filter(move |(_, _, icon, action)| {
                (can_add || !matches!(action, Action::AddFiles))
                    && (!tiles || !matches!(icon, Some(Icon::Grid | Icon::Stages)))
            })
    }
    pub(super) fn view_items(
        &self,
    ) -> impl Iterator<Item = (&'static str, &'static str, bool, Action)> + use<> {
        let manual = self.free_layout;
        [
            (
                "map-layout",
                "Свободная расстановка",
                manual,
                Action::Automatic,
            ),
            ("links", "Линии связей", self.links, Action::Links),
            ("titles", "Подписи", self.labels, Action::Labels),
            ("grid", "Точки фона", self.grid, Action::Grid),
            (
                "read-on-zoom",
                "Читать приближением",
                self.read_on_zoom,
                Action::ReadOnZoom,
            ),
        ]
        .into_iter()
        .filter(move |item| !manual || !matches!(item.3, Action::Links))
    }
    // Turn the visible menu into a keyboard focus scope, including when
    // opened with the pointer. The final row opens import or routes.
    pub(super) fn tools_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        let key = k.key.as_str();
        let tiles = self.show_tiles();
        if self.tools.is_none() {
            if key != "f10"
                || k.modifiers.alt
                || shortcuts::command(k)
                || self.library.profile.is_none()
                || self.editors.current.is_some()
                || self.drawing.open
                || self.explorer.picker.is_some()
                || self.explorer.tree_cursor.is_some()
                || self.explorer.selection.choosing
                || self.explorer.pane.drag.is_some()
                || self.scene().active()
                || self.listing() && !tiles
                || !self.focus.is_focused(w)
            {
                return false;
            }
            if !e.is_held {
                self.tools = Some(if k.modifiers.shift && !tiles {
                    ToolsMenu::View
                } else {
                    ToolsMenu::Create
                });
                self.tool_cursor = Some(0);
                cx.notify();
            }
            return true;
        }
        let menu = self.tools.unwrap();
        let len = match menu {
            ToolsMenu::Create => self.create_items().count(),
            ToolsMenu::View => self.view_items().count(),
        } + 1;
        let i = self.tool_cursor.unwrap_or(0).min(len - 1);
        match key {
            "escape" | "f10" if !e.is_held => self.tools = None,
            "up" | "down" | "home" | "end" => {
                self.tool_cursor = Some(match key {
                    "home" => 0,
                    "end" => len - 1,
                    "up" => self.tool_cursor.map_or(len - 1, |_| (i + len - 1) % len),
                    _ => self.tool_cursor.map_or(0, |_| (i + 1) % len),
                });
            }
            "right" if menu == ToolsMenu::View && self.tool_cursor == Some(len - 1) => {
                if !e.is_held {
                    self.open_route_menu(w, cx);
                }
            }
            "left" | "right" | "tab" if !tiles => {
                self.tools = Some(match menu {
                    ToolsMenu::Create => ToolsMenu::View,
                    ToolsMenu::View => ToolsMenu::Create,
                });
                self.tool_cursor = Some(0);
            }
            "enter" | "space" if !e.is_held && self.tool_cursor.is_some() => {
                self.tools = None;
                match menu {
                    ToolsMenu::Create => {
                        let item = self.create_items().nth(i);
                        if let Some((_, _, _, a)) = item {
                            self.act(a, w, cx);
                        } else {
                            self.catalog_action(
                                library_ui::Command::Import(import_ui::Action::Open),
                                w,
                                cx,
                            );
                        }
                    }
                    ToolsMenu::View => {
                        if let Some((_, _, _, a)) = self.view_items().nth(i) {
                            self.act(a, w, cx);
                            self.tools = Some(ToolsMenu::View);
                        } else {
                            self.open_route_menu(w, cx);
                        }
                    }
                }
            }
            _ => {}
        }
        cx.notify();
        true
    }
    pub(super) fn map_options(&self, which: ToolsMenu, p: Palette, cx: &mut Context<Self>) -> Div {
        let menu = surface(p)
            .top(px(59.))
            .flex_col()
            .p(px(4.))
            .gap(px(1.))
            .shadow_md()
            .text_size(px(13.));
        let row = |id: &'static str, i: usize| {
            div()
                .id(id)
                .h(px(31.))
                .px(px(9.))
                .flex()
                .items_center()
                .gap(px(9.))
                .rounded(px(5.))
                .when(self.tool_cursor == Some(i), |r| {
                    r.bg(rgb(p.selection())).font_weight(FontWeight::SEMIBOLD)
                })
                .cursor_pointer()
                .when(self.tool_cursor != Some(i), |r| {
                    r.hover(move |r| r.bg(rgb(p.hover())))
                })
        };
        match which {
            ToolsMenu::Create => {
                let mut menu = menu.w(px(162.)).map(|d| {
                    if self.show_tiles() {
                        d.right(px(16.))
                    } else {
                        d.left(px(22.))
                    }
                });
                for (i, (id, label, symbol, a)) in self.create_items().enumerate() {
                    let mark = match symbol {
                        Some(k) => icon(k, p.muted).into_any_element(),
                        None => explorer::icon(true, p.muted).into_any_element(),
                    };
                    let option = row(id, i);
                    #[cfg(feature = "screenshots")]
                    let option = library_checks::watch_filter(option.relative(), id);
                    menu = menu.child(option.child(mark).child(crate::tr(label)).on_click(
                        cx.listener(move |v, _, w, cx| {
                            v.tools = None;
                            v.act(a, w, cx);
                        }),
                    ));
                }
                menu.child(
                    row("import-documents", self.create_items().count())
                        .child(explorer::icon(true, p.muted))
                        .child(crate::tr("Импорт…"))
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.catalog_action(
                                library_ui::Command::Import(import_ui::Action::Open),
                                w,
                                cx,
                            )
                        })),
                )
            }
            ToolsMenu::View => {
                let mut menu = menu.right(px(22.)).w(px(235.));
                for (i, (id, label, enabled, a)) in self.view_items().enumerate() {
                    menu = menu.child(
                        row(id, i)
                            .when(matches!(a, Action::Automatic), |r| r.h(px(48.)))
                            .child(div().flex().flex_col().child(crate::tr(label)).when(
                                matches!(a, Action::Automatic),
                                |d| {
                                    d.child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(rgb(p.muted))
                                            .child(crate::tr("Без линий и притяжения")),
                                    )
                                },
                            ))
                            .child(div().flex_1())
                            .when(enabled, |r| r.child(icon(Icon::Check, p.text)))
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.act(a, w, cx);
                                v.tools = Some(ToolsMenu::View);
                                cx.notify();
                            })),
                    );
                }
                menu.child(div().h(px(1.)).bg(rgb(p.line)).my_1()).child(
                    tracked(row("map-routes", self.view_items().count()), "map-routes")
                        .child(crate::tr("Маршруты"))
                        .child(div().flex_1())
                        .child("›")
                        .on_click(cx.listener(|v, _, w, cx| v.open_route_menu(w, cx))),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Icon, pointer_tool};
    use crate::draw::{DARK, LIGHT, Palette};

    #[test]
    fn pan_takes_precedence_over_the_link_tool_only_while_held() {
        assert!(pointer_tool(false, false) == Icon::Select);
        assert!(pointer_tool(true, false) == Icon::Hand);
        assert!(pointer_tool(true, true) == Icon::Hand);
        assert!(pointer_tool(false, true) == Icon::Link);
    }

    #[test]
    fn only_the_current_tool_has_a_persistent_selection_fill() {
        use gpui::{Hsla, InteractiveElement, Styled, div, rgb};
        for p in [DARK, LIGHT] {
            let fill = |active| -> Option<Hsla> {
                let mut button = super::tool_feedback(div().id("map-tool"), active, p);
                button.style().background.as_ref()?.color()?.as_solid()
            };
            assert_eq!(fill(false), None);
            assert_eq!(fill(true), Some(Hsla::from(rgb(p.selection()))));
            assert_ne!(fill(true), Some(Hsla::from(rgb(p.hover()))));
            assert!(Palette::contrast_ratio(p.accent(), p.selection()) >= 4.5);
        }
    }
}
