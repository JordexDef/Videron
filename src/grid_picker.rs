//! A map grid may hold 10,000 notes. Only paint visible rows on one
//! page of columns. A cell carries its absolute row-major slot.
use super::*;
use crate::{
    library_tools::{Hint, tracked},
    tr, tr_format,
};
use videron_map::grid::Grid;

pub(crate) fn grid_title(g: &Grid, ordinal: usize) -> String {
    if !g.title.trim().is_empty() {
        return g.title.clone();
    }
    let name = if g.is_track() {
        tr("Этапы")
    } else {
        tr("Сетка")
    };
    format!("{name} {}", ordinal + 1)
}

pub(crate) fn cell_title(g: &Grid, slot: usize) -> String {
    let col = slot % g.cols;
    let column = g
        .stages
        .get(col)
        .cloned()
        .unwrap_or_else(|| (col + 1).to_string());
    tr_format(
        "Столбец {column} · ряд {row}",
        &[
            ("column", &column),
            ("row", &(slot / g.cols + 1).to_string()),
        ],
    )
}

#[derive(Default)]
pub(crate) struct Choice {
    pub selected: Option<usize>,
    column: usize,
    cell_scroll: UniformListScrollHandle,
    visible_rows: std::cell::Cell<usize>,
}

pub(crate) struct Panel {
    pub page: usize,
    pub ordinal: usize,
    pub height: f32,
    pub from_editor: bool,
    pub selection: fn(&mut MapView) -> Option<&mut Choice>,
}

// A click from an older search result must not affect a newer offer, even
// when both point at the same grid. Each new choice owns a fresh handle.
#[derive(Clone)]
struct Receiver {
    selection: fn(&mut MapView) -> Option<&mut Choice>,
    handle: UniformListScrollHandle,
}

impl Receiver {
    fn get<'a>(&self, v: &'a mut MapView) -> Option<&'a mut Choice> {
        (self.selection)(v).filter(|c| std::rc::Rc::ptr_eq(&c.cell_scroll.0, &self.handle.0))
    }
}

const ROW: f32 = 30.;

fn page_size(stages: bool) -> usize {
    if stages { 3 } else { 8 }
}

fn column_window(first: usize, cols: usize, size: usize) -> std::ops::Range<usize> {
    let start = first.min(cols.saturating_sub(1)) / size * size;
    start..(start + size).min(cols)
}

// Skip occupied cells and reveal the new keyboard selection on either axis.
pub(super) fn navigate(picker: &mut Choice, g: &Grid, key: &str) {
    let n = g.slots.len();
    let next = match (key, picker.selected) {
        ("home", _) | ("right" | "down", None) => g.slots.iter().position(Option::is_none),
        ("end", _) | ("left" | "up", None) => g.slots.iter().rposition(Option::is_none),
        ("right", Some(i)) => (i + 1..n).find(|&j| g.slots[j].is_none()),
        ("left", Some(i)) => (0..i).rev().find(|&j| g.slots[j].is_none()),
        ("down", Some(i)) => (i + g.cols..n)
            .step_by(g.cols)
            .find(|&j| g.slots[j].is_none()),
        ("up", Some(i)) => (0..i)
            .rev()
            .skip(g.cols - 1)
            .step_by(g.cols)
            .find(|&j| g.slots[j].is_none()),
        _ => None,
    };
    if let Some(k) = next {
        select(picker, g, k);
    }
}

pub(crate) fn select(picker: &mut Choice, g: &Grid, k: usize) {
    if g.slots.get(k).is_some_and(Option::is_none) {
        let size = page_size(g.is_track());
        picker.column = (k % g.cols) / size * size;
        picker.selected = Some(k);
        picker
            .cell_scroll
            .scroll_to_item(k / g.cols, ScrollStrategy::Nearest);
    }
}

