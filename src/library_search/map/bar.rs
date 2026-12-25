use super::*;
use crate::session_panel::control;

impl MapView {
    pub(crate) fn map_search_counter(&self, width: f32) -> String {
        let count = self.map_search_count();
        if self.idx > FOLDERS && count != 0 {
            let here = self.map_search_here();
            if width < 285. {
                return format!("{here}/{count}");
            }
            return crate::tr_format(
                "{here} из {total} здесь",
                &[("here", &here.to_string()), ("total", &count.to_string())],
            );
        }
        if let Some(i) = self.map_search.as_ref().and_then(|s| s.focus)
            && count > 1
        {
            return format!("{} / {}", i + 1, count);
        }
        if self.task_map_active() && width >= 440. {
            crate::tr_format("Заметок · {count}", &[("count", &count.to_string())])
        } else {
            count.to_string()
        }
    }

    fn step_search_map(&mut self, forward: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = &self.map_search else {
            return;
        };
        let n = search.marks.hits.len();
        if n == 0 {
            return;
        }
        let i = match (search.focus, forward) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        self.focus_search_map(Some(i), w, cx);
    }

    pub(in crate::library_search) fn map_search_button(
        &self,
        width: f32,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = self.map_search.as_ref().unwrap();
        let count = self.map_search_count();
        let pending = s.refresh.is_some();
        let task_map = self.task_map_active();
        let name = if let Some(err) = s.error {
            crate::tr_owned(err)
        } else if pending {
            crate::tr_owned("Обновление…")
        } else if count == 0 {
            crate::tr_owned(if task_map {
                "Нет открытых задач"
            } else {
                "Совпадений больше нет"
            })
        } else if let Some(i) =
            s.focus
                .and_then(|i| s.marks.hits.get(i))
                .or_else(|| match &s.source {
                    Source::Query(q) if q.only.is_some() => s.marks.hits.first(),
                    _ => None,
                })
        {
            let title = &self.maps[i.page].scene.nodes[i.index].title;
            if let Some(index) = s.focus
                && self.idx > FOLDERS
                && count > 1
            {
                format!("{}/{} · {title}", index + 1, count)
            } else {
                title.clone()
            }
        } else {
            match &s.source {
                Source::Query(q) if q.saved.text.trim().is_empty() => {
                    crate::tr_owned("По фильтрам")
                }
                Source::Query(q) => q.saved.text.clone(),
                Source::Tasks(filter) => filter.map_title(),
            }
        };
        let details = control("map-results", pal, false)
            .relative()
            .min_w_0()
            .flex_1()
            .justify_start()
            .text_color(rgb(pal.text))
            .when(task_map, |d| {
                d.child(crate::library_sidebar::icon(
                    crate::library_sidebar::Icon::Tasks,
                    16.,
                    pal.search,
                ))
            })
            .when(!task_map, |d| d.child(magnifier(pal.search)))
            .child(div().min_w_0().flex_1().truncate().child(name))
            .when(width >= if self.idx > FOLDERS { 455. } else { 360. }, |b| {
                b.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(12.))
                        .text_color(rgb(pal.muted))
                        .child(crate::tr(if task_map {
                            "К задачам"
                        } else if s.error.is_some() {
                            "Уточнить запрос"
                        } else {
                            "К результатам"
                        })),
                )
            })
            .on_click(cx.listener(move |v, _, w, cx| {
                if task_map {
                    v.end_map_search(w, cx)
                } else {
                    v.open_search(w, cx)
                }
            }));
        let close = control("map-end", pal, false)
            .relative()
            .flex_shrink_0()
            .gap_1()
            .when(width >= 322., |b| {
                b.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(pal.muted))
                        .child("Esc"),
                )
            })
            .child(div().text_size(px(17.)).child("×"))
            .on_click(cx.listener(|v, _, w, cx| v.end_map_search(w, cx)));
        #[cfg(feature = "screenshots")]
        let (details, close) = (
            crate::library_checks::watch_filter(details, "map-results"),
            crate::library_checks::watch_filter(close, "map-end"),
        );
        div()
            .id("map-search-banner")
            .w(px(width))
            .h(px(34.))
            .flex()
            .items_center()
            .px(px(2.))
            .rounded(px(7.))
            .border_1()
            .border_color(rgb(pal.search))
            .bg(rgb(pal.panel))
            .text_size(px(13.))
            .child(details)
            .when((width >= 190. || self.idx > FOLDERS) && !pending, |d| {
                d.child(
                    control("map-overview", pal, false)
                        .flex_shrink_0()
                        .text_color(rgb(pal.search))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.map_search_counter(width))
                        .on_click(cx.listener(|v, _, w, cx| v.focus_search_map(None, w, cx))),
                )
            })
            .when(count > 1 && width >= 260., |mut d| {
                for (id, glyph, forward) in [("map-prev", "←", false), ("map-next", "→", true)]
                {
                    let button = control(id, pal, false)
                        .w(px(29.))
                        .relative()
                        .flex_shrink_0()
                        .child(glyph)
                        .on_click(
                            cx.listener(move |v, _, w, cx| v.step_search_map(forward, w, cx)),
                        );
                    #[cfg(feature = "screenshots")]
                    let button = crate::library_checks::watch_filter(button, id);
                    d = d.child(button);
                }
                d
            })
            .child(div().h(px(16.)).w(px(1.)).bg(rgb(pal.line)))
            .child(close)
            .into_any_element()
    }
}
