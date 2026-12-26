//! Navigation, virtual tree and list panes, and inline naming.
use super::*;

impl MapView {
    pub(crate) fn nav_bar(&self, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let page = self.idx - FOLDERS;
        let path = self.explorer.index.path(page);
        let mut row = div()
            .flex()
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .h(px(NAV))
            .px_3()
            .border_b_1()
            .border_color(rgb(pal.line))
            .bg(rgb(pal.panel))
            .child(button(
                "tree",
                "Дерево",
                Action::Browse(Browse::ToggleTree),
                self.explorer.tree,
                pal,
                cx,
            ))
            .child(split(pal));
        if !self.trail.is_empty() {
            row = row.child(button(
                "folder-back",
                "← Назад",
                Action::Back,
                false,
                pal,
                cx,
            ));
        }
        let mut crumbs = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_1()
            .overflow_hidden();
        for (i, &id) in path.iter().enumerate() {
            if i > 0 && i + 2 < path.len() {
                if i == 1 {
                    crumbs = crumbs.child("…");
                }
                continue;
            }
            if i > 0 {
                crumbs = crumbs.child(div().text_color(rgb(pal.muted)).child(" / "));
            }
            crumbs = crumbs.child(
                div()
                    .id(("path", id))
                    .min_w_0()
                    .max_w(px(if id == page { 280. } else { 120. }))
                    .px_1()
                    .py_1()
                    .truncate()
                    .text_size(px(13.))
                    .when(id == page, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when(id != page, |d| {
                        d.cursor_pointer()
                            .text_color(rgb(pal.muted))
                            .hover(move |d| d.text_color(rgb(pal.highlight)))
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.act(Action::Browse(Browse::Jump(id)), w, cx)
                            }))
                    })
                    .child(page_title(&self.maps, id)),
            );
        }
        row = row.child(crumbs);
        if page > 0 {
            row = row
                .when(!self.explorer.pane.open, |r| {
                    r.child(button(
                        "float-folder",
                        "Поверх карты",
                        Action::Browse(Browse::Float(page)),
                        false,
                        pal,
                        cx,
                    ))
                })
                .child(button(
                    "rename",
                    "Переименовать",
                    Action::Browse(Browse::Rename),
                    false,
                    pal,
                    cx,
                ))
                .child(split(pal));
        }
        if self.listing() {
            row = row.child(button(
                "list-new",
                "+ Папка",
                Action::Edit(Edit::NewFolder),
                false,
                pal,
                cx,
            ));
        }
        row.child(button(
            "as-map",
            "Карта",
            Action::Browse(Browse::List(false)),
            !self.listing(),
            pal,
            cx,
        ))
        .child(button(
            "as-list",
            "Список",
            Action::Browse(Browse::List(true)),
            self.listing(),
            pal,
            cx,
        ))
        .into_any_element()
    }
    pub(crate) fn tree(&self, pal: Palette, w: &Window, cx: &mut Context<Self>) -> AnyElement {
        let divider = if self.explorer.resizing.is_some() || self.explorer.divider_focused() {
            1.
        } else if let Some(start) = self.explorer.divider_hover {
            if self.reduced_motion(cx) {
                1.
            } else {
                library_panel::phase(Some(start), 0.15, w)
            }
        } else {
            0.
        };
        let show_root = self.explorer.press.as_ref().is_some_and(|p| p.allow_root)
            || (self.idx > FOLDERS && self.moves_to_tree());
        div()
            .id("folder-tree")
            .role(accesskit::Role::Tree)
            .aria_label(crate::tr("Папки и заметки"))
            .relative()
            .flex_shrink_0()
            .h_full()
            .w(px(self.sidebar(w)))
            .py(px(TREE_PAD))
            .px_1()
            .border_r_1()
            .border_color(rgb(pal.divider()))
            .bg(rgb(if self.library.profile.is_some() {
                pal.navigation()
            } else {
                pal.panel
            }))
            .child(self.rows_view(true, pal, cx))
            // Cover the heading during a drag. The list keeps its origin and
            // scroll offset, even when the real root row is far above it.
            .when(show_root, |d| {
                let hot = self.drop_folder() == Some(0);
                let color = if hot { pal.panel } else { pal.highlight };
                let root = div()
                    .id("tree-drop-root")
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(-TREE_ROW))
                    .h(px(TREE_ROW))
                    .bg(rgb(if hot { pal.highlight } else { pal.panel }))
                    .text_color(rgb(color))
                    .flex()
                    .items_center()
                    .px_3()
                    .gap_2()
                    .child(icon(true, color))
                    .child(crate::tr("Верхний уровень"));
                #[cfg(feature = "screenshots")]
                let root = library_checks::watch_filter(root, "tree-drop-root");
                d.child(root)
            })
            .child(
                div()
                    .id("tree-resize")
                    .absolute()
                    .right_0()
                    .top_0()
                    .bottom_0()
                    .w(px(5.))
                    .cursor(CursorStyle::ResizeLeftRight)
                    .on_hover(cx.listener(|v, active: &bool, _, cx| {
                        v.explorer.divider_hover = active.then(std::time::Instant::now);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .absolute()
                            .right_0()
                            .top_0()
                            .bottom_0()
                            .w(px(2.))
                            .bg(rgb(pal.highlight).alpha(divider)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, e: &MouseDownEvent, _, cx| {
                            v.cancel_drag();
                            if e.click_count == 2 {
                                v.explorer.width = 224.;
                                cx.notify();
                            } else {
                                v.explorer.resizing = Some(v.explorer.width);
                                cx.notify();
                            }
                            cx.stop_propagation();
                        }),
                    ),
            )
            .into_any_element()
    }
    pub(crate) fn list_view(&self, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = &self.maps[self.idx];
        let extras = m.ink.len() + m.grids.len();
        let mut list = div()
            .id("folder-list")
            .role(accesskit::Role::ListBox)
            .aria_label(crate::tr("Папки и заметки"))
            .when(self.explorer.pane.open, |d| d.rounded_b_xl())
            .min_w_0()
            .min_h_0()
            .flex_1()
            .flex()
            .flex_col()
            .bg(rgb(pal.bg))
            .px_4()
            .py_2()
            .when(!self.explorer.selection.is_empty(), |d| d.pb(px(66.)));
        list = list.child(self.collection_filters(pal, cx));
        if extras > 0 && !self.explorer.scope.global() {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_1()
                    .child(div().text_color(rgb(pal.muted)).child(crate::tr_format(
                        "Рисунки и сетки на карте · {extras}",
                        &[("extras", &extras.to_string())],
                    )))
                    .child(button(
                        "show-art",
                        "Показать на карте",
                        Action::Browse(self.folder_map_action()),
                        false,
                        pal,
                        cx,
                    )),
            );
        }
        if self.explorer.entries.is_empty() {
            list = list.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(pal.muted))
                    .child(crate::tr(self.explorer.scope.empty_label())),
            );
        } else {
            list = list.child(
                div()
                    .min_h_0()
                    .flex_1()
                    .child(self.rows_view(false, pal, cx)),
            );
        }
        list.into_any_element()
    }
    pub(crate) fn name_panel(&self, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let name = self.explorer.naming.as_ref().unwrap();
        let create = name.target.is_none();
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(self.view_top() + 24.))
            .bg(rgba(0x00000023))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| v.act(Action::Browse(Browse::NameEnd(false)), w, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .shadow_md()
                    .border_1()
                    .border_color(rgb(pal.line))
                    .bg(rgb(pal.panel))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::tr(if create {
                                "Новая папка"
                            } else {
                                "Изменить папку"
                            })),
                    )
                    .child(
                        div()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(pal.highlight))
                            .bg(rgb(pal.bg))
                            .px_2()
                            .py_1()
                            .child(name.input.clone()),
                    )
                    .child(stage_panel::swatches(name.color, pal, cx))
                    .when_some(name.error, |d, msg| {
                        d.child(
                            div()
                                .max_w(px(318.))
                                .text_color(rgb(pal.outline[3]))
                                .child(crate::tr(msg)),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_1()
                            .child(button(
                                "name-cancel",
                                "Отмена",
                                Action::Browse(Browse::NameEnd(false)),
                                false,
                                pal,
                                cx,
                            ))
                            .child(button(
                                "name-ok",
                                if create {
                                    "Создать"
                                } else {
                                    "Сохранить"
                                },
                                Action::Browse(Browse::NameEnd(true)),
                                true,
                                pal,
                                cx,
                            )),
                    ),
            )
            .into_any_element()
    }
}
