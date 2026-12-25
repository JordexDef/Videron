use super::*;
use crate::{tr, tr_format, tr_owned};

use cells::{cell_title, grid_title};

fn current(map: &FolderMap, id: &str) -> Option<(usize, usize)> {
    map.grids.iter().enumerate().find_map(|(i, g)| {
        g.slots
            .iter()
            .position(|v| v.as_deref() == Some(id))
            .map(|k| (i, k))
    })
}

pub(crate) fn detail(map: &FolderMap, id: &str) -> Option<String> {
    let (i, k) = current(map, id)?;
    let grid = &map.grids[i];
    Some(format!(
        "{}  ·  {}",
        grid_title(grid, i),
        cell_title(grid, k)
    ))
}

impl Picker {
    fn choose(&mut self, index: usize, enter: bool) {
        let Some(&(target, _)) = self.entries.get(index) else {
            return;
        };
        self.cursor = Some(index);
        self.target = (enter || matches!(target, Target::Folder(_))).then_some(target);
        self.error = None;
        self.cells = Default::default();
    }

    pub(super) fn key(&mut self, key: &str, maps: &[FolderMap]) {
        if let Some(Target::Grid(page, i)) = self.target {
            if key == "backspace" {
                self.target = None;
                self.cells.selected = None;
                self.error = None;
                return;
            }
            if let Some(g) = maps.get(page).and_then(|m| m.grids.get(i)) {
                self.error = None;
                cells::navigate(&mut self.cells, g, key);
            }
            return;
        }
        let last = self.entries.len().saturating_sub(1);
        let next = match key {
            "home" => 0,
            "end" => last,
            "up" => self.cursor.map_or(last, |i| i.saturating_sub(1)),
            "down" => self.cursor.map_or(0, |i| (i + 1).min(last)),
            "enter" | "right" => {
                if let Some(cursor) = self.cursor {
                    self.choose(cursor, true);
                }
                return;
            }
            _ => return,
        };
        self.choose(next, false);
        self.folder_scroll
            .scroll_to_item(next, ScrollStrategy::Nearest);
    }

    pub(super) fn can_apply(&self, v: &MapView) -> bool {
        if self.revision != v.board.revision() || Some(self.source.as_str()) != v.preview_id() {
            return false;
        }
        match self.target {
            None => false,
            Some(Target::Folder(page)) => {
                page + FOLDERS != v.idx || current(&v.maps[v.idx], &self.source).is_some()
            }
            Some(Target::Grid(page, i)) => self.cells.selected.is_some_and(|k| {
                v.maps
                    .get(FOLDERS + page)
                    .and_then(|m| m.grids.get(i))
                    .and_then(|g| g.slots.get(k))
                    .is_some_and(Option::is_none)
            }),
        }
    }

    fn folders(&self, p: Palette, cx: &mut Context<MapView>) -> AnyElement {
        let entity = cx.entity();
        let len = self.entries.len();
        let list = uniform_list("location-folders", len, move |range, _, cx| {
            let v = entity.read(cx);
            let Some(picker) = v.location.as_ref() else {
                return vec![];
            };
            range
                .filter_map(|index| {
                    let &(target, depth) = picker.entries.get(index)?;
                    let (page, ordinal) = match target {
                        Target::Folder(page) => (page, None),
                        Target::Grid(page, i) => (page, Some(i)),
                    };
                    let map = v.maps.get(FOLDERS + page)?;
                    let selected = picker.cursor == Some(index);
                    let mut trailing = String::new();
                    let (id, title) = if let Some(i) = ordinal {
                        let grid = map.grids.get(i)?;
                        trailing = if grid.slots.iter().all(Option::is_some) {
                            tr_owned("Свободных ячеек нет")
                        } else {
                            format!("{} × {}   ›", grid.cols, grid.rows)
                        };
                        (format!("grid-target-{page}-{i}"), grid_title(grid, i))
                    } else {
                        if selected {
                            trailing = "✓".into();
                        } else if page + FOLDERS == v.idx {
                            trailing = tr_owned("Текущая папка");
                        }
                        (format!("folder-target-{page}"), page_title(&v.maps, page))
                    };
                    let receiver = entity.clone();
                    let folder = ordinal.is_none();
                    let mut d = tracked(div().id(("location-row", index)), id)
                        .h(px(36.))
                        .w_full()
                        .pl(px(8. + depth.min(6) as f32 * 14.))
                        .pr_2()
                        .rounded_md()
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .when(selected, |d| d.bg(rgb(p.active)))
                        .hover(move |d| d.bg(rgb(p.active)));
                    if folder {
                        d = d.child(icon(true, p.muted));
                    } else {
                        d = d.child(div().w(px(16.)).text_color(rgb(p.muted)).child("⊞"));
                    }
                    Some(
                        d.child(div().flex_1().min_w_0().truncate().child(title))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(if selected { p.highlight } else { p.muted }))
                                    .child(trailing),
                            )
                            .on_click(move |_, _, cx| {
                                receiver.update(cx, |v, cx| {
                                    if let Some(picker) = &mut v.location {
                                        picker.choose(index, true);
                                        cx.notify();
                                    }
                                })
                            }),
                    )
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.folder_scroll)
        .size_full();
        div()
            .min_h_0()
            .h(px((len.min(9) * 36) as f32))
            .child(list)
            .into_any_element()
    }
}

impl MapView {
    pub(crate) fn change_location_button(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let pin = self
            .preview
            .and_then(|i| self.scene().nodes.get(i))
            .filter(|node| !self.scene().seated(node))
            .map(|node| node.pinned);
        div()
            .flex()
            .gap_1()
            .w_full()
            .flex_shrink_0()
            .child(
                tracked(control("editor-move-note", p, false), "editor-move-note")
                    .flex_1()
                    .border_1()
                    .border_color(rgb(p.line))
                    .child(tr("Переместить…"))
                    .on_click(cx.listener(|v, _, w, cx| v.begin_location(w, cx))),
            )
            .when_some(pin, |bar, pinned| {
                bar.child(
                    tracked(control("editor-pin", p, pinned), "editor-pin")
                        .flex_1()
                        .border_1()
                        .border_color(rgb(p.line))
                        .child(crate::tab_icon::pin(if pinned {
                            p.highlight
                        } else {
                            p.muted
                        }))
                        .child(tr(if pinned {
                            "Открепить"
                        } else {
                            "Закрепить"
                        }))
                        .on_click(cx.listener(move |v, _, w, cx| v.set_open_pin(!pinned, w, cx))),
                )
            })
            .into_any_element()
    }

