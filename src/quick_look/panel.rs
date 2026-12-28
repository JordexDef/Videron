use super::*;
use crate::{
    library_tools::Hint,
    map_reading::{Button, glyph},
    session_panel::control,
};

fn action(
    id: &'static str,
    key: &'static str,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    let b =
        control(id, pal, false).on_click(cx.listener(move |v, _, w, cx| v.look_action(key, w, cx)));
    #[cfg(feature = "screenshots")]
    let b = crate::library_checks::watch_filter(b.relative(), id);
    b
}

fn icon_button(
    id: &'static str,
    key: &'static str,
    tip: &'static str,
    icon: Button,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    action(id, key, pal, cx)
        .tooltip(move |_, cx| cx.new(move |_| Hint(tip, pal)).into())
        .child(glyph(icon, pal.text))
}

impl MapView {
    pub(crate) fn look_panel(
        &self,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let d = self.explorer.look.dialog.as_ref()?;
        if self.io.blocked() || self.access.menu {
            return None;
        }
        let node = d.order.current().node(&self.maps[FOLDERS..])?;
        let store = self.io.store.as_ref()?;
        let private = public(store, node).is_none();
        let size = w.viewport_size();
        let width = (f32::from(size.width) * 0.94).min(760.);
        let height = (f32::from(size.height) * 0.85).min(620.);
        let count = d.order.items.len();
        let header = div()
            .flex()
            .items_center()
            .h(px(50.))
            .px_3()
            .gap_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(pal.line))
            .child(if private {
                library_sidebar::icon(library_sidebar::Icon::Lock, 17., pal.muted)
                    .into_any_element()
            } else {
                let kind = store.tab_symbol(&node.id).0;
                let style = self.style_preview();
                tab_icon::sized_note(
                    kind,
                    style.appearance(node).icon,
                    style.symbol_tint(node, kind, pal),
                    17.,
                )
            })
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(15.))
                    .child(crate::protected_title::label(
                        "quick-look-mask",
                        private,
                        pal.text,
                        || node.title.clone(),
                    )),
            )
            .child(icon_button(
                "look-close",
                "escape",
                "Закрыть",
                Button::Close,
                pal,
                cx,
            ));
        let body =
            div()
                .id("look-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&d.scroll)
                .bg(rgb(pal.bg))
                .child(div().px(px(20.)).py_4().w_full().child(d.content.render(
                    width - 42.,
                    pal,
                    cx,
                )));
        let footer = div()
            .flex()
            .items_center()
            .h(px(52.))
            .px_3()
            .flex_shrink_0()
            .gap_2()
            .border_t_1()
            .border_color(rgb(pal.line))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(rgb(pal.muted))
                    .when(width >= 470., |b| b.child(crate::tr("Пробел — закрыть"))),
            )
            .when(count > 1, |b| {
                b.child(icon_button(
                    "look-prev",
                    "left",
                    "Предыдущая заметка",
                    Button::Previous,
                    pal,
                    cx,
                ))
                .child(div().min_w(px(50.)).text_center().child(format!(
                    "{} / {}",
                    d.order.index + 1,
                    count
                )))
                .child(icon_button(
                    "look-next",
                    "right",
                    "Следующая заметка",
                    Button::Next,
                    pal,
                    cx,
                ))
            })
            .child(
                div().flex_1().flex().justify_end().child(
                    action("look-open", "enter", pal, cx)
                        .border_1()
                        .border_color(rgb(pal.line))
                        .child(crate::tr("Открыть"))
                        .when(width >= 470., |b| {
                            b.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(pal.muted))
                                    .child("Enter"),
                            )
                        }),
                ),
            );
        Some(
            div()
                .id("quick-look")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(if self.dark(w) { 0x00000068 } else { 0x11151c32 }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|v, _, w, cx| {
                        v.look_action("escape", w, cx);
                        cx.stop_propagation();
                    }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .w(px(width))
                        .h(px(height))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .rounded_lg()
                        .shadow_lg()
                        .border_1()
                        .border_color(rgb(pal.line))
                        .bg(rgb(pal.panel))
                        .child(header)
                        .child(body)
                        .child(footer),
                )
                .into_any_element(),
        )
    }
}
