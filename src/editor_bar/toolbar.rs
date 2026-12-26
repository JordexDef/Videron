//! Rendering and keyboard traversal of the note formatting row.
//! Dialog state and editing commands stay in the parent module.
use super::*;
use crate::{library_tools::Hint, session_panel::motion::Button};

const COMPACT_WIDTH: f32 = 720.;

fn tip(id: &'static str, label: &'static str, p: Palette, on: bool, focused: bool) -> Button {
    crate::accessible_button(Button::editor(id, p, on, focused), id, crate::tr(label))
        .when(matches!(id, "task" | "bold" | "italic"), |b| {
            b.aria_toggled(on.into())
        })
        .when(
            matches!(id, "insert" | "styles" | "more" | "color" | "find"),
            |b| b.aria_expanded(on),
        )
        .h(px(32.))
        .rounded(px(7.))
        // Reserve the focus ring on every button so tabbing never shifts text.
        .border_1()
        .border_color(transparent_black())
        .px(px(7.))
        .gap_1()
        .when(id == "insert", |b| {
            b.font_weight(FontWeight::MEDIUM).text_color(rgb(p.text))
        })
        .when(on, |b| b.bg(rgb(p.selection())).text_color(rgb(p.accent())))
        .when(focused, |b| b.border_color(rgb(p.accent())))
        .tooltip(move |_, cx| cx.new(|_| Hint(label, p)).into())
}

