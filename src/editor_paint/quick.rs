//! The entry header and divider participate in block drag geometry, while
//! the original shaped paragraph keeps its exact text and IME coordinates.
use super::*;
use crate::library_tools::{Hint, Icon, icon};

const TOP: f32 = 14.;
const BAR: f32 = 28.;
const GAP: f32 = 4.;
const FOOT: f32 = 14.;
pub(super) const LEAD: f32 = TOP + BAR + GAP;
pub(super) const CHROME: f32 = LEAD + FOOT + 1.;

fn grip(color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            for dy in [-5., 0., 5.] {
                for dx in [-2.5, 2.5] {
                    let center = bounds.center() + point(px(dx), px(dy));
                    w.paint_quad(quad(
                        Bounds::new(center - point(px(1.25), px(1.25)), size(px(2.5), px(2.5))),
                        px(1.25),
                        rgb(color),
                        px(0.),
                        rgb(color),
                        BorderStyle::Solid,
                    ));
                }
            }
        },
    )
    .size(px(16.))
}

impl Editor {
    // Go stores epoch milliseconds. Convert each entry at its own local
    // UTC offset, including daylight-saving changes, without editing it.
    pub(crate) fn quick_date(created: &Value) -> Option<String> {
        const MONTHS: [&str; 12] = [
            "янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
        ];
        let millis = created
            .as_i64()
            .or_else(|| created.as_f64().map(|n| n as i64))?;
        let instant = jiff::Timestamp::from_millisecond(millis).ok()?;
        let dt = jiff::tz::TimeZone::system().to_datetime(instant);
        Some(format!(
            "{} {} {}, {:02}:{:02}",
            dt.day(),
            crate::tr(MONTHS[dt.month() as usize - 1]),
            dt.year(),
            dt.hour(),
            dt.minute()
        ))
    }

    pub(super) fn quick_entry(&self, row: usize, body: AnyElement, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let held = self.quick_handle == Some(row);
        let dragging = matches!(self.drag, Some(Drag::Block(i, j)) if i == row && i != j);
        let current = self
            .destination
            .as_ref()
            .is_some_and(|t| t.row == Some(row))
            || self.menu == Some(Menu::Find)
                && self.doc.caret.row == row
                && !self.finder.hits.is_empty();
        let button = |id: &'static str, label: &'static str| {
            div()
                .id((id, row))
                .flex()
                .items_center()
                .justify_center()
                .size(px(BAR))
                .flex_shrink_0()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(move |d| d.bg(rgb(p.active)))
                .tooltip(move |_, cx| cx.new(move |_| Hint(label, p)).into())
        };
        let remove = button("quick-remove", "Удалить запись")
            .child(icon(Icon::Trash, p.muted))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |v, _, w, cx| {
                cx.stop_propagation();
                v.quick_remove(row, w, cx);
            }));
        #[cfg(feature = "screenshots")]
        let remove =
            crate::library_checks::watch_filter(remove.relative(), format!("quick-remove-{row}"));
        let header = div()
            .flex()
            .items_center()
            .w_full()
            .h(px(BAR))
            .gap(px(4.))
            .mb(px(GAP))
            .text_size(px(12.))
            .text_color(rgb(p.muted))
            .child(
                div()
                    .flex_shrink_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(held || current, |d| d.text_color(rgb(p.outline[1])))
                    .child(if self.content_width() >= 264. {
                        crate::tr_format("Запись {index}", &[("index", &(row + 1).to_string())])
                    } else {
                        format!("№{}", row + 1)
                    }),
            )
            .child(div().flex_1().min_w_0().truncate().pl(px(8.)).when_some(
                Self::quick_date(&self.doc.body[row]["created"]),
                |d, date| d.child(date),
            ))
            .when(self.doc.body.len() > 1, |d| {
                let handle = button("quick-grip", "Перетащите запись или нажмите ↑ и ↓")
                    .cursor(if dragging {
                        CursorStyle::ClosedHand
                    } else {
                        CursorStyle::OpenHand
                    })
                    .when(held, |b| b.bg(rgb(p.active)))
                    .child(grip(if held { p.outline[1] } else { p.muted }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, _, w, cx| {
                            cx.stop_propagation();
                            v.quick_grab(row, w, cx);
                        }),
                    );
                #[cfg(feature = "screenshots")]
                let handle = crate::library_checks::watch_filter(
                    handle.relative(),
                    format!("quick-grip-{row}"),
                );
                d.child(handle)
            })
            .child(remove);
        div()
            .relative()
            .w(px(self.content_width()))
            .flex_shrink_0()
            .pt(px(TOP))
            .pb(px(FOOT))
            .border_b_1()
            .border_color(rgb(p.line))
            .when(dragging, |d| d.opacity(0.5))
            .when(current || held, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(TOP))
                        .bottom(px(FOOT))
                        .left(px(-12.))
                        .w(px(2.))
                        .rounded_sm()
                        .bg(rgb(p.outline[1])),
                )
            })
            .child(header)
            .child(body)
    }
}
