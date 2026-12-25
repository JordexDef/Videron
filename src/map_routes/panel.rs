//! The route list, stop inspector and transport stay on the map.
use super::*;
use crate::{
    library_tools::{Hint, Icon, icon},
    session_panel::control,
};

fn action(
    id: impl Into<ElementId>,
    cmd: Cmd,
    tip: &'static str,
    enabled: bool,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    let mut button = pal;
    if matches!(cmd, Cmd::Save) {
        button.line = pal.highlight;
        button.active = pal.muted;
    }
    let d = control(id, button, false)
        .flex_shrink_0()
        .h(px(28.))
        .min_w(px(28.))
        .px_1()
        .tooltip(move |_, cx| cx.new(move |_| Hint(tip, pal)).into());
    if !enabled {
        return d.opacity(0.35).cursor_default();
    }
    d.on_click(cx.listener(move |v, _, w, cx| v.route_cmd(cmd, w, cx)))
}
fn panel(id: &'static str, pal: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .occlude()
        .flex()
        .bg(rgb(pal.panel))
        .border_1()
        .border_color(rgb(pal.line))
        .rounded(px(11.))
        .shadow_md()
        .p(px(10.))
        .text_size(px(13.))
        .text_color(rgb(pal.text))
        .cursor_default()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_move(|_, _, cx| cx.stop_propagation())
}
fn close(pal: Palette, cx: &mut Context<MapView>) -> crate::session_panel::Control {
    action("route-close", Cmd::Exit, "Закрыть  ·  Esc", true, pal, cx)
        .text_size(px(17.))
        .child("×")
}
fn ellipsis(name: impl Into<SharedString>) -> Div {
    div().min_w_0().truncate().child(name.into())
}
fn line(pal: Palette) -> Div {
    div().flex_shrink_0().h(px(1.)).bg(rgb(pal.line))
}
fn title(text: &str) -> String {
    if text.trim().is_empty() {
        crate::tr_owned("Без названия")
    } else {
        text.to_string()
    }
}
fn heading(text: impl Into<SharedString>) -> Div {
    ellipsis(text).flex_1().font_weight(FontWeight::SEMIBOLD)
}
fn subtitle(text: impl Into<SharedString>, pal: Palette) -> Div {
    ellipsis(text).text_size(px(12.)).text_color(rgb(pal.muted))
}
fn number(i: usize, pal: Palette, active: bool) -> Div {
    div()
        .min_w(px(21.))
        .px_1()
        .h(px(21.))
        .line_height(px(21.))
        .rounded_full()
        .text_center()
        .bg(rgb(if active { pal.outline[1] } else { pal.active }))
        .text_size(px(11.))
        .text_color(rgb(if active { pal.bg } else { pal.text }))
        .child((i + 1).to_string())
}

