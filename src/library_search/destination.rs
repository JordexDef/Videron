//! A return trip carries the query and inexpensive identifiers only. Search
//! results are rebuilt from current records and never written into the note.
use super::occurrences::{Resume, label};
use super::*;
use crate::session_panel::control;
use full_text::{Location, Target};

impl Resume {
    pub(super) fn duplicate(&self) -> Self {
        Self {
            id: self.id.clone(),
            text: self.text.clone(),
            filters: self.filters.copy_conditions(),
            scroll: self.scroll.clone(),
            selected: self.selected.clone(),
            modified: self.modified,
        }
    }
}

pub(super) struct Destination {
    pub(super) saved: Resume,
    pub(super) location: Location,
    pub(super) snippet: Snippet,
    pub(super) line: usize,
}

#[derive(Default)]
pub(crate) struct SearchReturn {
    destination: Option<Destination>,
    flash: Option<Task<()>>,
    show_hint: bool,
    show_start: bool,
}

impl SearchReturn {
    pub(super) fn resume(&self) -> Option<Resume> {
        self.destination.as_ref().map(|d| d.saved.duplicate())
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_line(&self) -> Option<usize> {
        self.destination.as_ref().map(|d| d.line)
    }
}

impl MapView {
    pub(crate) fn can_return_search(&self) -> bool {
        self.search_return.destination.as_ref().is_some_and(|d| {
            self.preview_id() == Some(d.saved.id.as_str())
                && !self.shielded()
                && self.archive.version.is_none()
                && self.io.store.as_ref().is_some_and(|s| {
                    s.public_note(&d.saved.id)
                        .is_some_and(|n| n["locked"] != true)
                })
        })
    }

    pub(super) fn capture_destination(&self, i: usize, cx: &App) -> Option<Destination> {
        let s = &self.search;
        if !matches!(s.purpose, Purpose::Search) || s.query.is_empty() {
            return None;
        }
        let hit = s.matches.get(i)?;
        let note = self.io.store.as_ref()?.public_note(&hit.id)?;
        let (location, snippet, line, selected) = if let Some(d) = &s.details {
            let item = d.items.get(d.cursor)?;
            (
                item.location.clone(),
                item.excerpt.clone(),
                item.line,
                Some(d.selection()),
            )
        } else {
            let snippet = hit.excerpt.clone().unwrap_or_else(|| Snippet {
                text: self.maps[hit.page].scene.nodes[hit.index].title.clone(),
                highlight: hit.title.clone().unwrap_or_default(),
            });
            (hit.first.clone()?, snippet, hit.first_line, None)
        };
        let saved = Resume {
            id: hit.id.clone(),
            text: s.input.as_ref()?.read(cx).as_str().to_owned(),
            filters: s.filters.copy_conditions(),
            scroll: s.scroll.clone(),
            modified: note["modified"].as_u64(),
            selected,
        };
        Some(Destination {
            saved,
            location,
            snippet,
            line,
        })
    }

