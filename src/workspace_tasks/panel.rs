//! Open-task window. Build row elements only for the visible range.
use super::*;

impl MapView {
    pub(crate) fn task_menu(&self, w: &Window, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let count = self.tasks.len();
        let width = (f32::from(w.viewport_size().width) - 48.).clamp(210., 880.);
        let height = panel_height(w, &self.tasks);
        let source = cx.entity();
        let list = uniform_list("task-list", count, move |range, _, cx| {
            let tasks = &source.read(cx).tasks;
            range
                .filter_map(|i| {
                    let row = tasks.row(i)?;
                    let selected = !tasks.new_selected && tasks.cursor == i;
                    let target = source.clone();
                    Some(
                        div()
                            .id(("task-row", i))
                            .w_full()
                            .h(px(60.))
                            .px_3()
                            .flex()
                            .items_center()
                            .gap_3()
                            .border_b_1()
                            .border_color(rgb(pal.divider()))
                            .cursor_pointer()
                            .when(selected, |d| d.bg(rgb(pal.selection())))
                            .when(width >= 420., |d| d.child(row.source_filter().badge(pal)))
                            .when(!selected, |d| d.hover(move |d| d.bg(rgb(pal.panel))))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(row.label.clone()),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(12.))
                                            .text_color(rgb(pal.muted))
                                            .child(row.source.clone()),
                                    ),
                            )
                            .when_some(row.status, |d, status| {
                                d.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(pal.muted))
                                        .child(crate::tr(status)),
                                )
                            })
                            .child(
                                div()
                                    .text_size(px(20.))
                                    .text_color(rgb(pal.muted))
                                    .child("›"),
                            )
                            .on_click(move |_, w, cx| {
                                target.update(cx, |v, cx| v.pick_task(i, w, cx))
                            }),
                    )
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.tasks.scroll)
        .size_full();
        let show_filters = self.tasks.has_filters();
        let show_map = count > 0 && self.idx >= FOLDERS;
        let map = control("tasks-map", pal, false)
            .relative()
            .flex_shrink_0()
            .gap_1()
            .border_1()
            .border_color(rgb(pal.line))
            .child(tab_icon::icon("lucide/map-pinned", pal.text, 15.))
            .when(width >= 380., |b| b.child(crate::tr("На карте")))
            .when(width >= 654., |b| {
                b.child(
                    div()
                        .ml_1()
                        .text_size(px(11.))
                        .text_color(rgb(pal.muted))
                        .child(if cfg!(target_os = "macos") {
                            "⌘ + Enter"
                        } else {
                            "Ctrl + Enter"
                        }),
                )
            })
            .on_click(cx.listener(|v, _, w, cx| v.project_tasks_on_map(w, cx)));
        #[cfg(feature = "screenshots")]
        let map = crate::library_checks::watch_filter(map, "tasks-map");
        let heading = div()
            .h(px(if show_filters { 60. } else { 70. }))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(if width >= 480. { 20. } else { 16. }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::tr(if width >= 460. {
                        "Открытые задачи"
                    } else {
                        "Задачи"
                    })),
            )
            .when(!show_filters, |d| {
                d.child(div().text_color(rgb(pal.muted)).child(count.to_string()))
            })
            .child(div().flex_1())
            .when(show_map, |d| d.child(map))
            .child(
                control("task-new-checklist", pal, self.tasks.new_selected)
                    .border_1()
                    .border_color(rgb(pal.line))
                    .child(icon(Icon::Plus, 15., pal.text))
                    .when(width >= 555., |d| d.child(crate::tr("Новый чек-лист")))
                    .on_click(cx.listener(|v, _, w, cx| v.new_checklist(w, cx))),
            )
            .child(
                control("task-close", pal, false)
                    .text_size(px(18.))
                    .text_color(rgb(pal.muted))
                    .child("×")
                    .on_click(cx.listener(|v, _, w, cx| v.dismiss_tasks(w, cx))),
            );
        let content = div().min_h_0().flex_1().overflow_hidden();
        let content = if count > 0 {
            content.child(list)
        } else {
            let all = self.tasks.filter == Filter::All;
            let empty = if all {
                "Нет открытых задач"
            } else {
                "В этом разделе нет открытых задач"
            };
            content.flex().flex_col().items_center().justify_center().gap_2()
                .child(icon(Icon::Check, 26., pal.muted))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(crate::tr(empty)))
                .when(all, |d| d.child(div().text_center().text_color(rgb(pal.muted)).text_size(px(13.))
                    .child(crate::tr("Здесь появятся невыполненные пункты чек-листов и открытые задачи, связанные с идеями."))))
        };
        let panel = crate::surfaces::popup(pal)
            .w(px(width))
            .h(px(height))
            .flex()
            .flex_col()
            .px_4()
            .pb(px(12.))
            .text_size(px(14.))
            .text_color(rgb(pal.text))
            .bg(rgb(pal.bg))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(heading)
            .when(show_filters, |d| {
                d.child(self.task_filters(width, pal, w, cx))
            })
            .child(content);
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .justify_center()
            .items_center()
            .bg(rgba(0x00000055))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| v.dismiss_tasks(w, cx)),
            )
            .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
            .on_mouse_move(|_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(panel)
            .into_any_element()
    }
}

pub(super) fn header_height(tasks: &Tasks) -> f32 {
    if tasks.has_filters() { 116. } else { 84. }
}

pub(super) fn panel_height(w: &Window, tasks: &Tasks) -> f32 {
    let room = (f32::from(w.viewport_size().height) - 72.).clamp(156., 680.);
    if tasks.len() == 0 {
        return room.min(280.);
    }
    // Keep an integral number of rows when jumping to Home/End. Otherwise
    // a source label from a clipped row can appear directly below the filters.
    let header = header_height(tasks);
    let rows = ((room - header) / 60.)
        .floor()
        .max(1.)
        .min(tasks.len() as f32);
    (header + 60. * rows).min(room)
}
