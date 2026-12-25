//! Toolbar and status bar for file / demo windows without a library profile.
use super::*;

impl MapView {
    // In file/demo windows the tab strip shares one row with the tools.
    // Reserve room for two drag targets and the overflow button before
    // switching to scrolling. Library windows have a dedicated tab strip.
    pub(crate) fn compact_standalone(&self, w: &Window) -> bool {
        let minimum = if self.explorer.tabs.len() >= 2 {
            1320.
        } else {
            1100.
        };
        self.idx >= FOLDERS && viewport(w).x < minimum
    }

    pub(super) fn standalone_header(
        &self,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let scene = self.scene();
        let dark = self.dark(w);
        let compact = self.compact_standalone(w);
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(px(HEADER))
            .px_4()
            .gap_1()
            .bg(rgb(pal.panel))
            .border_b_1()
            .border_color(rgb(pal.line))
            .when(
                !compact && (!self.imported || viewport(w).x >= 1240.),
                |h| {
                    h.child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child("Videron"),
                    )
                    .child(split(pal))
                },
            )
            .when(self.imported, |h| {
                h.child(
                    div()
                        .id("spaces")
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap_1()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .max_w(px(if compact { 122. } else { 208. }))
                        .when(self.io.store.is_some(), |d| {
                            d.rounded_md()
                                .px_2()
                                .py_1()
                                .cursor_pointer()
                                .hover(move |d| d.bg(rgb(pal.active)))
                                .on_click(
                                    cx.listener(|v, _, w, cx| v.act(Action::SessionMenu, w, cx)),
                                )
                        })
                        .child(div().min_w_0().truncate().child(self.display_space_name()))
                        .when(self.io.store.is_some(), |d| {
                            d.child(if session::warning(cx).is_some() {
                                "! ▾"
                            } else {
                                "▾"
                            })
                        }),
                )
                .when_some(self.archive.version.clone(), |h, title| {
                    h.child(div().text_color(rgb(pal.muted)).child(title))
                })
                .when_some(self.io.store.as_ref(), |h, store| {
                    h.when(!compact && store.encrypted(), |h| {
                        h.child(
                            div()
                                .mx_2()
                                .text_color(rgb(pal.muted))
                                .child(crate::tr("Зашифровано")),
                        )
                    })
                    .child(button(
                        "save-file",
                        self.io.auto.label(),
                        Action::SaveFile,
                        !self.io.auto.saved(),
                        pal,
                        cx,
                    ))
                    .child(button(
                        "copy-file",
                        if compact {
                            "Копия…"
                        } else {
                            "Зашифровать копию…"
                        },
                        Action::CopyFile,
                        false,
                        pal,
                        cx,
                    ))
                })
            })
            .when(!self.imported, |h| {
                h.child(button(
                    "demo",
                    "Пример",
                    Action::Scene(0),
                    self.idx == 0,
                    pal,
                    cx,
                ))
                .child(button(
                    "folders",
                    "Папки",
                    Action::Scene(FOLDERS),
                    self.idx >= FOLDERS && !self.grids_open,
                    pal,
                    cx,
                ))
                .child(button(
                    "grids",
                    "Сетки",
                    Action::Grids,
                    self.idx >= FOLDERS && self.grids_open,
                    pal,
                    cx,
                ))
                .child(button(
                    "large",
                    "10 000",
                    Action::Scene(1),
                    self.idx == 1,
                    pal,
                    cx,
                ))
            })
            .when(self.archive.source.is_some(), |h| {
                h.child(button(
                    "journal",
                    "История",
                    Action::Versions,
                    self.archive.open,
                    pal,
                    cx,
                ))
            })
            .child(self.tab_strip(w, pal, cx))
            .when(!self.listing(), |h| {
                h.when(self.maps[self.idx].markers.is_empty(), |h| {
                    h.child(auto_button(scene.automatic(), compact, pal, cx))
                        .child(split(pal))
                })
                .child(button("links", "Связи", Action::Links, self.links, pal, cx))
                .child(button("grid", "Точки", Action::Grid, self.grid, pal, cx))
                .child(button(
                    "titles",
                    "Подписи",
                    Action::Labels,
                    self.labels,
                    pal,
                    cx,
                ))
                .child(split(pal))
            })
            .child(button(
                "theme",
                if dark {
                    "Светлая тема"
                } else {
                    "Тёмная тема"
                },
                Action::Theme,
                false,
                pal,
                cx,
            ))
    }

    pub(super) fn standalone_footer(
        &self,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let scene = self.scene();
        let n = scene.count();
        let total = n + self.maps[self.idx].selected_ink.len();
        let caption = if self.labels && total <= 1 && viewport(w).x > 970. {
            self.label_hits
                .borrow()
                .hover
                .and_then(|i| scene.nodes.get(i))
                .or_else(|| {
                    if n == 1 {
                        scene.nodes.iter().find(|node| node.selected)
                    } else {
                        None
                    }
                })
        } else {
            None
        };
        let mut hidden_caption = false;
        let info = if let Some(drop) = &self.stage_drop {
            drop.summary.clone()
        } else if let Some(error) = self.io.auto.error {
            crate::tr_owned(error)
        } else if let Some(notice) = self.notice {
            crate::tr_owned(notice)
        } else if self.skipped > 0 {
            crate::tr_format(
                "Пропущено правок  {count}",
                &[("count", &self.skipped.to_string())],
            )
        } else if let Some(hint) = self.grid_hint() {
            crate::tr_owned(hint)
        } else if let Some(node) = caption {
            if node.locked {
                hidden_caption = true;
                String::new()
            } else {
                let mut title = node.title.chars().take(26).collect::<String>();
                if node.title.len() > title.len() {
                    title.push('…');
                }
                title
            }
        } else if total > 0 {
            crate::tr_format("Выбрано  {total}", &[("total", &total.to_string())])
        } else if self.grids_open && self.idx == FOLDERS && !self.listing() && viewport(w).x > 970.
        {
            crate::tr_format(
                "{count}   ·   Перетащите файл .json или .space в окно",
                &[(
                    "count",
                    &quantity(scene.nodes.len(), ["заметка", "заметки", "заметок"]),
                )],
            )
        } else {
            format!(
                "{}   ·   {}",
                quantity(scene.nodes.len(), ["заметка", "заметки", "заметок"]),
                quantity(
                    scene.links.len() + self.maps[self.idx].outgoing.len(),
                    ["связь", "связи", "связей"]
                )
            )
        };
        let (undo, redo) = if self.idx >= FOLDERS {
            (
                self.board.can_undo() || self.can_undo_import(),
                self.board.can_redo(),
            )
        } else {
            (scene.can_undo(), scene.can_redo())
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(px(FOOTER))
            .px_3()
            .gap_1()
            .bg(rgb(pal.panel))
            .border_t_1()
            .border_color(rgb(pal.line))
            .when(!self.listing(), |f| {
                f.child(button(
                    "pick",
                    "Выделить",
                    Action::Hand(false),
                    !self.hand && !self.space && self.drawing.choosing(),
                    pal,
                    cx,
                ))
                .child(button(
                    "pan",
                    "Двигать карту",
                    Action::Hand(true),
                    self.hand || self.space,
                    pal,
                    cx,
                ))
                .child(split(pal))
            })
            .child(div().when(!undo, |d| d.opacity(0.38)).child(button(
                "undo",
                "Отменить",
                Action::Undo(false),
                false,
                pal,
                cx,
            )))
            .child(div().when(!redo, |d| d.opacity(0.38)).child(button(
                "redo",
                "Повторить",
                Action::Undo(true),
                false,
                pal,
                cx,
            )))
            .child(split(pal))
            .child(button(
                "open-file",
                "Открыть файл…",
                Action::OpenFile,
                false,
                pal,
                cx,
            ))
            .child(div().flex_1())
            .child(div().min_w_0().truncate().text_color(rgb(pal.muted)).child(
                protected_title::label("status-mask", hidden_caption, pal.muted, || info),
            ))
            .when(n > 0 && !self.listing(), |f| {
                let only_seats = self.idx >= FOLDERS
                    && scene
                        .nodes
                        .iter()
                        .filter(|n| n.selected)
                        .all(|n| scene.seated(n));
                f.child(button(
                    "pin",
                    if only_seats {
                        "Извлечь из сетки"
                    } else if scene
                        .nodes
                        .iter()
                        .any(|n| n.selected && !n.pinned && !scene.seated(n))
                    {
                        "Закрепить"
                    } else {
                        "Открепить"
                    },
                    if only_seats {
                        Action::ReleaseSeats
                    } else {
                        Action::Pin
                    },
                    false,
                    pal,
                    cx,
                ))
            })
            .child(div().flex_1())
            .when(!self.listing(), |f| {
                f.child(self.camera_button(
                    button(
                        "minus",
                        "−",
                        Action::Zoom(self.zoom_step(false)),
                        false,
                        pal,
                        cx,
                    ),
                    "minus",
                    pal,
                ))
                .child(
                    div()
                        .id("reset")
                        .map(|d| self.camera_button(d, "reset", pal))
                        .w(px(48.))
                        .cursor_pointer()
                        .text_center()
                        .hover(move |b| b.text_color(rgb(pal.highlight)))
                        .on_click(cx.listener(|v, _, w, cx| v.act(Action::Reset, w, cx)))
                        .child(format!("{:.0}%", scene.camera.zoom * 100.)),
                )
                .child(self.camera_button(
                    button(
                        "plus",
                        "+",
                        Action::Zoom(self.zoom_step(true)),
                        false,
                        pal,
                        cx,
                    ),
                    "plus",
                    pal,
                ))
                .child(self.camera_button(
                    button("fit", "Уместить", Action::Fit, false, pal, cx),
                    "fit",
                    pal,
                ))
            })
    }
}