    pub(crate) fn location_contents(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(picker) = &self.location else {
            return div().into_any_element();
        };
        let stale = picker.revision != self.board.revision()
            || self.preview_id() != Some(picker.source.as_str());
        let target = picker.target.filter(|_| !stale);
        let grid = match target {
            Some(Target::Grid(page, i)) => self
                .maps
                .get(FOLDERS + page)
                .and_then(|m| m.grids.get(i))
                .map(|g| (page, i, g)),
            _ => None,
        };
        let header = div()
            .flex()
            .gap_1()
            .items_center()
            .flex_shrink_0()
            .when(grid.is_some(), |d| {
                d.child(
                    tracked(control("location-back", p, false), "location-back")
                        .text_size(px(17.))
                        .child("‹")
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(loc) = &mut v.location {
                                loc.target = None;
                                loc.cells.selected = None;
                                loc.error = None;
                            }
                            cx.notify();
                        })),
                )
            })
            .child(
                div()
                    .flex_1()
                    .pl_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if grid.is_some() {
                        tr("Выбрать ячейку")
                    } else {
                        tr("Куда переместить")
                    }),
            );
        let mut d = div().flex().flex_col().min_h_0().gap_2().child(header);
        let hint = |s: String| {
            div()
                .text_color(rgb(p.muted))
                .text_size(px(12.))
                .truncate()
                .px_1()
                .flex_shrink_0()
                .child(s)
        };
        if stale {
            d = d.child(hint(tr_owned("Расположение изменилось. Повторите выбор")));
        } else if let Some((page, i, g)) = grid {
            d = d
                .child(hint(format!(
                    "{}  ›  {}",
                    page_title(&self.maps, page),
                    grid_title(g, i)
                )))
                .child(cells::cells(
                    self,
                    &picker.cells,
                    cells::Panel {
                        page,
                        ordinal: i,
                        height: 210.,
                        from_editor: true,
                        selection: |v| {
                            let p = v.location.as_mut()?;
                            p.error = None;
                            Some(&mut p.cells)
                        },
                    },
                    p,
                    cx,
                ))
                .child(hint(if let Some(k) = picker.cells.selected {
                    cell_title(g, k)
                } else if g.slots.iter().all(Option::is_some) {
                    tr_owned("Свободных ячеек нет")
                } else {
                    tr_owned("Выберите свободную ячейку")
                }));
        } else {
            if picker.grouped {
                d = d.child(
                    div()
                        .px_1()
                        .text_size(px(12.))
                        .text_color(rgb(p.muted))
                        .child(tr("Вместе с заметкой переместится вся группа.")),
                );
            }
            d = d.child(picker.folders(p, cx));
            if let Some(Target::Folder(page)) = target {
                d = d.child(hint(tr_format(
                    "На карте папки «{folder}»",
                    &[("folder", &page_title(&self.maps, page))],
                )));
            }
        }
        let enabled = picker.can_apply(self);
        d.when_some(picker.error, |d, e| {
            d.child(
                div()
                    .px_1()
                    .text_size(px(12.))
                    .text_color(rgb(p.muted))
                    .child(tr(e)),
            )
        })
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .justify_end()
                .items_center()
                .gap_2()
                .pt_2()
                .border_t_1()
                .border_color(rgb(p.line))
                .child(
                    control("location-cancel", p, false)
                        .child(tr("Отмена"))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.location = None;
                            cx.notify();
                        })),
                )
                .child(
                    tracked(
                        div()
                            .id("location-apply")
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .h(px(30.))
                            .px_3()
                            .cursor_pointer(),
                        "location-apply",
                    )
                    .bg(rgb(p.text))
                    .text_color(rgb(p.bg))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("Переместить"))
                    .hover(move |d| d.bg(rgb(p.highlight)))
                    .when(!enabled, |d| d.opacity(0.38).cursor_default())
                    .when(enabled, |d| {
                        d.on_click(cx.listener(|v, _, w, cx| v.apply_location(w, cx)))
                    }),
                ),
        )
        .into_any_element()
    }
}