impl MapView {
    fn player(&self, pl: &Player, view: Pos, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let at = pl.stops[pl.current].place;
        let name = title(&self.maps[at.page].scene.nodes[at.node].title);
        let route = &self.explorer.routes.catalog[pl.route];
        let last = pl.current + 1 == pl.stops.len();
        let width = (view.x - 24.).clamp(244., 410.);
        let next = if last {
            action("route-next", Cmd::Exit, "Завершить маршрут", true, pal, cx)
                .bg(rgb(pal.active))
                .child(icon(Icon::Check, pal.outline[2]))
        } else {
            action(
                "route-next",
                Cmd::Step(1),
                "Следующая остановка  ·  →",
                true,
                pal,
                cx,
            )
            .bg(rgb(pal.active))
            .text_size(px(17.))
            .child("→")
        };
        panel("route-player", pal)
            .opacity(self.transition.routes_opacity())
            .bottom(px(18.))
            .left(px((view.x - width) * 0.5))
            .items_center()
            .gap_1()
            .w(px(width))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .pl_1()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(subtitle(route.name.clone(), pal))
                    .child(ellipsis(name).font_weight(FontWeight::SEMIBOLD)),
            )
            .child(
                action(
                    "route-prev",
                    Cmd::Step(-1),
                    "Предыдущая остановка  ·  ←",
                    pl.current > 0,
                    pal,
                    cx,
                )
                .text_size(px(17.))
                .child("←"),
            )
            .child(
                div()
                    .min_w(px(41.))
                    .text_center()
                    .text_color(rgb(pal.muted))
                    .text_size(px(12.))
                    .child(format!("{} / {}", pl.current + 1, pl.stops.len())),
            )
            .child(next)
            .child(div().h(px(18.)).w(px(1.)).mx_1().bg(rgb(pal.line)))
            .child(close(pal, cx))
            .into_any_element()
    }

    fn catalog_panel(
        &self,
        delete: Option<usize>,
        view: Pos,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = &self.explorer.routes;
        state.choices.begin_frame();
        let choice = |id: ElementId, cmd: Cmd, tip, enabled, cx: &mut Context<Self>| {
            let button = action(id, cmd, tip, enabled, pal, cx);
            if enabled && (delete.is_none() || matches!(cmd, Cmd::Delete(_) | Cmd::CancelDelete)) {
                state.choices.row(button, &cmd, pal)
            } else {
                button
            }
        };
        let list = div()
            .id("route-catalog")
            .overflow_y_scroll()
            .track_scroll(&state.choices.scroll)
            .max_h(px((view.y - 190.).clamp(65., 400.)))
            .children(state.catalog.iter().enumerate().map(|(i, r)| {
                let row = div().flex().gap_1().h(px(36.)).items_center();
                if delete == Some(i) {
                    return row
                        .child(
                            ellipsis(crate::tr_format("Удалить «{name}»?", &[("name", &r.name)]))
                                .flex_1(),
                        )
                        .child(
                            choice("keep-route".into(), Cmd::CancelDelete, "Отмена", true, cx)
                                .child(crate::tr("Отмена")),
                        )
                        .child(
                            choice(
                                "confirm-route".into(),
                                Cmd::Delete(i),
                                "Удалить только маршрут",
                                true,
                                cx,
                            )
                            .text_color(rgb(pal.outline[3]))
                            .child(crate::tr("Удалить")),
                        );
                }
                let count = state.count(r, &self.maps);
                let label = if count == 0 {
                    "Нет доступных остановок"
                } else {
                    "Пройти маршрут"
                };
                row.child(
                    choice(("play-route", i).into(), Cmd::Play(i), label, count > 0, cx)
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(pal.outline[1]))
                                .child("▶"),
                        )
                        .child(ellipsis(r.name.clone()).flex_1())
                        .child(subtitle(count.to_string(), pal)),
                )
                .child(
                    choice(
                        ("edit-route", i).into(),
                        Cmd::Edit(i),
                        "Изменить маршрут",
                        true,
                        cx,
                    )
                    .child(icon(Icon::Pen, pal.muted)),
                )
                .child(
                    choice(
                        ("del-route", i).into(),
                        Cmd::Remove(i),
                        "Удалить маршрут…",
                        true,
                        cx,
                    )
                    .text_size(px(17.))
                    .text_color(rgb(pal.muted))
                    .child("×"),
                )
            }));
        panel("routes", pal)
            .opacity(self.transition.routes_opacity())
            .right(px(18.))
            .top(px(18.))
            .w(px((view.x - 36.).clamp(246., 334.)))
            .flex_col()
            .gap_2()
            .child(
                div()
                    .pl_1()
                    .flex()
                    .items_center()
                    .child(heading(crate::tr("Маршруты")))
                    .child(close(pal, cx)),
            )
            .when(state.catalog.is_empty(), |d| {
                d.child(
                    div()
                        .px_1()
                        .pb_1()
                        .text_color(rgb(pal.muted))
                        .line_height(px(19.))
                        .child(crate::tr(
                            "Соберите несколько заметок и покажите их по порядку.",
                        )),
                )
            })
            .when(!state.catalog.is_empty(), |d| d.child(list))
            .when_some(state.error, |d, s| d.child(subtitle(crate::tr(s), pal)))
            .child(line(pal))
            .child(
                choice("new-route".into(), Cmd::New, "Создать маршрут", true, cx)
                    .justify_start()
                    .child(icon(Icon::Plus, pal.text))
                    .child(crate::tr("Новый маршрут")),
            )
            .on_mouse_down_out(cx.listener(|v, _, w, cx| {
                if matches!(v.explorer.routes.mode, Mode::List(_)) {
                    v.route_cmd(Cmd::Exit, w, cx);
                    cx.stop_propagation()
                }
            }))
            .into_any_element()
    }

    fn stop_entry(
        &self,
        draft: &Draft,
        i: usize,
        width: f32,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let stop = &draft.route.stops[i];
        let state = &self.explorer.routes;
        let (name, enabled) = match state.places.get(&stop.note_id) {
            None => (
                ellipsis(crate::tr_owned("Заметка удалена")).into_any_element(),
                false,
            ),
            Some(_) if state.place(stop, &self.maps).is_none() => (
                crate::protected_title::mask(("stop-mask", i), pal.muted),
                false,
            ),
            Some(p) => (
                ellipsis(title(&self.maps[p.page].scene.nodes[p.node].title)).into_any_element(),
                true,
            ),
        };
        let excerpt: SharedString = if !enabled {
            crate::tr("Пропускается")
        } else if let Some(key) = &stop.fragment {
            draft
                .labels
                .borrow_mut()
                .entry(i)
                .or_insert_with(|| {
                    self.io
                        .store
                        .as_ref()
                        .and_then(|store| store.public_note(&stop.note_id))
                        .and_then(|note| {
                            reading_fragments::fragments(note)
                                .into_iter()
                                .enumerate()
                                .find(|(_, f)| &f.key == key)
                        })
                        .map(|(index, f)| {
                            format!(
                                "{} · {}",
                                index + 1,
                                f.text.split_whitespace().collect::<Vec<_>>().join(" ")
                            )
                            .into()
                        })
                        .unwrap_or_else(|| crate::tr("Фрагмент с карты"))
                })
                .clone()
        } else {
            crate::tr("Фрагмент с карты")
        };
        let row = div()
            .flex()
            .w(px(width))
            .h(px(58.))
            .items_center()
            .gap_1()
            .px_1()
            .child(number(i, pal, draft.selected == i))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .pl_1()
                    .overflow_hidden()
                    .child(name)
                    .child(
                        action(
                            ("excerpt", i),
                            Cmd::Choose(i),
                            "Выбрать фрагмент для этой остановки",
                            enabled,
                            pal,
                            cx,
                        )
                        .h(px(22.))
                        .min_w_0()
                        .px_0()
                        .justify_start()
                        .gap_1()
                        .text_size(px(11.))
                        .text_color(rgb(if enabled && stop.fragment.is_some() {
                            pal.outline[1]
                        } else {
                            pal.muted
                        }))
                        .child(ellipsis(excerpt).flex_1())
                        .when(enabled, |d| d.child(icon(Icon::Down, pal.muted))),
                    ),
            )
            .child(action(("route-up", i), Cmd::Change(i, -1), "Выше", i > 0, pal, cx).child("↑"))
            .child(
                action(
                    ("route-down", i),
                    Cmd::Change(i, 1),
                    "Ниже",
                    i + 1 < draft.route.stops.len(),
                    pal,
                    cx,
                )
                .child("↓"),
            )
            .child(
                action(
                    ("route-drop", i),
                    Cmd::Change(i, 0),
                    "Убрать остановку",
                    true,
                    pal,
                    cx,
                )
                .text_size(px(16.))
                .child("×"),
            );
        row.into_any_element()
    }
    fn fragment_entry(
        &self,
        choice: Option<&str>,
        items: &[Fragment],
        i: usize,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let idx = i.checked_sub(1);
        let (name, selected) = if let Some(index) = idx {
            let f = &items[index];
            (
                f.text.split_whitespace().collect::<Vec<_>>().join(" "),
                Some(f.key.as_str()) == choice,
            )
        } else {
            (
                crate::tr_owned("Фрагмент с карты"),
                !items.iter().any(|f| Some(f.key.as_str()) == choice),
            )
        };
        action(
            ("route-excerpt", i),
            Cmd::Fragment(idx),
            "Показывать на этой остановке",
            true,
            pal,
            cx,
        )
        .h(px(35.))
        .justify_start()
        .w_full()
        .when_some(idx, |d, j| d.child(number(j, pal, false)))
        .child(ellipsis(name).flex_1())
        .when(selected, |d| d.child(icon(Icon::Check, pal.outline[1])))
        .into_any_element()
    }
    fn folder_entry(
        &self,
        page: usize,
        i: usize,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let map = &self.maps[page];
        let (cmd, name, label) = if let Some(m) = map.markers.get(i) {
            (
                Cmd::Folder(FOLDERS + m.target),
                ellipsis(m.title.clone()).flex_1().into_any_element(),
                "Показать содержимое",
            )
        } else {
            let index = i - map.markers.len();
            let n = &map.scene.nodes[index];
            (
                Cmd::Pick(page, index),
                if n.locked {
                    crate::protected_title::mask(("route-mask", i), pal.text)
                } else {
                    ellipsis(title(&n.title)).flex_1().into_any_element()
                },
                "Добавить остановку",
            )
        };
        action(("route-folder", i), cmd, label, true, pal, cx)
            .w_full()
            .h(px(35.))
            .justify_start()
            .child(name)
            .when(matches!(cmd, Cmd::Folder(_)), |d| d.child("›"))
            .into_any_element()
    }

    fn route_rows(&self, d: &Draft, view: Pos, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let (id, rows, h, caption) = match &d.picker {
            Some(Picker::Fragments(i, items)) => (
                "route-fragments",
                items.len() + 1,
                35.,
                crate::tr_format(
                    "Фрагмент для остановки {index}",
                    &[("index", &(i + 1).to_string())],
                ),
            ),
            Some(Picker::Folder(page)) => {
                let Some(map) = self.maps.get(*page) else {
                    return div().into_any_element();
                };
                (
                    "route-folder-items",
                    map.markers.len() + map.scene.nodes.len(),
                    35.,
                    map.title.clone(),
                )
            }
            None => (
                "route-stops",
                d.route.stops.len(),
                58.,
                crate::tr_owned("Остановки и фрагменты"),
            ),
        };
        let showing = d.picker.is_some() || d.details && rows > 0;
        let mut section = div().flex().flex_col().gap_1().child(
            action(
                "stops",
                if d.picker.is_some() {
                    Cmd::Back
                } else {
                    Cmd::Details
                },
                if d.picker.is_some() {
                    "К остановкам"
                } else {
                    "Остановки и фрагменты"
                },
                rows > 0 || d.picker.is_some(),
                pal,
                cx,
            )
            .justify_start()
            .w_full()
            .child(if d.picker.is_some() {
                "←"
            } else if showing {
                "⌄"
            } else {
                "›"
            })
            .child(ellipsis(caption).flex_1())
            .child(subtitle(rows.to_string(), pal)),
        );
        if showing {
            let height = (h * rows as f32).min((view.y - 231.).clamp(h, 338.));
            section = section.child(
                uniform_list(
                    id,
                    rows,
                    cx.processor(move |v, range: std::ops::Range<usize>, _, cx| {
                        let Mode::Edit(d) = &v.explorer.routes.mode else {
                            return vec![];
                        };
                        range
                            .map(|i| match &d.picker {
                                Some(Picker::Fragments(s, f)) => v.fragment_entry(
                                    d.route.stops[*s].fragment.as_deref(),
                                    f,
                                    i,
                                    pal,
                                    cx,
                                ),
                                Some(Picker::Folder(page)) => v.folder_entry(*page, i, pal, cx),
                                None => v.stop_entry(
                                    d,
                                    i,
                                    (view.x - 36.).clamp(265., 350.) - 22.,
                                    pal,
                                    cx,
                                ),
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .w_full()
                .h(px(height)),
            );
        }
        section.into_any_element()
    }
    fn draft_panel(
        &self,
        draft: &Draft,
        view: Pos,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = (view.x - 36.).clamp(265., 350.);
        let hint = self
            .explorer
            .routes
            .error
            .unwrap_or("Выбирайте заметки на карте или в дереве по порядку показа.");
        panel("route-edit", pal)
            .opacity(self.transition.routes_opacity())
            .top(px(18.))
            .right(px(18.))
            .w(px(width))
            .flex_col()
            .gap_2()
            .child(
                div()
                    .pl_1()
                    .flex()
                    .items_center()
                    .child(heading(crate::tr("Название маршрута")))
                    .child(close(pal, cx)),
            )
            .child(
                div()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(pal.line))
                    .bg(rgb(pal.bg))
                    .px_2()
                    .py(px(2.))
                    .overflow_hidden()
                    .child(draft.name.clone()),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(rgb(pal.muted))
                    .px_1()
                    .child(crate::tr(hint)),
            )
            .child(self.route_rows(draft, view, pal, cx))
            .child(line(pal))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    .child(
                        action(
                            "discard",
                            Cmd::Exit,
                            "Отменить редактирование",
                            true,
                            pal,
                            cx,
                        )
                        .px_2()
                        .child(crate::tr("Отмена")),
                    )
                    .child(
                        action(
                            "save-route",
                            Cmd::Save,
                            "Сохранить маршрут",
                            !draft.route.stops.is_empty(),
                            pal,
                            cx,
                        )
                        .bg(rgb(pal.text))
                        .text_color(rgb(pal.bg))
                        .px_2()
                        .child(icon(Icon::Check, pal.bg))
                        .child(crate::tr("Сохранить")),
                    ),
            )
            .into_any_element()
    }
    pub(crate) fn route_panel(
        &self,
        view: Pos,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        Some(match &self.explorer.routes.mode {
            Mode::Off | Mode::Return(..) => return None,
            Mode::List(i) => self.catalog_panel(*i, view, pal, cx),
            Mode::Edit(d) => self.draft_panel(d, view, pal, cx),
            Mode::Play(pl) => self.player(pl, view, pal, cx),
        })
    }
}