impl Editor {
    fn tools(&self) -> &'static [&'static str] {
        if self.width < COMPACT_WIDTH {
            &[
                "insert", "styles", "task", "bold", "italic", "color", "link", "more",
            ]
        } else {
            &[
                "insert", "styles", "task", "bold", "italic", "color", "link", "outdent", "indent",
                "find", "undo", "redo",
            ]
        }
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_toolbar(&self, w: &Window) -> Option<(usize, usize)> {
        self.toolbar_focus
            .is_focused(w)
            .then(|| (self.toolbar_cursor, self.tools().len()))
    }

    pub(crate) fn focus_toolbar(&mut self, last: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.close_menu();
        self.toolbar_cursor = if last { self.tools().len() - 1 } else { 0 };
        self.toolbar_focus.focus(w, cx);
        cx.notify();
    }

    pub(in crate::editor) fn toolbar_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = crate::shortcuts::key(&event.keystroke);
        let tools = self.tools();
        let last = tools.len() - 1;
        let i = self.toolbar_cursor.min(last);
        match key {
            "tab" if event.keystroke.modifiers.shift && i == 0 => {
                self.title.read(cx).focus_handle(cx).focus(w, cx);
            }
            "tab" if !event.keystroke.modifiers.shift && i == last => self.focus_body(false, w, cx),
            "tab" if event.keystroke.modifiers.shift => self.toolbar_cursor = i - 1,
            "tab" => self.toolbar_cursor = i + 1,
            "left" => self.toolbar_cursor = if i == 0 { last } else { i - 1 },
            "right" => self.toolbar_cursor = if i == last { 0 } else { i + 1 },
            "home" => self.toolbar_cursor = 0,
            "end" => self.toolbar_cursor = last,
            "escape" => self.resume(w, cx),
            "down" | "enter" | "space" if !event.is_held => {
                let menu = match tools[i] {
                    "insert" => Some(Menu::Insert),
                    "styles" => Some(Menu::Style),
                    "more" => Some(Menu::More),
                    "color" => Some(Menu::Color),
                    _ => None,
                };
                if let Some(menu) = menu {
                    self.open_menu(menu, w, cx);
                    self.keyboard_menu = true;
                } else if key == "down" {
                    self.resume(w, cx);
                } else {
                    self.command(tools[i], w, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(in crate::editor) fn toolbar(&self, w: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = self.pal;
        let tools = self.tools();
        // An embedded note can be as narrow as 240 px, including its frame.
        let narrow = self.width < 352.;
        let focused = self
            .toolbar_focus
            .is_focused(w)
            .then(|| tools[self.toolbar_cursor.min(tools.len() - 1)]);
        let btn = |id: &'static str, label, active, cx: &mut Context<Self>| {
            let unavailable = matches!(id, "undo" | "redo") && !self.doc.can_replay(id == "redo");
            let button = tip(id, label, p, active, focused == Some(id))
                .when(narrow, |b| b.px(px(3.)))
                .when(unavailable, |b| {
                    b.cursor_default()
                        .a11y_synthetic_children(|node| node.parent_node().set_disabled())
                })
                .when(!unavailable, |b| {
                    b.on_click(cx.listener(move |v, _, w, cx| v.command(id, w, cx)))
                });
            #[cfg(feature = "screenshots")]
            let button = crate::library_checks::watch_filter(button.relative(), id);
            button
        };
        let bar = || div().mx_1().w(px(1.)).h(px(16.)).bg(rgb(p.divider()));
        let style = self.item_key();
        let task = matches!(style, "task" | "task-choice");
        let link = self.menu == Some(Menu::Link)
            || self.doc.active("href")
            || self.doc.active("folderPath");
        let ink = |active| if active { p.accent() } else { p.muted };
        let swatch = self
            .doc
            .text_color()
            .and_then(videron_map::ink_color::parse_hex)
            .unwrap_or(p.muted);
        let label = STYLES.iter().find(|s| s.0 == style).map_or(
            if style == "code" {
                "Код"
            } else {
                "Текст"
            },
            |s| s.1,
        );
        let compact = self.width < COMPACT_WIDTH;
        let finding = self.menu == Some(Menu::Find);
        let style_open = self.menu == Some(Menu::Style);
        let mark_size = if self.width < 450. { 26. } else { 32. };
        let history = |redo: bool, cx: &mut Context<Self>| {
            let (id, label) = if redo {
                ("redo", "Повторить   Ctrl+Y")
            } else {
                ("undo", "Отменить   Ctrl+Z")
            };
            btn(id, label, false, cx)
                .opacity(if self.doc.can_replay(redo) || focused == Some(id) {
                    1.
                } else {
                    0.35
                })
                .child(icon(Icon::History(redo), p.muted))
        };
        div()
            .id("editor-toolbar")
            .track_focus(&self.toolbar_focus)
            .h(px(44.))
            .bg(rgb(p.bg))
            .flex_shrink_0()
            .flex()
            .gap(px(if narrow { 0. } else { 2. }))
            .items_center()
            .justify_center()
            .text_color(rgb(p.muted))
            .border_b_1()
            .border_color(rgb(p.divider()))
            .when(self.quick && !self.doc.quick_empty(), |d| {
                d.child(self.entry_button(false, cx)).child(bar())
            })
            .when(!self.quick, |d| {
                d.child(
                    btn(
                        "insert",
                        "Вставить блок   Ctrl+Shift+I",
                        self.menu == Some(Menu::Insert),
                        cx,
                    )
                    .child(icon(Icon::Plus, p.accent()))
                    .when(self.width >= 450., |d| d.child(crate::tr("Вставить"))),
                )
                .when(!narrow, |d| d.child(bar()))
            })
            .when(!self.quick, |d| {
                d.child(
                    btn("styles", "Стиль абзаца   Ctrl+Shift+P", style_open, cx)
                        .w(px(if self.width < 300. {
                            40.
                        } else if compact {
                            92.
                        } else {
                            120.
                        }))
                        .justify_between()
                        .aria_description(crate::tr(label))
                        .when(!style_open, |b| b.text_color(rgb(p.text)))
                        .child(div().min_w_0().truncate().child(if self.width < 300. {
                            "¶".into()
                        } else {
                            crate::tr(label)
                        }))
                        .child(icon(Icon::Down, ink(style_open))),
                )
                .child(
                    btn("task", "Задача", task, cx)
                        .child(glyph("task", ink(task)))
                        .when(!compact, |d| d.child(crate::tr("Задача"))),
                )
                .when(self.width >= 450., |d| d.child(bar()))
            })
            .when(!self.doc.quick_empty(), |d| {
                d.child(
                    btn("bold", "Жирный   Ctrl+B", self.doc.active("bold"), cx)
                        .w(px(mark_size))
                        .child(
                            div()
                                .text_size(px(16.))
                                .font_weight(FontWeight::BOLD)
                                .child("B"),
                        ),
                )
                .child(
                    btn("italic", "Курсив   Ctrl+I", self.doc.active("italic"), cx)
                        .w(px(mark_size))
                        .child(div().text_size(px(16.)).italic().child("I")),
                )
                .child(
                    btn(
                        "color",
                        "Цвет текста   Ctrl+Shift+C",
                        self.menu == Some(Menu::Color),
                        cx,
                    )
                    .w(px(mark_size))
                    .child(
                        div()
                            .text_size(px(15.))
                            .border_b_2()
                            .border_color(rgb(swatch))
                            .child("A"),
                    ),
                )
                .child(btn("link", "Ссылка   Ctrl+K", link, cx).child(glyph("link", ink(link))))
            })
            .when(self.quick, |d| {
                let count = self.body_for_save().len();
                d.when(count > 0, |d| {
                    let b = btn("find", "Найти запись   Ctrl+F", finding, cx)
                        .relative()
                        .child(crate::library_search::magnifier(ink(finding)))
                        .when(self.width >= 700., |b| b.child(crate::tr("Найти запись")));
                    #[cfg(feature = "screenshots")]
                    let b = crate::library_checks::watch_filter(b, "entry-find");
                    d.child(bar()).child(b)
                })
                .when(
                    count > 0 || self.doc.can_replay(false) || self.doc.can_replay(true),
                    |d| {
                        d.child(bar())
                            .child(history(false, cx))
                            .child(history(true, cx))
                    },
                )
                .when(self.width >= 840. || count == 0, |d| {
                    let status = self
                        .quick_status
                        .map(quick::Status::label)
                        .unwrap_or_else(|| {
                            crate::tr_format("Записей · {count}", &[("count", &count.to_string())])
                        });
                    d.child(div().ml_2().text_size(px(12.)).child(status))
                })
            })
            .when(!self.quick && !compact, |d| {
                d.child(bar())
                    .child(
                        btn("outdent", "Уменьшить отступ   Shift+Tab", false, cx)
                            .child(glyph("out", p.muted)),
                    )
                    .child(
                        btn("indent", "Увеличить отступ   Tab", false, cx)
                            .child(glyph("in", p.muted)),
                    )
                    .child(bar())
                    .child(
                        btn("find", "Найти и заменить   Ctrl+F", finding, cx)
                            .child(crate::library_search::magnifier(ink(finding))),
                    )
                    .child(history(false, cx))
                    .child(history(true, cx))
            })
            .when(!self.quick && compact, |d| {
                let open = self.menu == Some(Menu::More);
                d.child(
                    btn("more", "Ещё", open, cx)
                        .w(px(32.))
                        .gap(px(3.))
                        .children(
                            (0..3).map(|_| div().size(px(3.)).rounded_full().bg(rgb(ink(open)))),
                        ),
                )
            })
    }
}
// Use the same visual cues when the last five buttons move into the compact menu.
pub(super) fn overflow_icon(id: &str, color: u32) -> Option<AnyElement> {
    Some(match id {
        "outdent" => glyph("out", color).into_any_element(),
        "indent" => glyph("in", color).into_any_element(),
        "find" => crate::library_search::magnifier(color).into_any_element(),
        "undo" | "redo" => icon(Icon::History(id == "redo"), color).into_any_element(),
        _ => return None,
    })
}

// Paint monochrome line icons ourselves. Emoji fonts make checked boxes
// appear permanently active on Windows and macOS.
fn glyph(kind: &'static str, color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let at = |x, y| b.origin + point(px(x), px(y));
            let mut path = PathBuilder::stroke(px(1.25));
            let segments: &[&[(f32, f32)]] = match kind {
                "task" => &[
                    &[
                        (4., 1.5),
                        (12., 1.5),
                        (14.5, 4.),
                        (14.5, 12.),
                        (12., 14.5),
                        (4., 14.5),
                        (1.5, 12.),
                        (1.5, 4.),
                        (4., 1.5),
                    ],
                    &[(4.6, 8.), (7., 10.4), (11.5, 5.6)],
                ],
                "link" => crate::library_tools::LINK_GLYPH,
                _ => &[
                    &[(1., 3.), (15., 3.)],
                    &[(1., 13.), (15., 13.)],
                    &[(8., 6.5), (15., 6.5)],
                    &[(8., 9.5), (15., 9.5)],
                ],
            };
            for s in segments {
                path.move_to(at(s[0].0, s[0].1));
                for &(x, y) in &s[1..] {
                    path.line_to(at(x, y));
                }
            }
            if matches!(kind, "in" | "out") {
                let (a, c) = if kind == "in" { (2., 4.5) } else { (4.5, 2.) };
                path.move_to(at(a, 5.5));
                path.line_to(at(c, 8.));
                path.line_to(at(a, 10.5));
            }
            if let Ok(path) = path.build() {
                w.paint_path(path, rgb(color))
            }
        },
    )
    .size(px(16.))
    .flex_shrink_0()
}
