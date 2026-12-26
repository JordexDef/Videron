//! Shared duration selector. Moving the cursor never changes a lock policy.
//! Only a click or an explicit keyboard confirmation commits the selection.
use super::*;
use crate::library_tools::{Icon, icon, tracked};

pub(crate) struct Choices {
    pub id: &'static str,
    pub label: &'static str,
    pub selected: usize,
    pub options: Vec<SharedString>,
}

pub(crate) struct TimePicker {
    pub focus: FocusHandle,
    cursor: Option<usize>,
}

impl TimePicker {
    pub(crate) fn new(cx: &App) -> Self {
        Self {
            focus: cx.focus_handle(),
            cursor: None,
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.cursor.is_some()
    }

    pub(crate) fn row(
        &self,
        choices: Choices,
        pal: Palette,
        cx: &Context<MapView>,
        picker: fn(&mut MapView) -> Option<&mut Self>,
        choose: impl Fn(&mut MapView, usize, &mut Window, &mut Context<MapView>) + Clone + 'static,
    ) -> Div {
        let Choices {
            id,
            label,
            selected,
            options,
        } = choices;
        let label = crate::tr(label);
        let value = options[selected].clone();
        let last = options.len() - 1;
        let expanded = self.is_open();
        let button = tracked(div().id(id), id)
            .role(accesskit::Role::ComboBox)
            .accessibility_id(id)
            .aria_label(label.clone())
            .aria_value(value.clone())
            .aria_expanded(expanded)
            .when(!expanded, |b| b.track_focus(&self.focus))
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .min_h(px(32.))
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(rgb(if expanded { pal.accent() } else { pal.line }))
            .focus(move |b| b.border_color(rgb(pal.accent())))
            .bg(rgb(pal.bg))
            .hover(move |b| b.bg(rgb(pal.hover())))
            .cursor_pointer()
            .child(div().min_w_0().child(value))
            .child(icon(Icon::Down, pal.muted))
            .on_click(cx.listener(move |v, _, w, cx| {
                if let Some(p) = picker(v) {
                    p.cursor = Some(selected);
                    p.focus.focus(w, cx);
                    cx.notify();
                }
            }));
        let confirm = choose.clone();
        let field = div()
            .relative()
            .w(px(208.))
            .max_w_full()
            .child(button)
            .on_key_down(cx.listener(move |v, e: &KeyDownEvent, w, cx| {
                if crate::shortcuts::prefers_text(e) || crate::shortcuts::composing(w) {
                    return;
                }
                let Some(p) = picker(v) else { return };
                match crate::shortcuts::key(&e.keystroke) {
                    "tab" => {
                        if p.cursor.take().is_some() {
                            cx.notify();
                        }
                        return; // Let the parent advance through its own focus order.
                    }
                    "escape" if p.is_open() => p.cursor = None,
                    "enter" | "space" if e.is_held => {}
                    "enter" | "space" => match p.cursor.take() {
                        Some(i) => confirm(v, i.min(last), w, cx),
                        None => p.cursor = Some(selected),
                    },
                    "home" => p.cursor = Some(0),
                    "end" => p.cursor = Some(last),
                    "up" => p.cursor = Some(p.cursor.unwrap_or(selected).saturating_sub(1)),
                    "down" => p.cursor = Some((p.cursor.unwrap_or(selected) + 1).min(last)),
                    _ => return,
                }
                w.prevent_default();
                cx.stop_propagation();
                cx.notify();
            }));
        let row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .text_size(px(13.))
            .child(
                div()
                    .min_w_0()
                    .text_color(rgb(pal.muted))
                    .child(label.clone()),
            );
        let Some(cursor) = self.cursor else {
            return row.child(field);
        };
        let mut menu = div()
            .id((ElementId::from(id), "list"))
            .role(accesskit::Role::ListBox)
            .aria_label(label)
            .track_focus(&self.focus)
            .occlude()
            .w(px(208.))
            .p_1()
            .border_1()
            .border_color(rgb(pal.line))
            .rounded_lg()
            .shadow_md()
            .bg(rgb(pal.panel))
            .on_mouse_down_out(cx.listener(move |v, _, w, cx| {
                if let Some(p) = picker(v) {
                    p.cursor = None;
                    // A click dismissing the menu must never submit the dialog below.
                    w.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }
            }));
        for (i, option) in options.into_iter().enumerate() {
            let choose = choose.clone();
            let item = div()
                .id((id, i))
                .role(accesskit::Role::ListBoxOption)
                .aria_label(option.clone())
                .aria_selected(i == selected)
                .flex()
                .items_center()
                .justify_between()
                .min_h(px(30.))
                .px_2()
                .rounded_md()
                .cursor_pointer()
                .when(i == cursor.min(last), |b| {
                    b.aria_active_descendant()
                        .bg(rgb(pal.selection()))
                        .text_color(rgb(pal.accent()))
                })
                .hover(move |b| b.bg(rgb(pal.hover())))
                .child(div().min_w_0().child(option))
                .when(i == selected, |b| b.child(icon(Icon::Check, pal.accent())))
                .on_click(cx.listener(move |v, _, w, cx| {
                    if let Some(p) = picker(v)
                        && p.cursor.take().is_some()
                    {
                        choose(v, i, w, cx);
                        cx.notify();
                    }
                }));
            #[cfg(feature = "screenshots")]
            let item = tracked(item, format!("{id}-{i}"));
            menu = menu.child(item);
        }
        // Paint above the scrollable card without moving the password field.
        row.child(
            field.child(deferred(
                anchored()
                    .offset(point(px(0.), px(4.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(menu),
            )),
        )
    }
}
