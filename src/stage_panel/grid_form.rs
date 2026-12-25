//! Numeric grid drafts stay local until the whole form validates. A world
//! point survives changes to the pane or the camera while the form is open.
use super::*;
use std::cell::Cell;
use videron_map::board::{GridPlacement, GridSettings};

const SWATCHES: [(u32, &str); 7] = [
    (0xb9bdc2, "Серебристый"),
    (0xa7b9cf, "Синий"),
    (0xc5aa86, "Охра"),
    (0xb5a4c8, "Сиреневый"),
    (0xcb9890, "Коралловый"),
    (0x8197b2, "Стальной синий"),
    (0xb8b09b, "Песочный"),
];
pub(crate) const DEFAULT_COLOR: u32 = SWATCHES[1].0;

pub(crate) fn swatches(current: Option<u32>, pal: Palette, cx: &mut Context<MapView>) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(28.))
        .child(div().text_color(rgb(pal.muted)).child(tr("Цвет")));
    for (i, (color, label)) in SWATCHES.into_iter().enumerate() {
        let selected = Some(color) == current;
        let swatch = div()
            .id(("area-color", i))
            .role(accesskit::Role::Button)
            .aria_label(tr(label))
            .tooltip(move |_, cx| cx.new(move |_| library_tools::Hint(label, pal)).into())
            .aria_toggled(selected.into())
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_2()
            .cursor_pointer()
            .border_color(rgb(if selected { pal.highlight } else { pal.panel }))
            .hover(move |d| d.border_color(rgb(pal.muted)))
            .child(div().size(px(18.)).rounded_full().bg(rgb(color)))
            .on_click(cx.listener(move |v, _, _, cx| {
                if let Some(name) = &mut v.explorer.naming {
                    name.color = Some(color);
                } else if let Some(form) = v.active_grid_form() {
                    form.color = Some(color);
                }
                cx.notify();
            }));
        row = row.child(library_tools::tracked(swatch, label));
    }
    row
}

const COLS: usize = 0;
const ROWS: usize = 1;
const DX: usize = 2;
const DY: usize = 3;
const LABELS: [&str; 4] = ["Столбцы", "Ряды", "По горизонтали", "По вертикали"];
const PITCH_MIN: usize = 24;
const PITCH_MAX: usize = 320;
const RAIL: f32 = 120.;
const THUMB: f32 = 14.;

fn limits(i: usize) -> (usize, usize) {
    if i < DX {
        (1, 100)
    } else {
        (PITCH_MIN, PITCH_MAX)
    }
}

fn number(i: usize, raw: &str) -> Option<usize> {
    let (min, max) = limits(i);
    let value = raw.trim().parse::<usize>().ok()?;
    (min..=max).contains(&value).then_some(value)
}

fn slider_value(x: f32, start: f32) -> usize {
    let t = ((x - start - THUMB * 0.5) / RAIL).clamp(0., 1.);
    PITCH_MIN + ((PITCH_MAX - PITCH_MIN) as f32 * t).round() as usize
}

pub(super) struct Form {
    pub(super) fields: [Entity<CaptionInput>; 4],
    expanded: bool,
    track: bool,
    color: Option<u32>,
    point: Option<Pos>,
    dragging: Option<(usize, f32)>,
}

impl Form {
    pub(super) fn new(original: Option<&Grid>, dark: bool, cx: &mut Context<MapView>) -> Self {
        let numbers = original.map_or([6, 4, 96, 96], |g| {
            [g.cols, g.rows, g.step.x as usize, g.step.y as usize]
        });
        let fields = std::array::from_fn(|i| {
            cx.new(|cx| {
                let mut field =
                    CaptionInput::single_line(numbers[i].to_string(), cx).placeholder(LABELS[i]);
                field.resize(42., dark, cx);
                field
            })
        });
        Self {
            fields,
            expanded: original.is_some(),
            track: original.is_some_and(|g| g.is_track()),
            color: original.map_or(Some(DEFAULT_COLOR), |g| g.color),
            point: None,
            dragging: None,
        }
    }

