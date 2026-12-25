//! Popup layout and input field. Only construct the active section:
//! scope picker, occurrence list, creation shortcut or matching notes.
use super::*;

impl MapView {
    pub(crate) fn search_button(
        &self,
        width: f32,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.map_search.is_some() {
            return self.map_search_button(width, pal, cx);
        }
        let label = crate::tr("Поиск по заметкам");
        let shortcut = if cfg!(target_os = "macos") {
            "⌘ K"
        } else {
            "Ctrl K"
        };
        crate::accessible_button(div().id("search-notes"), "search-notes", label.clone())
            .aria_keyshortcuts(shortcut)
            .w(px(width))
            .h(px(33.))
            .flex()
            .items_center()
            .px(px(12.))
            .gap(px(9.))
            .rounded(px(10.))
            .bg(rgb(pal.panel))
            .text_size(px(13.))
            .text_color(rgb(pal.muted))
            .cursor(CursorStyle::IBeam)
            .hover(move |d| d.bg(rgb(pal.inset())))
            .child(magnifier(pal.muted))
            .child(div().min_w_0().flex_1().truncate().child(label))
            .when(width >= 215., |d| {
                d.child(
                    div()
                        .rounded(px(5.))
                        .px(px(6.))
                        .py(px(2.))
                        .bg(rgb(pal.navigation()))
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(shortcut),
                )
            })
            .on_click(cx.listener(|v, _, w, cx| v.open_search(w, cx)))
            .into_any_element()
    }

    fn search_heading(&self) -> (Option<String>, &'static str, Option<Bounds<Pixels>>) {
        match &self.search.purpose {
            Purpose::Search => (
                None,
                self.search
                    .error
                    .unwrap_or(if self.search.running.is_some() {
                        "Ищу…"
                    } else if self.search.filters.restricts_notes() && self.search.query.is_empty()
                    {
                        "Нет заметок с такими фильтрами"
                    } else if self.search.query.is_empty() {
                        "Нет доступных заметок"
                    } else if self.search.filters.active() {
                        "С такими фильтрами совпадений нет"
                    } else {
                        "Ничего не найдено"
                    }),
                None,
            ),
            Purpose::Link(from) => {
                let hidden = crate::tr("Зашифрованная заметка");
                (
                    Some(crate::tr_format(
                        "Связать с заметкой · {name}",
                        &[(
                            "name",
                            self.maps[FOLDERS..]
                                .iter()
                                .flat_map(|m| &m.scene.nodes)
                                .find(|n| &n.id == from)
                                .map(|n| {
                                    if n.locked {
                                        hidden.as_str()
                                    } else {
                                        n.title.as_str()
                                    }
                                })
                                .unwrap_or_default(),
                        )],
                    )),
                    if !self.search.query.is_empty() {
                        "Ничего не найдено"
                    } else if self.maps[FOLDERS..]
                        .iter()
                        .map(|m| m.scene.nodes.len())
                        .sum::<usize>()
                        < 2
                    {
                        "Других заметок пока нет"
                    } else {
                        "Все заметки уже связаны"
                    },
                    None,
                )
            }
            Purpose::Tag { tag, anchor, .. } => (
                Some(format!("#{tag}")),
                if self.search.query.is_empty() {
                    "Этот тег пока есть только здесь"
                } else {
                    "Ничего не найдено"
                },
                *anchor,
            ),
        }
    }

