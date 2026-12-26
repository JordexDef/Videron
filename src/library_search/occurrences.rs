//! Fetch only the page the user is reading. A search for a single letter
//! in a large CSV must not allocate a row for every match.
use super::*;
use crate::session_panel::control;
use full_text::{OCCURRENCE_LIMIT, Occurrence, Target};

pub(super) struct Resume {
    pub id: String,
    pub text: String,
    pub filters: Filters,
    pub scroll: UniformListScrollHandle,
    pub selected: Option<PageSelection>,
    pub modified: Option<u64>,
}

#[derive(Clone, Default)]
pub(super) struct PageSelection {
    // One continuation per visited page, not the contents of the entire result set.
    starts: std::rc::Rc<std::cell::RefCell<Vec<Occurrence>>>,
    depth: usize,
    pub index: usize,
    pub scroll: UniformListScrollHandle,
}

#[derive(Default)]
pub(super) struct Details {
    pub items: Vec<Occurrence>,
    pub cursor: usize,
    pub running: Option<Running>,
    selection: PageSelection,
    more: bool,
    error: Option<&'static str>,
}

impl Details {
    pub fn selection(&self) -> PageSelection {
        PageSelection {
            index: self.cursor,
            ..self.selection.clone()
        }
    }

    fn highlight(&mut self, to: usize) {
        self.cursor = to.min(self.items.len().saturating_sub(1));
        self.selection
            .scroll
            .scroll_to_item(self.cursor, ScrollStrategy::Nearest);
    }

    fn next_page(&self, forward: bool) -> Option<PageSelection> {
        let starts = self.selection.starts.clone();
        let mut depth = self.selection.depth;
        let index = if forward {
            if !self.more {
                return None;
            }
            if starts.borrow().len() == depth {
                starts.borrow_mut().push(self.items.last()?.clone());
            }
            depth += 1;
            0
        } else {
            depth = depth.checked_sub(1)?;
            OCCURRENCE_LIMIT - 1
        };
        Some(PageSelection {
            starts,
            depth,
            index,
            ..Default::default()
        })
    }
}

pub(super) fn label(target: &Target, line: usize) -> String {
    match target {
        Target::Title => crate::tr_owned("Название"),
        Target::Tag(_) => crate::tr_owned("Тег"),
        Target::Plain | Target::Data => {
            crate::tr_format("Строка {line}", &[("line", &line.to_string())])
        }
        Target::Block(i) => {
            if line > 1 {
                crate::tr_format(
                    "Блок {block} · стр. {line}",
                    &[("block", &(i + 1).to_string()), ("line", &line.to_string())],
                )
            } else {
                crate::tr_format("Блок {index}", &[("index", &(i + 1).to_string())])
            }
        }
        Target::Canvas {
            cell: Some((r, c)), ..
        } => {
            let letter = |i: usize| char::from(b'A' + (i % 26) as u8);
            let col = if *c < 26 {
                letter(*c).to_string()
            } else {
                format!("{}{}", letter(*c / 26 - 1), letter(*c))
            };
            crate::tr_format(
                "Ячейка {col}{row}",
                &[("col", &col), ("row", &(r + 1).to_string())],
            )
        }
        Target::Canvas { block: Some(i), .. } => {
            crate::tr_format("Рисунок · блок {index}", &[("index", &(i + 1).to_string())])
        }
        Target::Canvas { element, .. } => crate::tr_format(
            "Холст · объект {index}",
            &[("index", &(element + 1).to_string())],
        ),
    }
}

impl MapView {
    // Restore only the selection. Query the current records again so an edit
    // or a move cannot reopen an old result at a stale address.
    pub(super) fn resume_result(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(saved) = self.search.resume.take() else {
            return;
        };
        let Some(i) = self.search.matches.iter().position(|m| m.id == saved.id) else {
            return;
        };
        self.search.cursor = i;
        self.search.scroll = saved.scroll;
        self.search
            .scroll
            .scroll_to_item(i, ScrollStrategy::Nearest);
        if let Some(mut page) = saved.selected {
            let modified = self
                .io
                .store
                .as_ref()
                .and_then(|s| s.public_note(&saved.id))
                .and_then(|note| note["modified"].as_u64());
            if modified != saved.modified {
                page = PageSelection::default();
            }
            self.load_occurrences(i, page, w, cx);
        }
    }