    fn values(&self, cx: &App) -> Result<[usize; 4], usize> {
        let mut values = [0; 4];
        for (i, field) in self.fields.iter().enumerate() {
            values[i] = number(i, field.read(cx).as_str()).ok_or(i)?;
        }
        Ok(values)
    }

    pub(super) fn command(
        &self,
        title: &str,
        original: Option<&Grid>,
        center: Pos,
        cx: &App,
    ) -> board::Result<Command> {
        let title = board::grid_name(title)?;
        let [cols, rows, dx, dy] = self.values(cx).map_err(|i| {
            if i < DX {
                "Введите целое число от 1 до 100"
            } else {
                "Шаг от 24 до 320"
            }
        })?;
        let settings = GridSettings {
            title,
            color: self.color,
            cols,
            rows,
            step: p(dx as f32, dy as f32),
        };
        Ok(if let Some(grid) = original {
            Command::ConfigureGrid(grid.id, settings)
        } else {
            Command::CreateGrid(
                self.point
                    .map_or(GridPlacement::Near(center), GridPlacement::FirstSeat),
                settings,
            )
        })
    }

    pub(super) fn focus_step(&self, w: &mut Window, cx: &mut Context<MapView>) {
        self.fields[DX].read(cx).focus_handle(cx).focus(w, cx);
    }

    pub(super) fn focus_error(
        &mut self,
        title: &Entity<CaptionInput>,
        message: &str,
        w: &mut Window,
        cx: &mut Context<MapView>,
    ) {
        let mut field = title;
        if board::grid_name(title.read(cx).as_str()).is_ok() {
            let i =
                self.values(cx)
                    .err()
                    .unwrap_or(if self.track || message == board::FULL_STAGE {
                        ROWS
                    } else {
                        COLS
                    });
            self.expanded |= i >= DX;
            field = &self.fields[i];
        }
        field.update(cx, |field, cx| field.focus_and_select(w, cx));
    }

    pub(super) fn key(
        &mut self,
        title: &Entity<CaptionInput>,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<MapView>,
    ) {
        let focused = self
            .fields
            .iter()
            .position(|f| f.read(cx).focus_handle(cx).is_focused(w));
        if k.key == "tab" {
            // The spacing fields are keyboard reachable even when folded.
            let order: Vec<_> = std::iter::once(title)
                .chain(self.fields.iter().skip(usize::from(self.track)))
                .collect();
            let at = order
                .iter()
                .position(|f| f.read(cx).focus_handle(cx).is_focused(w))
                .unwrap_or_default();
            let next =
                (at + if k.modifiers.shift {
                    order.len() - 1
                } else {
                    1
                }) % order.len();
            self.expanded |= next >= order.len() - 2;
            order[next].update(cx, |field, cx| field.focus_and_select(w, cx));
        } else if let Some(i) = focused {
            let (min, max) = limits(i);
            let current = number(i, self.fields[i].read(cx).as_str()).unwrap_or(min);
            let value = if k.key == "up" {
                (current + 1).min(max)
            } else {
                (current - 1).max(min)
            };
            self.set_number(i, value, w, cx);
        }
    }

    fn set_number(&self, i: usize, value: usize, w: &mut Window, cx: &mut Context<MapView>) {
        let value = value.to_string();
        self.fields[i].update(cx, |input, cx| {
            if input.as_str() != value {
                input.set_display_value(&value, w, cx);
            }
            input.focus_and_select(w, cx);
        });
    }

