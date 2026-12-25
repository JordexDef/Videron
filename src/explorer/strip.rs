//! Folder and note tabs, drag targets and overflow controls.
use super::*;

impl MapView {
    pub(crate) fn tab_strip(&self, w: &Window, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let d = div()
            .flex()
            .flex_1()
            .min_w_0()
            .mx_2()
            .items_center()
            .gap_1();
        if self.idx < FOLDERS {
            return d.into_any_element();
        }
        let dragging = self.explorer.pane.moving_window();
        let slot = self.dock_slot(w);
        let d = d.when(dragging, |d| d.h(px(36.)).rounded_md().bg(rgb(pal.active)));
        if self.explorer.tabs.is_empty() {
            return d
                .when(dragging, |d| {
                    d.px_2()
                        .gap_2()
                        .overflow_hidden()
                        .text_color(rgb(pal.highlight))
                        .when(slot.is_some(), |d| {
                            d.child(icon(true, pal.highlight)).child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .child(self.maps[self.idx].title.clone()),
                            )
                        })
                        .when(slot.is_none(), |d| {
                            d.justify_center()
                                .child(div().truncate().child(crate::tr("Во вкладку")))
                        })
                })
                .into_any_element();
        }
        let reserved = if self.listing() {
            496.
        } else if self.maps[self.idx].markers.is_empty() {
            882.
        } else {
            730.
        };
        let width = (viewport(w).x - reserved + if self.compact_standalone(w) { 108. } else { 0. })
            / self.explorer.tabs.len() as f32;
        let scroll = self.explorer.tab_scroll.clone();
        let mut tabs = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_1()
            .id("folder-tabs")
            .role(accesskit::Role::TabList)
            .aria_label(crate::tr("Открытые вкладки"))
            .track_focus(&self.tab_focus)
            .overflow_x_scroll()
            .track_scroll(&self.explorer.tab_scroll)
            .on_scroll(move |e, _, cx| {
                let delta = e.delta.pixel_delta(px(32.));
                if delta.y != px(0.) {
                    let offset = scroll.offset().x + delta.y;
                    scroll.set_offset(point(offset.clamp(-scroll.max_offset().x, px(0.)), px(0.)));
                    cx.stop_propagation();
                }
            });
        for (i, tab) in self.explorer.tabs.iter().enumerate() {
            let current = self.tab_active(tab);
            let focused =
                self.tab_focus.is_focused(w) && self.explorer.focused_tab.as_ref() == Some(tab);
            let mut name = &self.explorer.tab_names[i];
            let mut concealed = self.tab_hidden(tab);
            // Build the accessible name before any private editor substitution.
            let public_name = if concealed {
                crate::tr("Зашифрованная заметка")
            } else {
                SharedString::from(name.clone())
            };
            // A leased name is a transient visual substitution. The cache,
            // accessibility name, history and tab filter keep the public label.
            let leased;
            if concealed
                && let Tab::Note(id) = tab
                && let Some(title) = self.visible_private_caption(id, cx)
            {
                leased = title.to_owned();
                name = &leased;
                concealed = false;
            }
            if current
                && self.tab_hidden(tab)
                && self.access.frozen.is_none()
                && !crate::session::pending(cx)
                && let Tab::Note(id) = tab
                && self
                    .io
                    .private
                    .as_ref()
                    .is_some_and(|n| n.id() == id.as_str())
                && let Some(ed) = self.editors.current.as_ref().map(|ed| ed.read(cx))
                && ed.private
                && ed.id == id.as_str()
                && !ed.name.trim().is_empty()
            {
                name = &ed.name;
                concealed = false;
            }
            let title = match tab {
                Tab::Folder(page) => &self.maps[FOLDERS + *page].title,
                Tab::Note(id) => {
                    let (p, n) = self.explorer.locations[id];
                    &self.maps[FOLDERS + p].scene.nodes[n].title
                }
            };
            let suffix = if concealed {
                None
            } else {
                name.strip_prefix(title).filter(|s| s.starts_with(" · "))
            };
            tabs = tabs.child(
                div()
                    .relative()
                    .when(self.explorer.pane.moving_tab() == Some(i), |d| {
                        d.opacity(0.52)
                    })
                    .when(concealed, |d| d.group(crate::protected_title::TAB_GROUP))
                    .when_some(slot, |d, s| {
                        if s == i || (i + 1 == s && s == self.explorer.tabs.len()) {
                            d.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .w(px(3.))
                                    .rounded_full()
                                    .bg(rgb(pal.highlight))
                                    .when(s == i, |l| l.left_0())
                                    .when(s != i, |l| l.right_0()),
                            )
                        } else {
                            d
                        }
                    })
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .rounded(px(8.))
                    // A change of selection must not shift adjacent hit targets.
                    .font_weight(FontWeight::MEDIUM)
                    .when(current, |d| {
                        d.bg(rgb(if self.library.profile.is_some() {
                            pal.panel
                        } else {
                            pal.active
                        }))
                        .when(!self.explorer.transfer.over(i), |d| {
                            let progress = self.transition.tab_progress();
                            d.child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .left(relative(0.1))
                                    .w(relative(0.35 + progress * 0.45))
                                    .h(px(2.))
                                    .rounded_full()
                                    .bg(rgb(pal.accent())),
                            )
                        })
                    })
                    .when(
                        self.explorer.transfer.over(i) && !self.reduced_motion(cx),
                        |d| {
                            let t = self
                                .explorer
                                .transfer
                                .progress(i, std::time::Instant::now())
                                .unwrap_or_default();
                            if t < 1. && w.is_visible() {
                                w.request_animation_frame();
                            }
                            d.child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .left_0()
                                    .h(px(2.))
                                    .bg(rgb(pal.highlight))
                                    .w(relative(t)),
                            )
                        },
                    )
                    .when(focused || self.explorer.transfer.over(i), |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(pal.highlight)),
                        )
                    })
                    .h(px(30.))
                    .child(
                        div()
                            .id(("tab", i))
                            .role(accesskit::Role::Tab)
                            .aria_label(public_name.clone())
                            .aria_selected(current)
                            .when(focused, |d| d.aria_active_descendant())
                            .on_a11y_action(
                                accesskit::Action::Click,
                                tabs::tab_action(&cx.entity(), tab, false),
                            )
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(move |v, _, w, cx| {
                                    v.close_tab_click(i, w, cx);
                                    cx.stop_propagation();
                                }),
                            )
                            .h_full()
                            .flex()
                            .items_center()
                            .gap_2()
                            .pl_2()
                            .pr_1()
                            .cursor_pointer()
                            .text_color(rgb(if current { pal.highlight } else { pal.text }))
                            .hover(move |d| d.text_color(rgb(pal.highlight)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                                    v.press_pane(Some(i), pos(e.position), w, cx);
                                }),
                            )
                            .child(self.tab_icon(tab, current, pal))
                            .child(
                                div()
                                    .max_w(px(if self.library.profile.is_some() {
                                        175.
                                    } else {
                                        (width - 61.).clamp(52., 112.)
                                    }))
                                    .truncate()
                                    .text_ellipsis_middle()
                                    .child(if concealed {
                                        crate::protected_title::tab_mask(
                                            i,
                                            if current { pal.highlight } else { pal.text },
                                            focused,
                                        )
                                    } else if suffix.is_some() {
                                        title.clone().into_any_element()
                                    } else {
                                        name.clone().into_any_element()
                                    }),
                            )
                            .when_some(suffix, |d, s| {
                                d.child(
                                    div()
                                        .max_w(px(112.))
                                        .truncate()
                                        .text_ellipsis_middle()
                                        .text_color(rgb(pal.muted))
                                        .child(s.trim_start().to_owned()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id(("tab-x", i))
                            .role(accesskit::Role::Button)
                            .aria_label(format!(
                                "{} · {}",
                                crate::tr("Закрыть вкладку"),
                                public_name
                            ))
                            .on_a11y_action(
                                accesskit::Action::Click,
                                tabs::tab_action(&cx.entity(), tab, true),
                            )
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .cursor_pointer()
                            .text_color(rgb(pal.muted))
                            .hover(move |d| d.bg(rgb(pal.line)).text_color(rgb(pal.text)))
                            .on_click(cx.listener(move |v, _, w, cx| v.close_tab_click(i, w, cx)))
                            .child("×"),
                    ),
            );
        }
        d.when(self.library.profile.is_some(), |d| {
            let arrow = |forward: bool, cx: &mut Context<Self>| {
                let enabled = self.explorer.visits.can_step(forward);
                let owner = cx.weak_entity();
                div()
                    .id(if forward {
                        "visit-forward"
                    } else {
                        "visit-back"
                    })
                    .size(px(26.))
                    .rounded_md()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(17.))
                    .text_color(rgb(pal.text))
                    .when(!enabled, |d| d.opacity(0.35))
                    .when(enabled, |d| {
                        d.role(accesskit::Role::Button)
                            .aria_label(crate::tr(if forward {
                                "Далее"
                            } else {
                                "Назад"
                            }))
                            .on_a11y_action(accesskit::Action::Click, move |_, w, cx| {
                                let _ = owner.update(cx, |v, cx| {
                                    v.act(Action::Browse(Browse::Visit(forward)), w, cx)
                                });
                            })
                            .cursor_pointer()
                            .hover(move |d| d.bg(rgb(pal.active)))
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.act(Action::Browse(Browse::Visit(forward)), w, cx)
                            }))
                    })
                    .child(if forward { "→" } else { "←" })
            };
            d.child(arrow(false, cx))
                .child(arrow(true, cx))
                .child(div().h(px(15.)).w(px(1.)).bg(rgb(pal.line)).mx_1())
        })
        .child(tabs)
        .when(self.explorer.tabs.len() > 1, |d| {
            let owner = cx.weak_entity();
            d.child(
                div()
                    .id("all-tabs")
                    .role(accesskit::Role::Button)
                    .aria_label(crate::tr("Открытые вкладки"))
                    .aria_expanded(self.explorer.picker.is_some())
                    .on_a11y_action(accesskit::Action::Click, move |_, w, cx| {
                        let _ = owner
                            .update(cx, |v, cx| v.act(Action::Browse(Browse::TabPicker), w, cx));
                    })
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1()
                    .h(px(30.))
                    .px_2()
                    .cursor_pointer()
                    .rounded_md()
                    .text_color(rgb(pal.muted))
                    .when(self.explorer.picker.is_some(), |d| {
                        d.bg(rgb(pal.active)).text_color(rgb(pal.highlight))
                    })
                    .hover(move |d| d.bg(rgb(pal.line)).text_color(rgb(pal.text)))
                    .on_click(
                        cx.listener(|v, _, w, cx| v.act(Action::Browse(Browse::TabPicker), w, cx)),
                    )
                    .child(self.explorer.tabs.len().to_string())
                    .child("⌄"),
            )
        })
        .into_any_element()
    }
}