fn row(label: String, pal: Palette) -> Div {
    div()
        .w_full()
        .h(px(ROW))
        .flex()
        .items_center()
        .gap(px(4.))
        .pr(px(6.))
        .child(
            div()
                .w(px(23.))
                .flex_shrink_0()
                .flex()
                .justify_center()
                .text_size(px(11.))
                .text_color(rgb(pal.muted))
                .child(label),
        )
}

fn pager(
    receiver: Receiver,
    column: usize,
    end: usize,
    cols: usize,
    size: usize,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> Div {
    let button = |id: &'static str, text: &'static str, hint: &'static str, next: Option<usize>| {
        let target = cx.entity();
        let receiver = receiver.clone();
        let control = div()
            .id(id)
            .w(px(30.))
            .h(px(26.))
            .rounded_md()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(18.))
            .child(text)
            .when(next.is_none(), |d| d.opacity(0.35))
            .when_some(next, |d, first| {
                d.cursor_pointer()
                    .hover(move |d| d.bg(rgb(pal.active)))
                    .tooltip(move |_, cx| cx.new(move |_| Hint(hint, pal)).into())
                    .on_click(move |_, _, cx| {
                        target.update(cx, |v, cx| {
                            if let Some(p) = receiver.get(v) {
                                p.column = first;
                                p.selected = None;
                                cx.notify();
                            }
                        });
                    })
            });
        tracked(control, id)
    };
    div()
        .w_full()
        .h(px(28.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .child(button(
            "cell-columns-prev",
            "‹",
            "Предыдущие столбцы",
            column.checked_sub(size),
        ))
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(pal.muted))
                .child(format!("{}–{} / {}", column + 1, end, cols)),
        )
        .child(button(
            "cell-columns-next",
            "›",
            "Следующие столбцы",
            (end < cols).then_some(end),
        ))
}