    pub(super) fn origin(&self, popup: &Popup, view: &MapView, w: &Window) -> Pos {
        let camera = view.scene().camera;
        let anchor = if let Some(point) = self.point {
            view.center(w) + camera.screen(point)
        } else if let Some(grid) = popup.original.as_ref() {
            let geo = Geometry::new(grid, camera);
            view.center(w) + geo.title + p(geo.half_title, 0.)
        } else {
            popup.anchor
        };
        let size = w.viewport_size();
        let height = 306.
            + if self.expanded { 76. } else { 0. }
            + if popup.error.is_some() { 48. } else { 0. };
        place(anchor, p(size.width.into(), size.height.into()), height)
    }

    fn slider(&self, i: usize, pal: Palette, cx: &mut Context<MapView>) -> Stateful<Div> {
        let value = number(i, self.fields[i].read(cx).as_str()).unwrap_or(PITCH_MIN);
        let x = RAIL * (value - PITCH_MIN) as f32 / (PITCH_MAX - PITCH_MIN) as f32;
        let left = Rc::new(Cell::new(0.));
        let capture = left.clone();
        let rail = div()
            .id(("grid-step", i))
            .relative()
            .w(px(RAIL + THUMB))
            .h(px(26.))
            .cursor_pointer()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, _, _| capture.set(f32::from(bounds.origin.x)),
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .absolute()
                    .left(px(THUMB * 0.5))
                    .top(px(11.))
                    .w(px(RAIL))
                    .h(px(4.))
                    .rounded_full()
                    .bg(rgb(pal.line))
                    .child(
                        div()
                            .h_full()
                            .w(px(x))
                            .rounded_full()
                            .bg(rgb(pal.highlight)),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .top(px(6.))
                    .left(px(x))
                    .size(px(THUMB))
                    .rounded_full()
                    .bg(rgb(pal.highlight)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                    w.prevent_default();
                    if let Some(form) = v.active_grid_form() {
                        form.dragging = Some((i, left.get()));
                        form.set_number(i, slider_value(pos(e.position).x, left.get()), w, cx);
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        library_tools::tracked(
            rail,
            if i == DX {
                "grid-slider-x"
            } else {
                "grid-slider-y"
            },
        )
    }

    pub(super) fn render(
        &self,
        popup: &Popup,
        w: &Window,
        pal: Palette,
        cx: &mut Context<MapView>,
    ) -> Div {
        let create = popup.original.is_none();
        let title = popup.input.as_ref().unwrap();
        let field = |f: &Entity<CaptionInput>, invalid: bool, cx: &mut Context<MapView>| {
            let focus = f.read(cx).focus_handle(cx).is_focused(w);
            div()
                .h(px(30.))
                .px(px(8.))
                .border_1()
                .rounded_md()
                .bg(rgb(pal.bg))
                .border_color(rgb(if invalid {
                    pal.outline[3]
                } else if focus {
                    pal.highlight
                } else {
                    pal.line
                }))
                .child(f.clone())
        };
        let numeric = |i: usize, cx: &mut Context<MapView>| {
            let input = &self.fields[i];
            let valid = number(i, input.read(cx).as_str());
            if self.track && i == COLS {
                return div()
                    .w(px(60.))
                    .flex()
                    .justify_center()
                    .text_color(rgb(pal.muted))
                    .child(input.read(cx).value());
            }
            field(input, valid.is_none(), cx)
        };
        let mut dims = div().flex().justify_between().h(px(30.)).items_center();
        for i in [COLS, ROWS] {
            dims = dims.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(tr(if self.track && i == COLS {
                        "Этапы"
                    } else {
                        LABELS[i]
                    }))
                    .child(numeric(i, cx)),
            );
        }
        let toggle = accessible_button(
            div().id("grid-spacing-toggle"),
            "grid-spacing-toggle",
            tr("Шаг сетки"),
        )
        .aria_toggled(self.expanded.into())
        .flex()
        .items_center()
        .justify_between()
        .h(px(26.))
        .rounded_md()
        .cursor_pointer()
        .hover(move |d| d.bg(rgb(pal.active)))
        .child(div().font_weight(FontWeight::MEDIUM).child(tr("Шаг сетки")))
        .child(
            div()
                .text_size(px(16.))
                .text_color(rgb(pal.muted))
                .child(if self.expanded { "▴" } else { "▾" }),
        )
        .on_click(cx.listener(|v, _, w, cx| {
            if let Some(form) = v.active_grid_form() {
                form.expanded = !form.expanded;
                if form.expanded {
                    form.focus_step(w, cx);
                } else {
                    form.fields[ROWS].read(cx).focus_handle(cx).focus(w, cx);
                }
                cx.notify();
            }
        }));
        let label = if create {
            "Новая сетка"
        } else if self.track {
            "Настроить дорожку"
        } else {
            "Настроить сетку"
        };
        let mut body = div()
            .flex()
            .flex_col()
            .p(px(12.))
            .gap(px(8.))
            .text_size(px(13.))
            .text_color(rgb(pal.text))
            .child(div().h(px(20.)).child(heading(tr_owned(label))))
            .child(field(
                title,
                board::grid_name(title.read(cx).as_str()).is_err(),
                cx,
            ))
            .child(swatches(self.color, pal, cx))
            .child(dims)
            .child(library_tools::tracked(toggle, "grid-spacing-toggle"));
        if self.expanded {
            for i in [DX, DY] {
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .h(px(30.))
                        .child(
                            div()
                                .w(px(111.))
                                .text_color(rgb(pal.muted))
                                .child(tr(LABELS[i])),
                        )
                        .child(self.slider(i, pal, cx))
                        .child(numeric(i, cx)),
                );
            }
        }
        let preview = div()
            .h(px(60.))
            .rounded_md()
            .bg(rgb(pal.bg))
            .flex()
            .items_center()
            .justify_around();
        let preview = match self.values(cx) {
            Ok(values @ [cols, rows, dx, dy]) => {
                let dimensions = format!("{} × {}", cols * dx, rows * dy);
                let tint = self
                    .color
                    .map(|c| tab_icon::blend(c, pal.text, pal.bg == LIGHT.bg))
                    .unwrap_or(pal.muted);
                preview.child(sample(values, tint)).child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(pal.muted))
                                .child(tr("Размер на карте")),
                        )
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(dimensions)),
                )
            }
            Err(_) => preview.text_color(rgb(pal.muted)).child("—"),
        };
        #[cfg(feature = "screenshots")]
        let body = library_checks::watch_filter(body.relative(), "grid-form");
        body.child(preview)
            .when_some(popup.error, |d, message| {
                d.child(div().text_color(rgb(pal.outline[3])).child(tr(message)))
            })
            .child(popup.actions(
                if create {
                    "Создать"
                } else {
                    "Сохранить"
                },
                pal,
                cx,
            ))
    }
}

