use super::*;
use std::collections::BTreeMap;

pub(crate) struct SheetOverlay {
    g: Grid,
    selected: Vec<(Cell, Cell)>,
    reference: Vec<(usize, Cell, Cell)>,
    fill: Option<(Cell, Cell)>,
    preview: Option<(String, String)>,
    handle: bool,
    headers: Option<Axis>,
}

fn fill_caption(
    start: Cell,
    (first, last): (Cell, Cell),
    values: &(String, String),
    copying: bool,
) -> String {
    let end = Cell(
        if first.0 < start.0 { first.0 } else { last.0 },
        if first.1 < start.1 { first.1 } else { last.1 },
    );
    let (label, raw) = if copying {
        ("Копия · ", &values.1)
    } else {
        ("", &values.0)
    };
    // The preview already removed the storage escape. A remaining apostrophe is data.
    let mut chars = raw.chars();
    let mut value = chars
        .by_ref()
        .take(30)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>();
    if chars.next().is_some() {
        value.push('…');
    }
    if value.is_empty() {
        value.push_str(&crate::tr("Пусто"));
    }
    format!("{} · {}{value}", end.label(), crate::tr(label))
}

impl Editor {
    pub(crate) fn canvas_sheet_overlays(&self, _cx: &App) -> BTreeMap<usize, SheetOverlay> {
        let mut overlays = BTreeMap::new();
        let Some(s) = self.widgets.canvas_table.as_ref() else {
            return overlays;
        };
        let Some(g) = self.table_grid(s.index) else {
            return overlays;
        };
        let (a, b) = s.range();
        let mut selected = vec![(a, b)];
        for i in &s.extra {
            match s.axis {
                Some(Rows) if !(a.0..=b.0).contains(i) => {
                    selected.push((Cell(*i, 0), Cell(*i, g.cols - 1)))
                }
                Some(Cols) if !(a.1..=b.1).contains(i) => {
                    selected.push((Cell(0, *i), Cell(g.rows - 1, *i)))
                }
                _ => {}
            }
        }
        let fill = if let Drag::Fill(to) = s.drag {
            fill_series::expanded(a, b, to)
        } else {
            None
        };
        overlays.insert(
            s.index,
            SheetOverlay {
                g,
                selected,
                reference: Vec::new(),
                fill,
                preview: if let Drag::Fill(to) = s.drag {
                    s.preview.at(&self.doc.body[0], s.index, a, b, to)
                } else {
                    None
                },
                handle: s.axis.is_none() && !s.editing,
                headers: s.axis,
            },
        );
        let elements = &self.doc.body[0]["board"]["elements"];
        let live = if let Drag::Reference(pick) = s.drag {
            Some((
                pick.sheet,
                pick.start.min(pick.end),
                pick.start.max(pick.end),
            ))
            .filter(|range| !s.references.visible.contains(range))
        } else {
            None
        };
        for (ordinal, (index, a, b)) in s.references.visible.iter().copied().chain(live).enumerate()
        {
            if let std::collections::btree_map::Entry::Vacant(slot) = overlays.entry(index) {
                let Some(g) = Grid::geometry(&elements[index]) else {
                    continue;
                };
                slot.insert(SheetOverlay {
                    g,
                    selected: Vec::new(),
                    reference: Vec::new(),
                    fill: None,
                    preview: None,
                    handle: false,
                    headers: None,
                });
            }
            if let Some(overlay) = overlays.get_mut(&index) {
                overlay.reference.push((ordinal, a, b));
            }
        }
        overlays
    }
}
impl SheetOverlay {
    pub(crate) fn paint(
        &self,
        base: Pos,
        turn: crate::rotation::Turn,
        zoom: f32,
        pal: Palette,
        w: &mut Window,
        cx: &mut App,
    ) {
        let g = self.g;
        let screen = |pt: Pos| point(px(base.x + pt.x * zoom), px(base.y + pt.y * zoom));
        let paint =
            |a: Cell, b: Cell, color: u32, alpha: u32, axis: Option<Axis>, w: &mut Window| {
                let mut origin = g.origin(a.min(b));
                if let Some(axis) = axis {
                    match axis {
                        Rows => origin.x = 0.,
                        Cols => origin.y = g.title,
                    }
                }
                let bounds = Bounds::from_corners(screen(origin), screen(g.corner(a.max(b))));
                turn.quad(bounds, 0., rgba((color << 8) | alpha), 1.7, rgb(color), w);
            };
        let accent = pal.outline[0];
        for &(a, b) in &self.selected {
            paint(a, b, accent, 28, self.headers, w);
        }
        for &(i, a, b) in &self.reference {
            paint(a, b, references::color(i, pal.bg == DARK.bg), 36, None, w);
        }
        if let Some((a, b)) = self.fill {
            if let Some(extra) = Growth::for_fill(g, b, zoom) {
                extra.preview(base, turn, zoom, accent, w);
            }
            paint(a, b, accent, 20, None, w)
        }
        if let (Some(values), Some(fill), Some((start, _))) =
            (&self.preview, self.fill, self.selected.first())
        {
            let m = w.modifiers();
            let value = fill_caption(*start, fill, values, m.control || m.platform);
            let mouse = w.mouse_position();
            let width = (value.chars().count() as f32 * 8. + 24.).max(60.);
            let size = w.viewport_size();
            let x = (mouse.x + px(14.)).min(size.width - px(width + 4.));
            let y = (mouse.y + px(12.)).min(size.height - px(29.));
            let b = Bounds::new(point(x, y), gpui::size(px(width), px(25.)));
            w.paint_quad(quad(
                b,
                px(5.),
                rgb(pal.panel),
                px(1.),
                rgb(pal.line),
                BorderStyle::Solid,
            ));
            crate::document_paint::text(&value, b, 12., pal.text, false, TextAlign::Center, w, cx);
        }
        if self.handle {
            let pos = turn.point(screen(g.fill_handle(self.selected[0].1, zoom)))
                - point(px(4.5), px(4.5));
            let bounds = Bounds::new(pos, size(px(9.), px(9.)));
            w.paint_quad(quad(
                bounds,
                px(4.5),
                rgb(accent),
                px(1.),
                rgb(pal.bg),
                BorderStyle::Solid,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cell, fill_caption, fill_series};
    #[test]
    fn reversed_and_forward_fill_preview_includes_terminal_cell_and_copy_mode() {
        let start = Cell(2, 1);
        let values = ("12".to_string(), String::new());
        for (to, address) in [
            (Cell(0, 1), "C1"),
            (Cell(4, 0), "A5"),
            (Cell(6, 1), "C7"),
            (Cell(3, 3), "D5"),
        ] {
            let fill = fill_series::expanded(start, Cell(4, 2), to).unwrap();
            assert_eq!(
                fill_caption(start, fill, &values, false),
                format!("{address} · 12")
            );
            assert_eq!(
                fill_caption(start, fill, &values, true),
                format!("{address} · Копия · Пусто")
            );
        }
    }
}