    pub(crate) fn search_menu(
        &mut self,
        w: &mut Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.search.refresh {
            self.request_search(self.search.query.clone(), false, w, cx);
        }
        let Some(input) = &self.search.input else {
            return div().into_any_element();
        };
        let dark = self.dark(w);
        if input.read(cx).dark != dark {
            input.update(cx, |field, cx| {
                field.dark = dark;
                cx.notify();
            });
        }
        let width = self.search_width(w).min(self.search.purpose.max_width());
        let sidebar = self.sidebar(w);
        let left = sidebar + (viewport(w).x - sidebar - width) / 2.;
        let global = matches!(self.search.purpose, Purpose::Search);
        let count = self.search.matches.len();
        let filters = self.workspace_query();
        let expanded = filters && self.search.filters.expanded;
        let project = filters && self.archive.version.is_none();
        let map_footer = project
            && self.search.filters.picker.is_none()
            && self.search.map_action() == Submit::Highlight
            && (count > 0 || self.search.running.is_some());
        let window_height = f32::from(w.viewport_size().height);
        // Keep the search box stable while typing, even when a short window
        // must fit expanded filters, a paged grid and all four note types.
        let popup_y =
            if expanded && matches!(self.search.filters.scope, search_scope::Scope::Grid { .. }) {
                self.view_top().min((window_height - 464.).max(0.))
            } else {
                self.view_top()
            };
        let space = if global {
            window_height
                - popup_y
                - if expanded { 256. } else { 117. }
                - if map_footer { 37. } else { 0. }
        } else {
            self.map_size(w).y - 84.
        };
        let height = (count as f32 * 46.)
            .clamp(
                if self.search.error.is_some() {
                    74.
                } else {
                    46.
                },
                322.,
            )
            .min(space.max(62.));
        let (heading, empty, anchor) = self.search_heading();
        let (left, top) = if let Some(b) = anchor {
            let view = w.viewport_size();
            let x = f32::from(b.origin.x)
                .min((f32::from(view.width) - width - 10.).max(8.))
                .max(8.);
            let below = f32::from(b.bottom_right().y) + 6.;
            let h = height + 98.;
            let y = if below + h < f32::from(view.height) {
                below
            } else {
                (f32::from(b.origin.y) - h)
                    .max(8.)
                    .min((f32::from(view.height) - h - 4.).max(8.))
            };
            (x, y)
        } else {
            (left, popup_y + 6.)
        };
        let popup = crate::surfaces::popup(pal)
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .flex()
            .flex_col()
            .p_2()
            .gap_1()
            .text_size(px(13.))
            .text_color(rgb(pal.text))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when_some(heading, |d, title| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .px_1()
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(
                            crate::session_panel::control("close-matches", pal, false)
                                .child("×")
                                .on_click(cx.listener(|v, _, w, cx| v.cancel_search(w, cx))),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .rounded(px(9.))
                    .bg(rgb(pal.bg))
                    .border_1()
                    .border_color(rgb(pal.accent()).alpha(0.7))
                    .px_2()
                    .py_1()
                    .child(magnifier(pal.muted))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(input.clone())
                            .when(input.read(cx).as_str().is_empty(), |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top(px(5.))
                                        .left_1()
                                        .text_color(rgb(pal.muted))
                                        .child(crate::tr(
                                            if matches!(self.search.purpose, Purpose::Search) {
                                                "Название, текст или #тег"
                                            } else {
                                                "Название или путь папки"
                                            },
                                        )),
                                )
                            }),
                    )
                    .child(
                        div()
                            .min_w(px(16.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.))
                            .text_color(rgb(pal.muted))
                            .child(if let Some(job) = &self.search.running {
                                job.indicator(pal).into_any_element()
                            } else {
                                div().child(count.to_string()).into_any_element()
                            }),
                    )
                    .when(global && !input.read(cx).as_str().is_empty(), |d| {
                        d.child(
                            crate::session_panel::control("clear-global-query", pal, false)
                                .child("×")
                                .on_click(cx.listener(|v, _, w, cx| {
                                    if let Some(input) = v.search.input.clone() {
                                        input.update(cx, |field, cx| {
                                            field.replace_text_in_range(
                                                Some(0..usize::MAX),
                                                "",
                                                w,
                                                cx,
                                            );
                                            field.focus_handle(cx).focus(w, cx);
                                        });
                                        v.sync_search(w, cx);
                                    }
                                })),
                        )
                    }),
            )
            .when(filters, |d| d.child(self.search_filters(pal, width, cx)));
        let popup = if let Some(choices) = self.scope_list(pal, space.max(62.), cx) {
            popup.child(choices)
        } else if let Some(rows) = self.occurrence_list(pal, space.max(98.), cx) {
            popup.child(rows)
        } else if let Some(offer) = &self.search.creation {
            popup.child(self.creation_button(offer, width, space, pal, cx))
        } else {
            popup.child(
                div()
                    .h(px(height))
                    .when(count > 0, |d| d.child(self.result_list(width, pal, cx)))
                    .when(count == 0, |d| {
                        d.flex()
                            .items_center()
                            .justify_center()
                            .child(self.search_empty(empty, pal, cx))
                    }),
            )
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| v.cancel_search(w, cx)),
            )
            .child(popup.when(map_footer, |d| {
                d.child(self.search_map_footer(width, pal, cx))
            }))
            .into_any_element()
    }
}