    fn load_occurrences(
        &mut self,
        i: usize,
        page: PageSelection,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let s = &self.search;
        if !s.open
            || s.running.is_some()
            || s.refresh
            || self.shielded()
            || session::pending(cx)
            || s.filters.picker.is_some()
            || s.query.is_empty()
            || !matches!(s.purpose, Purpose::Search)
        {
            return;
        }
        let Some(hit) = s.matches.get(i).filter(|h| h.first.is_some()) else {
            return;
        };
        let Some(store) = &self.io.store else { return };
        let source = store.search_source();
        let (id, query, options) = (hit.id.clone(), s.query.clone(), s.filters.options);
        let token = Arc::new(AtomicBool::new(false));
        let current = token.clone();
        let after = page
            .depth
            .checked_sub(1)
            .and_then(|i| page.starts.borrow().get(i).cloned());
        if self.search.cursor != i {
            self.search.details = None;
            self.search.cursor = i;
        }
        let deadline = options.regex.then(|| {
            let watch = token.clone();
            let timer = cx.background_executor().timer(full_text::REGEX_TIMEOUT);
            cx.spawn(async move |view, cx| {
                timer.await;
                let _ = view.update(cx, |v, cx| {
                    if let Some(d) = v.search.details.as_mut().filter(|d| {
                        d.running
                            .as_ref()
                            .is_some_and(|job| Arc::ptr_eq(&job.cancel, &watch))
                    }) {
                        d.running = None;
                        d.error = Some(full_text::TIMEOUT);
                        cx.notify();
                    }
                });
            })
        });
        let task = cx.spawn_in(w, async move |view, cx| {
            let cancel = current.clone();
            let result = cx
                .background_spawn(async move {
                    let note = source.public_note(&id).ok_or("Заметка недоступна")?;
                    full_text::occurrence_page(note, &query, options, &cancel, after.as_ref())
                })
                .await;
            let _ = view.update_in(cx, |v, w, cx| {
                if !v.search.open || v.shielded() || session::pending(cx) {
                    return;
                }
                let Some(d) = v.search.details.as_mut().filter(|d| {
                    d.running
                        .as_ref()
                        .is_some_and(|job| Arc::ptr_eq(&job.cancel, &current))
                }) else {
                    return;
                };
                let submit = d.running.take().and_then(|job| job.submit);
                match result {
                    Ok(items) if items.is_empty() => {
                        d.more = false;
                        if d.items.is_empty() {
                            d.error = Some("Совпадение больше не найдено");
                        }
                    }
                    Ok(items) => {
                        d.more = items.len() == OCCURRENCE_LIMIT;
                        d.items = items;
                        d.selection = page;
                        d.highlight(d.selection.index);
                        if let Some(action) = submit {
                            v.submit_search(action, w, cx);
                        }
                    }
                    Err(error) => d.error = Some(error),
                }
                cx.notify();
            });
        });
        let details = self.search.details.get_or_insert_with(Default::default);
        details.error = None;
        details.running = Some(Running {
            cancel: token,
            _task: task,
            _deadline: deadline,
            submit: None,
        });
        cx.notify();
    }

    fn step_occurrence(
        &mut self,
        forward: bool,
        step: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let i = self.search.cursor;
        let Some(d) = &mut self.search.details else {
            self.load_occurrences(
                i,
                PageSelection {
                    index: usize::from(forward),
                    ..Default::default()
                },
                w,
                cx,
            );
            return;
        };
        if d.running.is_some() {
            return;
        }
        if (forward && d.cursor + 1 >= d.items.len()) || (!forward && d.cursor == 0) {
            if let Some(page) = d.next_page(forward) {
                self.load_occurrences(i, page, w, cx);
            }
        } else {
            d.highlight(if forward {
                d.cursor + step
            } else {
                d.cursor.saturating_sub(step)
            });
            cx.notify();
        }
    }

