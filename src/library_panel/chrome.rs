//! Persistent sidebar and header, empty workspace and switching overlay.
use super::*;

impl MapView {
    pub(crate) fn library_sidebar(&self, w: &Window, p: Palette, cx: &mut Context<Self>) -> Div {
        div()
            .w(px(self.sidebar(w)))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(p.navigation()))
            .text_size(px(13.))
            .child(
                div()
                    .border_r_1()
                    .border_color(rgb(p.divider()))
                    .child(self.library_sidebar_top(p, cx)),
            )
            .child(div().flex_1().min_h_0().child(self.tree(p, w, cx)))
            .child(
                div()
                    .border_r_1()
                    .border_color(rgb(p.divider()))
                    .child(self.library_sidebar_bottom(p, cx)),
            )
    }
    pub(crate) fn library_header(&self, w: &Window, p: Palette, cx: &mut Context<Self>) -> Div {
        let available = viewport(w).x - self.sidebar(w);
        let wide = available > 720.;
        let nested = self.folder_path_active();
        let layouts = self.folder_layout_in_header();
        let extra = if !layouts {
            0.
        } else if wide {
            84.
        } else {
            32.
        };
        let (search, path) = breadcrumbs::widths(
            available - extra,
            wide,
            nested,
            self.library.shared_note.is_some(),
        );
        let crumb = row()
            .flex_1()
            .gap_1()
            .min_w_0()
            .overflow_hidden()
            .text_color(rgb(p.muted))
            .child(
                control("tree-switch", p, false)
                    .flex_shrink_0()
                    .child(icon(Symbol::Panel, p.muted))
                    .on_click(
                        cx.listener(|v, _, w, cx| v.act(Action::Browse(Browse::ToggleTree), w, cx)),
                    ),
            )
            .when(nested, |d| d.child(self.folder_path(path, p, cx)))
            .when(!nested && (wide || self.sidebar(w) == 0.), |d| {
                d.child(div().h(px(15.)).w(px(1.)).bg(rgb(p.divider())))
                    .child(
                        control("crumb-library", p, false)
                            .min_w_0()
                            .max_w(px(138.))
                            .child(div().truncate().child(self.display_space_name()))
                            .on_click(cx.listener(|v, _, w, cx| v.act(Action::SessionMenu, w, cx))),
                    )
            })
            .when(!nested && wide, |d| {
                let here = if self.listing() && self.explorer.scope.global() {
                    crate::tr_owned(self.explorer.scope.label())
                } else if self.idx > FOLDERS {
                    self.maps[self.idx].title.clone()
                } else if self.listing() {
                    crate::tr_owned("Список")
                } else {
                    crate::tr_owned("Карта")
                };
                d.child(icon(Symbol::Chevron, p.muted)).child(
                    control("crumb-page", p, false)
                        .min_w_0()
                        .px_0()
                        .text_color(rgb(p.text))
                        .child(div().truncate().child(here))
                        .on_click(
                            cx.listener(|v, _, w, cx| {
                                v.act(Action::Browse(Browse::Jump(0)), w, cx)
                            }),
                        ),
                )
            });
        let mut switch = row().gap_0().rounded(px(10.)).p(px(3.)).bg(rgb(p.inset()));
        let tiles = layouts && self.show_tiles();
        let map = if layouts {
            Browse::FolderTiles(false)
        } else {
            Browse::List(false)
        };
        let modes = [
            ("mode-map", "Карта", map, !self.listing() && !tiles),
            ("mode-tiles", "Плитки", Browse::FolderTiles(true), tiles),
            ("mode-list", "Список", Browse::List(true), self.listing()),
        ];
        let mut mode_palette = p;
        mode_palette.active = p.panel;
        for (id, label, action, active) in modes {
            if !layouts && matches!(action, Browse::FolderTiles(true)) {
                continue;
            }
            let color = if active { p.accent() } else { p.muted };
            let glyph = match action {
                Browse::List(true) => icon(Symbol::List, color).into_any_element(),
                Browse::FolderTiles(true) => {
                    library_tools::icon(library_tools::Icon::Grid, color).into_any_element()
                }
                _ => icon(Symbol::Map, color).into_any_element(),
            };
            let name = crate::tr(label);
            let button =
                crate::accessible_button(control(id, mode_palette, active), id, name.clone())
                    .aria_toggled(active.into())
                    .h(px(26.))
                    .rounded(px(7.))
                    .when(active, |d| d.shadow_sm().font_weight(FontWeight::SEMIBOLD))
                    .gap_1()
                    .text_color(rgb(color))
                    .child(glyph)
                    .when(wide, |d| d.child(name))
                    .when(!wide, |d| {
                        d.tooltip(move |_, cx| {
                            cx.new(move |_| library_tools::Hint(label, p)).into()
                        })
                    })
                    .on_click(cx.listener(move |v, _, w, cx| v.act(Action::Browse(action), w, cx)));
            #[cfg(feature = "screenshots")]
            let button = library_checks::watch_filter(button, id);
            switch = switch.child(button);
        }
        row()
            .h(px(HEADER))
            .flex_shrink_0()
            .px(px(16.))
            .gap_2()
            .text_size(px(13.))
            .border_b_1()
            .border_color(rgb(p.divider()))
            .bg(rgb(p.navigation()))
            .child(crumb)
            .when_some(self.library.shared_note.as_ref(), |d, a| {
                d.child(
                    session_panel::password_control("agent-access", p)
                        .bg(rgb(p.active))
                        .max_w(px(if wide { 144. } else { 96. }))
                        .child(div().size(px(7.)).rounded_full().bg(rgb(
                            match a.acp.as_ref().map(|s| s.status()) {
                                Some(videron_map::acp::Status::Permission) => {
                                    if p.bg == DARK.bg {
                                        0xffcd74
                                    } else {
                                        0x9c5d00
                                    }
                                }
                                Some(videron_map::acp::Status::Failed) => danger(p),
                                Some(videron_map::acp::Status::Stopped) => p.muted,
                                _ => p.outline[2],
                            },
                        )))
                        .child(div().min_w_0().truncate().child(crate::tr(
                            if let Some(s) = &a.acp {
                                s.label()
                            } else {
                                "MCP"
                            },
                        )))
                        .when(wide && a.acp.is_none(), |d| {
                            d.child(div().max_w(px(95.)).truncate().child(a.client.name.clone()))
                        })
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.catalog_action(Command::Agent(mcp_ui::Action::Open(None)), w, cx)
                        })),
                )
            })
            .child(self.search_button(search, p, cx))
            .child(
                row()
                    .when(!nested, |r| r.flex_1())
                    .when(nested, |r| r.flex_shrink_0())
                    .min_w_0()
                    .justify_end()
                    .child(switch),
            )
    }

    pub(crate) fn empty_workspace(&self) -> bool {
        let map = &self.maps[self.idx];
        self.idx == FOLDERS
            && !self.drawing.open
            && self.draft.is_none()
            && map.scene.nodes.is_empty()
            && map.markers.is_empty()
            && map.grids.is_empty()
            && map.ink.is_empty()
    }
    pub(crate) fn empty_hint(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let demo = self.io.store.as_ref().is_some_and(Store::demo_available);
        let action = |id: &'static str, glyph, label: &'static str| {
            let label = crate::tr(label);
            crate::accessible_button(
                library_tools::tracked(control(id, p, false), id),
                id,
                label.clone(),
            )
            .child(icon(glyph, p.muted))
            .child(label)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        div()
            .absolute()
            .top(relative(0.42))
            .left_0()
            .right_0()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .text_size(px(13.))
            .text_color(rgb(p.muted))
            .child(
                heading()
                    .text_color(rgb(p.text))
                    .child(crate::tr("Здесь пока пусто")),
            )
            .child(
                row()
                    .flex_wrap()
                    .justify_center()
                    .child(
                        action("empty-note", Symbol::Plus, "Создать заметку")
                            .on_click(cx.listener(|v, _, w, cx| v.act(Action::NewNote, w, cx))),
                    )
                    .when(self.can_connect(), |d| {
                        d.child(
                            action("empty-import", Symbol::Folder, "Импорт заметок…").on_click(
                                cx.listener(|v, _, w, cx| {
                                    v.catalog_action(
                                        Command::Import(import_ui::Action::Open),
                                        w,
                                        cx,
                                    )
                                }),
                            ),
                        )
                    })
                    .when(demo, |d| {
                        d.child(action("empty-demo", Symbol::Map, "Пример карты").on_click(
                            cx.listener(|v, _, w, cx| v.catalog_action(Command::Demo, w, cx)),
                        ))
                    }),
            )
    }

    pub(crate) fn switch_progress(
        &self,
        w: &Window,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.io.busy.is_some() && self.library.switch_hold.is_some() && w.is_visible() {
            return div().absolute().inset_0().occlude().into_any_element();
        }
        self.io_panel(w, p, cx)
    }
}