fn place(anchor: Pos, size: Pos, height: f32) -> Pos {
    let edge = (size.x - WIDTH - 8.).max(8.);
    let x = if anchor.x + 8. <= edge {
        anchor.x + 8.
    } else {
        anchor.x - 8. - WIDTH
    };
    p(
        x.clamp(8., edge),
        anchor.y.clamp(8., (size.y - height - 8.).max(8.)),
    )
}

// Sample representative rows and columns. For a dense grid this caps the
// number of painted dots at 31 × 13 and still includes the two extremes.
fn sample_axis(count: usize, length: f32) -> Vec<f32> {
    if count == 1 {
        return vec![0.];
    }
    let intervals = ((length / 3.5).floor() as usize).clamp(1, count - 1);
    (0..=intervals)
        .map(|i| (i as f32 / intervals as f32 - 0.5) * length)
        .collect()
}

fn sample([cols, rows, dx, dy]: [usize; 4], tint: u32) -> impl IntoElement {
    let width = ((cols - 1) * dx) as f32;
    let height = ((rows - 1) * dy) as f32;
    let scale = 0.13_f32.min(105. / width.max(1.)).min(43. / height.max(1.));
    let xs = sample_axis(cols, width * scale);
    let ys = sample_axis(rows, height * scale);
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let center = pos(bounds.center()) - p(1.3, 1.3);
            w.paint_layer(|w| {
                for y in &ys {
                    for x in &xs {
                        w.paint_quad(quad(
                            Bounds::new(
                                point(px(center.x + x), px(center.y + y)),
                                size(px(2.6), px(2.6)),
                            ),
                            px(1.3),
                            rgb(tint),
                            px(0.),
                            rgba(0),
                            BorderStyle::Solid,
                        ));
                    }
                }
            });
        },
    )
    .w(px(116.))
    .h(px(50.))
}