    pub(super) fn show_destination(
        &mut self,
        to: Option<Destination>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_return = Default::default();
        let Some(d) = to else {
            return;
        };
        let pal = if self.dark(w) { DARK } else { LIGHT };
        self.sync_editor(w, pal, cx);
        let revealed = self
            .editors
            .current
            .as_ref()
            .filter(|ed| ed.read(cx).id == d.saved.id)
            .is_some_and(|ed| ed.update(cx, |v, cx| v.jump_to_search(&d.location, w, cx)));
        // Reader-only records may have a truncated map preview. Keep the
        // matching text in sight, even for an entry far past that preview.
        let show_hint =
            !revealed || matches!(d.location.field, Target::Canvas { cell: Some(_), .. });
        self.search_return.destination = Some(d);
        self.search_return.show_hint = show_hint;
        if show_hint {
            let timer = cx.background_executor().timer(crate::display::SEARCH_HOLD);
            self.search_return.flash = Some(cx.spawn(async move |view, cx| {
                timer.await;
                let _ = view.update(cx, |v, cx| {
                    v.search_return.flash = None;
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    pub(crate) fn returning_search(&self) -> bool {
        self.can_return_search() || self.map_search.is_some() && !self.task_map_active()
    }

    pub(crate) fn editor_search_button(
        &self,
        p: Palette,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let returning = self.returning_search();
        let text = match (returning, wide) {
            (true, true) => "К результатам",
            (true, false) => "К поиску",
            _ => "Поиск",
        };
        let button = control("ed-search", p, false)
            .relative()
            .role(accesskit::Role::Button)
            .aria_label(crate::tr(text))
            .when(returning, |b| b.text_color(rgb(p.outline[1])))
            .when(returning || !wide, |b| {
                b.child(magnifier(if returning { p.outline[1] } else { p.muted }))
            })
            .when(wide, |b| b.child(crate::tr(text)))
            .when(!wide, |b| {
                b.w(px(30.))
                    .px_0()
                    .flex_shrink_0()
                    .when(returning, |d| d.bg(rgb(p.selection())))
                    .tooltip(move |_, cx| {
                        cx.new(move |_| crate::library_tools::Hint(text, p)).into()
                    })
            })
            .on_click(cx.listener(|v, _, w, cx| v.open_search(w, cx)));
        #[cfg(feature = "screenshots")]
        let button = crate::library_checks::watch_filter(
            button,
            if returning {
                "return-search"
            } else {
                "ed-search"
            },
        );
        button.into_any_element()
    }

    pub(crate) fn search_hint(&self, p: Palette) -> Option<AnyElement> {
        let back = &self.search_return;
        let d = back.destination.as_ref()?;
        if !back.show_hint
            || back.flash.is_none()
            || self.editors.current.is_none()
            || self.search.open
            || !self.can_return_search()
        {
            return None;
        }
        Some(
            div()
                .absolute()
                .top(px(self.view_top() + 60.))
                .right_4()
                .px_3()
                .py_2()
                .max_w(px(360.))
                .rounded_md()
                .shadow_md()
                .border_1()
                .bg(rgb(p.panel))
                .border_color(rgb(p.line))
                .text_color(rgb(p.text))
                .truncate()
                .child(label(&d.location.field, d.line))
                .child("   ")
                .child(highlighted(
                    d.snippet.text.clone(),
                    Some(d.snippet.highlight.clone()),
                    p,
                ))
                .into_any_element(),
        )
    }

    pub(crate) fn at_data_match(&self) -> bool {
        self.can_return_search()
            && !self.search_return.show_start
            && self
                .search_return
                .destination
                .as_ref()
                .is_some_and(|d| d.location.field == Target::Data)
    }

    pub(crate) fn reader_destination(&self, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(d) = self.search_return.destination.as_ref() else {
            return div().into_any_element();
        };
        let flash = self.search_return.flash.is_some();
        let head = div()
            .flex()
            .gap_1()
            .items_center()
            .justify_between()
            .child(self.editor_search_button(pal, true, cx))
            .when(d.location.field == Target::Data, |r| {
                r.child(
                    control("toggle-result-context", pal, false)
                        .text_color(rgb(pal.muted))
                        .child(crate::tr(if self.search_return.show_start {
                            "К совпадению"
                        } else {
                            "К началу файла"
                        }))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.search_return.show_start = !v.search_return.show_start;
                            cx.notify();
                        })),
                )
            })
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(pal.muted))
                    .child(label(&d.location.field, d.line)),
            );
        let mut panel = div().flex().flex_col().gap_1().flex_shrink_0().child(head);
        if d.location.field == Target::Data && self.search_return.show_start {
            return panel.into_any_element();
        }
        if d.location.field == Target::Data
            && let Some(data) = self
                .io
                .store
                .as_ref()
                .and_then(|store| store.public_note(&d.saved.id))
                .and_then(|n| n["dataText"].as_str())
        {
            let mut rows = div()
                .flex()
                .flex_col()
                .text_size(px(13.))
                .font_family(if cfg!(windows) {
                    "Consolas"
                } else {
                    "monospace"
                })
                .bg(rgb(pal.bg))
                .rounded_md()
                .py_1();
            for (number, chunk) in full_text::data_context(data, &d.location, d.line, &d.snippet) {
                let active = number == d.line;
                rows = rows.child(
                    div()
                        .flex()
                        .h(px(23.))
                        .items_center()
                        .gap_2()
                        .px_2()
                        .when(active, |r| r.bg(rgb(pal.active)))
                        .child(
                            div()
                                .w(px(60.))
                                .flex_shrink_0()
                                .text_color(rgb(if active { pal.outline[1] } else { pal.muted }))
                                .child(number.to_string()),
                        )
                        .child(div().min_w_0().flex_1().truncate().child(highlighted(
                            chunk,
                            (active && flash).then(|| d.snippet.highlight.clone()),
                            pal,
                        ))),
                );
            }
            panel = panel.child(rows);
        } else {
            panel = panel.child(
                div()
                    .p_2()
                    .rounded_md()
                    .bg(rgb(pal.bg))
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .child(highlighted(
                        d.snippet.text.clone(),
                        flash.then(|| d.snippet.highlight.clone()),
                        pal,
                    )),
            );
        }
        panel.into_any_element()
    }
}
