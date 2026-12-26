//! Virtualized result rows and map actions. Re-check the hit identity
//! before navigating because the user can type between paint and click.
use super::*;

impl MapView {
    fn locate_button(
        &self,
        i: usize,
        selected: bool,
        with_text: bool,
        pal: Palette,
        view: Entity<MapView>,
    ) -> AnyElement {
        let color = if selected { pal.outline[1] } else { pal.muted };
        let result = &self.search.matches[i];
        let id = result.id.clone();
        let label = if result.page > FOLDERS {
            "Показать в папке"
        } else {
            "Показать на карте"
        };
        let button = crate::session_panel::control(("locate-result", i), pal, false)
            .relative()
            .flex_shrink_0()
            .h(px(26.))
            .px_1()
            .gap_1()
            .text_size(px(11.))
            .text_color(rgb(color))
            .child(crate::tab_icon::icon("lucide/map-pinned", color, 14.))
            .when(selected && with_text, |b| b.child(crate::tr(label)))
            .when(!selected || !with_text, |b| {
                b.tooltip(move |_, cx| {
                    cx.new(move |_| crate::library_tools::Hint(label, pal))
                        .into()
                })
            })
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                view.update(cx, |v, cx| {
                    v.sync_search(w, cx);
                    let s = &mut v.search;
                    if s.running.is_none()
                        && !s.refresh
                        && s.matches.get(i).is_some_and(|h| h.id == id)
                    {
                        s.cursor = i;
                        v.submit_search(Submit::Locate, w, cx);
                    }
                });
            });
        #[cfg(feature = "screenshots")]
        if selected {
            return crate::library_checks::watch_filter(button, "map-locate").into_any_element();
        }
        button.into_any_element()
    }

    pub(super) fn search_map_footer(
        &self,
        width: f32,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let color = pal.outline[1];
        let button = crate::session_panel::control("project-results", pal, false)
            .relative()
            .gap_1()
            .px_2()
            .h(px(28.))
            .text_color(rgb(color))
            .child(crate::tab_icon::icon("phosphor/map-trifold", color, 15.))
            .child(crate::tr(if width >= 365. {
                "Подсветить на карте"
            } else {
                "На карте"
            }))
            .when(width >= 405., |b| {
                b.child(
                    div()
                        .ml_1()
                        .px_1()
                        .rounded_sm()
                        .text_size(px(10.))
                        .text_color(rgb(pal.muted))
                        .border_1()
                        .border_color(rgb(pal.line))
                        .child(if cfg!(target_os = "macos") {
                            "⌘ ↵"
                        } else {
                            "Ctrl + Enter"
                        }),
                )
            })
            .on_click(cx.listener(|v, _, w, cx| {
                v.sync_search(w, cx);
                if v.search.map_action() == Submit::Highlight {
                    v.submit_search(Submit::Highlight, w, cx);
                }
            }));
        #[cfg(feature = "screenshots")]
        let button = crate::library_checks::watch_filter(button, "map-all");
        div()
            .flex()
            .items_center()
            .h(px(33.))
            .pt(px(4.))
            .border_t_1()
            .border_color(rgb(pal.line))
            .text_size(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .when(self.search.details.is_some(), |b| {
                        b.child(self.locate_button(
                            self.search.cursor,
                            true,
                            true,
                            pal,
                            cx.entity(),
                        ))
                    })
                    .when(
                        self.search.details.is_none()
                            && width >= 380.
                            && self.search.running.is_none(),
                        |b| {
                            b.child(
                                div()
                                    .px_1()
                                    .text_size(px(11.))
                                    .text_color(rgb(pal.muted))
                                    .child(crate::tr("Enter   Открыть")),
                            )
                        },
                    ),
            )
            .child(button)
            .into_any_element()
    }

    // The full path serves as a subtitle for title-only matches.
    // Snippet rows put a shorter version in the optional right column.
    fn result_path(&self, hit: &Hit) -> String {
        let map = &self.maps[hit.page];
        if hit.page < FOLDERS {
            return if map.title.is_empty() {
                crate::tr_owned("Карта")
            } else {
                map.title.clone()
            };
        }
        let path = self.link_path(hit.page);
        if hit.excerpt.is_none() {
            return path;
        }
        let short = path
            .strip_prefix(crate::tr("Главная").as_str())
            .and_then(|s| s.strip_prefix("  ›  "))
            .unwrap_or(&path);
        if short.chars().nth(23).is_some() {
            format!("…  ›  {}", map.title)
        } else {
            short.to_owned()
        }
    }

    pub(super) fn result_list(
        &self,
        width: f32,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let global = matches!(self.search.purpose, Purpose::Search);
        let filters = self.workspace_query();
        let project = filters && self.archive.version.is_none();
        let count = self.search.matches.len();
        let entity = cx.entity();
        uniform_list("note-search-results", count, move |range, _, cx| {
            let v = entity.read(cx);
            range
                .filter_map(|i| {
                    let hit = v.search.matches.get(i)?;
                    let map = v.maps.get(hit.page)?;
                    let note = map.scene.nodes.get(hit.index)?;
                    if note.id != hit.id
                        || (!matches!(v.search.purpose, Purpose::Link(_))
                            && !v.search_visible(note))
                    {
                        return None;
                    }
                    let pending = v.search.running.is_some();
                    let selected = !pending && v.search.cursor == i;
                    let target = entity.clone();
                    let kind = match hit.kind {
                        Kind::Text => "text",
                        Kind::Data => "data",
                        Kind::Canvas => "canvas",
                        Kind::Quick => "quick",
                    };
                    let stamp = hit
                        .first
                        .as_ref()
                        .filter(|_| width >= 410.)
                        .and_then(|loc| entry_date(v, hit, &loc.field));
                    let subtitle = match &hit.excerpt {
                        Some(snippet) => {
                            highlighted(snippet.text.clone(), Some(snippet.highlight.clone()), pal)
                        }
                        None => highlighted(v.result_path(hit), None, pal),
                    };
                    let id = note.id.clone();
                    let title = if note.locked {
                        crate::protected_title::mask(("match-mask", i), pal.text)
                    } else {
                        let name = if note.title.is_empty() {
                            crate::tr_owned("Без названия")
                        } else {
                            note.title.clone()
                        };
                        highlighted(name, hit.title.clone(), pal).into_any_element()
                    };
                    Some(
                        div()
                            .id(("search-result", i))
                            .w_full()
                            .h(px(46.))
                            .px_2()
                            .rounded_md()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when(pending, |d| d.opacity(0.65))
                            .when(!pending, |d| d.cursor_pointer())
                            .when(selected, |d| d.bg(rgb(pal.active)))
                            .when(!selected && !pending, |d| {
                                d.hover(move |d| d.bg(rgb(pal.hover())))
                            })
                            .child(crate::tab_icon::note_with_icon(kind, None, pal.muted))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .child(div().truncate().child(title))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(11.))
                                            .text_color(rgb(pal.muted))
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .when_some(stamp, |d, date| {
                                                d.child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .child(format!("{date} ·")),
                                                )
                                            })
                                            .child(
                                                div().min_w_0().flex_1().truncate().child(subtitle),
                                            ),
                                    ),
                            )
                            .when(hit.excerpt.is_some() && width >= 450., |d| {
                                d.child(
                                    div()
                                        .max_w(px(width * if selected { 0.19 } else { 0.27 }))
                                        .truncate()
                                        .text_size(px(11.))
                                        .text_color(rgb(pal.muted))
                                        .child(v.result_path(hit)),
                                )
                            })
                            .when(global && (note.pinned || map.scene.seated(note)), |d| {
                                d.child(crate::tab_icon::pin(pal.muted))
                            })
                            .when(filters && !pending && hit.first.is_some(), |d| {
                                d.child(v.occurrence_button(i, selected, pal, entity.clone()))
                            })
                            .when(project && !pending, |d| {
                                d.child(v.locate_button(
                                    i,
                                    selected,
                                    width >= 510.,
                                    pal,
                                    entity.clone(),
                                ))
                            })
                            .on_click(move |_, w, cx| {
                                if pending {
                                    return;
                                }
                                target.update(cx, |v, cx| {
                                    v.sync_search(w, cx);
                                    if v.search.matches.get(i).is_some_and(|h| h.id == id) {
                                        v.pick_search(i, w, cx);
                                    }
                                })
                            }),
                    )
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.search.scroll)
        .size_full()
        .into_any_element()
    }
}