impl MapView {
    fn active_grid_form(&mut self) -> Option<&mut Form> {
        self.stage_popup.as_mut()?.form.as_mut()
    }

    pub(crate) fn grid_settings(
        &mut self,
        id: Option<u64>,
        point: Option<Pos>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.idx < FOLDERS
            || self.io.blocked()
            || self.shielded()
            || self.archive.version.is_some()
            || session::pending(cx)
        {
            return;
        }
        let grid = if let Some(id) = id {
            let Some(grid) = self.maps[self.idx].grids.iter().find(|g| g.id == id) else {
                return;
            };
            Some(grid.clone())
        } else {
            None
        };
        self.open_stage(Mode::Grid, grid, pos(w.mouse_position()), w, cx);
        if let Some(form) = self.active_grid_form() {
            form.point = point;
        }
    }

    pub(super) fn spacing_drag(
        &mut self,
        down: bool,
        x: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(form) = self.active_grid_form()
            && let Some((i, start)) = form.dragging
        {
            if down {
                form.set_number(i, slider_value(x, start), w, cx);
            } else {
                form.dragging = None;
            }
            cx.notify();
        }
    }
}

#[cfg(feature = "screenshots")]
impl Popup {
    pub(crate) fn grid_field(&self, i: usize) -> Entity<CaptionInput> {
        self.form.as_ref().unwrap().fields[i].clone()
    }
    pub(crate) fn expanded(&self) -> bool {
        self.form.as_ref().unwrap().expanded
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn spacing_intervals_and_dimensions_reject_invalid_values() {
        for (i, min, max) in [(COLS, 1, 100), (ROWS, 1, 100), (DX, 24, 320), (DY, 24, 320)] {
            assert_eq!(number(i, &min.to_string()), Some(min));
            assert_eq!(number(i, &max.to_string()), Some(max));
            assert_eq!(number(i, &(max + 1).to_string()), None);
            assert_eq!(number(i, &(min - 1).to_string()), None);
            for raw in [
                "",
                "  ",
                "2.5",
                "3e1",
                "-1",
                "12a",
                "999999999999999999999999",
            ] {
                assert_eq!(number(i, raw), None);
            }
        }
        assert_eq!(slider_value(-20., 0.), 24);
        assert_eq!(slider_value(300., 0.), 320);
        assert_eq!(slider_value(80., 13.), 172);
    }

    #[test]
    fn dense_sample_includes_edges_and_panel_stays_in_frame() {
        assert_eq!(sample_axis(1, 0.), vec![0.]);
        assert_eq!(sample_axis(6, 62.).len(), 6);
        for span in [0.5, 43., 105.] {
            let samples = sample_axis(100, span);
            assert_eq!(samples[0], -span * 0.5);
            assert_eq!(*samples.last().unwrap(), span * 0.5);
            assert!(samples.len() <= 31);
        }
        for size in [p(860., 480.), p(1220., 840.)] {
            for anchor in [p(-20., -100.), size * 0.5, size, size * 3.] {
                let at = place(anchor, size, 430.);
                assert!(at.x >= 8. && at.x + WIDTH <= size.x - 8.);
                assert!(at.y >= 8. && at.y + 430. <= size.y - 8.);
            }
        }
    }
}