    pub(super) fn occurrence_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = k.key.as_str();
        if k.modifiers.alt
            && matches!(key, "left" | "right")
            && matches!(self.search.purpose, Purpose::Search)
            && !self.search.query.is_empty()
        {
            self.step_occurrence(key == "right", 1, w, cx);
            return true;
        }
        if self.search.details.is_none() {
            return false;
        }
        match key {
            "escape" => self.search.details = None,
            "up" | "down" | "pageup" | "pagedown" => self.step_occurrence(
                key.ends_with("down"),
                if key.starts_with("page") { 5 } else { 1 },
                w,
                cx,
            ),
            _ => return false,
        }
        true
    }

    pub(super) fn occurrence_button(
        &self,
        i: usize,
        selected: bool,
        pal: Palette,
        view: Entity<MapView>,
    ) -> AnyElement {
        let button = control(("note-occurrences", i), pal, false)
            .relative()
            .h(px(26.))
            .px_1()
            .text_size(px(11.))
            .text_color(rgb(if selected { pal.outline[1] } else { pal.muted }))
            .child(crate::tr(if selected {
                "Совпадения ›"
            } else {
                "⋯"
            }))
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                view.update(cx, |v, cx| {
                    v.sync_search(w, cx);
                    v.load_occurrences(i, PageSelection::default(), w, cx);
                });
            });
        #[cfg(feature = "screenshots")]
        if selected {
            return crate::library_checks::watch_filter(button, "occurrences").into_any_element();
        }
        button.into_any_element()
    }

    pub(super) fn occurrence_list(
        &self,
        pal: Palette,
        space: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let s = &self.search;
        let d = s.details.as_ref()?;
        let hit = s.matches.get(s.cursor)?;
        let note = self.maps.get(hit.page)?.scene.nodes.get(hit.index)?;
        if note.id != hit.id || !self.search_visible(note) {
            return Some(div().into_any_element());
        }
        let loading = d.running.is_some();
        let base = d.selection.depth * OCCURRENCE_LIMIT;
        let count = d.items.len();
        let status = if loading {
            crate::tr_owned("Ищу…")
        } else if count > 0 {
            crate::tr_format(
                "{index} из {count}{suffix}",
                &[
                    ("index", &(base + d.cursor + 1).to_string()),
                    ("count", &(base + count).to_string()),
                    ("suffix", if d.more { "+" } else { "" }),
                ],
            )
        } else {
            String::new()
        };
        let mut bar = div()
            .flex()
            .items_center()
            .h(px(34.))
            .gap_1()
            .child(
                control("back-to-notes", pal, false)
                    .text_color(rgb(pal.outline[1]))
                    .child(crate::tr("←  Заметки"))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.search.details = None;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .child(note.title.clone()),
            )
            .when_some(d.running.as_ref(), |r, job| r.child(job.indicator(pal)))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(pal.muted))
                    .child(status),
            );
        for forward in [false, true] {
            let enabled = !loading
                && if forward {
                    d.cursor + 1 < count || d.more
                } else {
                    d.cursor > 0 || base > 0
                };
            bar = bar.child(
                control(
                    if forward { "next-match" } else { "prev-match" },
                    pal,
                    false,
                )
                .text_size(px(16.))
                .child(if forward { "→" } else { "←" })
                .when(!enabled, |b| b.opacity(0.35).cursor_default())
                .when(enabled, |b| {
                    b.on_click(cx.listener(move |v, _, w, cx| v.step_occurrence(forward, 1, w, cx)))
                }),
            );
        }
        let entity = cx.entity();
        let list = uniform_list("note-match-list", count, move |range, _, cx| {
            let v = entity.read(cx);
            let Some(d) = v.search.details.as_ref() else {
                return Vec::new();
            };
            range
                .filter_map(|i| {
                    let item = d.items.get(i)?;
                    let hit = v.search.matches.get(v.search.cursor)?;
                    let stamp = entry_date(v, hit, &item.location.field);
                    let target = entity.clone();
                    let row = div()
                        .id(("search-occurrence", i))
                        .relative()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .rounded_md()
                        .h(px(40.))
                        .w_full()
                        .when(i == d.cursor, |b| b.bg(rgb(pal.active)))
                        .when(i != d.cursor, |b| b.hover(move |h| h.bg(rgb(pal.hover()))))
                        .when(!loading, |b| b.cursor_pointer())
                        .child(
                            div()
                                .w(px(if stamp.is_some() { 140. } else { 114. }))
                                .flex_shrink_0()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(rgb(pal.muted))
                                .child(
                                    stamp.unwrap_or_else(|| label(&item.location.field, item.line)),
                                ),
                        )
                        .child(div().flex_1().min_w_0().truncate().child(highlighted(
                            item.excerpt.text.clone(),
                            Some(item.excerpt.highlight.clone()),
                            pal,
                        )))
                        .when(i == d.cursor, |b| {
                            b.child(div().text_color(rgb(pal.muted)).child("↵"))
                        })
                        .on_click(move |_, w, cx| {
                            target.update(cx, |v, cx| {
                                v.sync_search(w, cx);
                                if let Some(d) = v.search.details.as_mut()
                                    && d.running.is_none()
                                    && i < d.items.len()
                                {
                                    d.cursor = i;
                                    v.pick_search(v.search.cursor, w, cx);
                                }
                            })
                        });
                    #[cfg(feature = "screenshots")]
                    let row = crate::library_checks::watch_filter(row, format!("occurrence-{i}"));
                    Some(row)
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&d.selection.scroll)
        .w_full()
        .h(px((count as f32 * 40.).min((space - 62.).clamp(40., 280.))));
        let panel = div()
            .flex()
            .flex_col()
            .w_full()
            .child(bar)
            .when(count > 0, |p| p.child(list))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .h(px(25.))
                    .text_size(px(11.))
                    .text_color(rgb(pal.muted))
                    .when_some(d.error, |b, msg| {
                        b.child(div().text_color(rgb(pal.outline[3])).child(crate::tr(msg)))
                    })
                    .when(d.error.is_none(), |b| {
                        b.child(crate::tr("Alt + ← / →   По совпадениям"))
                            .child(crate::tr("Enter   Открыть"))
                    }),
            );
        Some(panel.into_any_element())
    }
}