pub(super) fn cells(
    v: &MapView,
    picker: &Choice,
    panel: Panel,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> AnyElement {
    let Panel {
        page,
        ordinal,
        from_editor,
        selection,
        height: available,
    } = panel;
    let receiver = Receiver {
        selection,
        handle: picker.cell_scroll.clone(),
    };
    let pages = receiver.clone();
    let grid = &v.maps[FOLDERS + page].grids[ordinal];
    let size = page_size(grid.is_track());
    let cols = column_window(picker.column, grid.cols, size);
    let paged = grid.cols > size;
    let header = row(String::new(), pal)
        .flex_shrink_0()
        .children(cols.clone().map(|column| {
            let label = grid.stages.get(column);
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .justify_center()
                .gap_1()
                .text_size(px(11.))
                .text_color(rgb(pal.muted))
                .child((column + 1).to_string())
                .when_some(label, |d, s| {
                    d.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(pal.text))
                            .child(s.clone()),
                    )
                })
        }));
    let (id, rows, width) = (grid.id, grid.rows, grid.cols);
    let max_rows = ((available - if paged { 58. } else { 30. }) / ROW)
        .floor()
        .clamp(1., 6.) as usize;
    let visible_rows = rows.min(max_rows);
    // Expanding filters or resizing a window can shrink the list to a single
    // row. Reveal the selection once on resize, without fighting wheel events.
    if picker.visible_rows.replace(visible_rows) != visible_rows
        && let Some(slot) = picker.selected
    {
        picker
            .cell_scroll
            .scroll_to_item(slot / width, ScrollStrategy::Nearest);
    }
    let height = ROW * visible_rows as f32;
    let visible = cols.clone();
    let selected = picker.selected;
    let entity = cx.entity();
    let list = uniform_list("location-grid-rows", rows, move |range, _, cx| {
        let v = entity.read(cx);
        let Some(g) = v
            .maps
            .get(FOLDERS + page)
            .and_then(|m| m.grids.get(ordinal))
            .filter(|g| g.id == id && g.cols == width && g.rows == rows)
        else {
            return Vec::new();
        };
        let open = if from_editor { v.preview_id() } else { None };
        range
            .map(|line| {
                row((line + 1).to_string(), pal).children(visible.clone().map(|column| {
                    let slot = line * width + column;
                    let filled = g.slots[slot].as_deref();
                    let button = div()
                        .id(("cell-target", slot))
                        .flex_1()
                        .min_w_0()
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(pal.line));
                    let button = if let Some(note) = filled {
                        let current = open == Some(note);
                        let hint = if current {
                            "Текущая ячейка"
                        } else {
                            "Ячейка занята"
                        };
                        let color = if current { pal.outline[1] } else { pal.muted };
                        button
                            .bg(rgb(pal.active))
                            .when(current, |d| d.border_color(rgb(color)))
                            .child(div().size(px(8.)).rounded_full().bg(rgb(color)))
                            .tooltip(move |_, cx| cx.new(move |_| Hint(hint, pal)).into())
                    } else {
                        let target = entity.clone();
                        let receiver = receiver.clone();
                        let active = selected == Some(slot);
                        button
                            .cursor_pointer()
                            .bg(rgb(pal.bg))
                            .text_color(rgb(pal.muted))
                            .when(active, |d| {
                                d.bg(rgb(pal.highlight))
                                    .border_color(rgb(pal.highlight))
                                    .text_color(rgb(pal.panel))
                            })
                            .when(!active, |d| {
                                d.hover(move |s| {
                                    s.bg(rgb(pal.active))
                                        .border_color(rgb(pal.muted))
                                        .text_color(rgb(pal.highlight))
                                })
                            })
                            .child(if active { "✓" } else { "+" })
                            .tooltip(move |_, cx| {
                                cx.new(move |_| Hint("Выбрать ячейку", pal)).into()
                            })
                            .on_click(move |_, _, cx| {
                                target.update(cx, |v, cx| {
                                    let free = v
                                        .maps
                                        .get(FOLDERS + page)
                                        .and_then(|m| m.grids.get(ordinal))
                                        .is_some_and(|g| {
                                            g.id == id
                                                && g.cols == width
                                                && g.rows == rows
                                                && g.slots.get(slot).is_some_and(Option::is_none)
                                        });
                                    if free && let Some(p) = receiver.get(v) {
                                        p.selected = Some(slot);
                                        cx.notify();
                                    }
                                });
                            })
                    };
                    #[cfg(feature = "screenshots")]
                    let button = tracked(button, format!("cell-target-{slot}"));
                    button
                }))
            })
            .collect()
    })
    .track_scroll(&picker.cell_scroll)
    .h(px(height))
    .w_full();

    let full = rows as f32 * ROW;
    div()
        .w_full()
        .flex()
        .flex_col()
        .min_h_0()
        .when(paged, |d| {
            d.child(pager(pages, cols.start, cols.end, grid.cols, size, pal, cx))
        })
        .child(header)
        .child(
            div()
                .relative()
                .h(px(height))
                .min_h_0()
                .child(list)
                .when(full > height, |d| {
                    let thumb = (height * height / full).max(15.);
                    let offset = -f32::from(picker.cell_scroll.0.borrow().base_handle.offset().y);
                    let top = (height - thumb) * (offset / (full - height)).clamp(0., 1.);
                    d.child(
                        div()
                            .absolute()
                            .right_0()
                            .top_0()
                            .bottom_0()
                            .w(px(3.))
                            .rounded_full()
                            .bg(rgb(pal.line))
                            .child(
                                div()
                                    .absolute()
                                    .top(px(top))
                                    .h(px(thumb))
                                    .w_full()
                                    .rounded_full()
                                    .bg(rgb(pal.muted)),
                            ),
                    )
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{column_window, page_size};

    #[test]
    fn every_column_is_reachable_in_both_grid_modes() {
        for size in [page_size(true), page_size(false)] {
            for count in 1..=100 {
                let actual = (0..count)
                    .step_by(size)
                    .flat_map(|start| column_window(start, count, size));
                assert!(actual.eq(0..count));
                assert!(column_window(usize::MAX, count, size).contains(&(count - 1)));
            }
        }
        assert_eq!(column_window(96, 100, 8), 96..100);
        assert_eq!(column_window(99, 100, 3), 99..100);
    }
}
