//! Editor chrome only. The map keeps its real viewport and the same editor
//! entity stays mounted, including its undo stack, child inputs and terminal.
use super::*;
use library_tools::{Hint, Icon, icon};
use std::time::{Duration, Instant};

const FADE: Duration = Duration::from_millis(100);
const SLIDE: Duration = Duration::from_millis(120);

fn hide_frame(elapsed: Duration) -> (f32, f32) {
    let fraction = |total: Duration| (1. - elapsed.as_secs_f32() / total.as_secs_f32()).max(0.);
    (-8. * (1. - fraction(SLIDE).powi(2)), fraction(FADE))
}

#[derive(Default)]
pub(super) struct State {
    pub active: bool,
    revealed: bool,
    hide: Option<Task<()>>,
    hiding: Option<Instant>,
    #[cfg(feature = "screenshots")]
    pub sample: Option<Duration>,
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub(crate) enum Chrome {
    #[default]
    Normal,
    Hidden,
    Floating(f32),
    Hiding {
        top: f32,
        offset: f32,
        opacity: f32,
    },
}

impl Chrome {
    pub fn active(self) -> bool {
        self != Self::Normal
    }
    pub fn top(self) -> f32 {
        match self {
            Self::Floating(top) | Self::Hiding { top, .. } => top,
            _ => 0.,
        }
    }

    fn header(self) -> Option<(f32, f32)> {
        match self {
            Self::Floating(_) => Some((0., 1.)),
            Self::Hiding {
                offset, opacity, ..
            } => Some((offset, opacity)),
            _ => None,
        }
    }

    // Only build the toolbar when it can be seen. In focus mode it paints
    // above the document, without displacing text or changing canvas bounds.
    pub fn overlay(self, make: impl FnOnce() -> AnyElement) -> Option<Div> {
        let (offset, opacity) = self.header()?;
        Some(
            div()
                .absolute()
                .top(px(self.top() + offset))
                .opacity(opacity)
                .left_0()
                .right_0()
                .occlude()
                .shadow_sm()
                .child(make()),
        )
    }
}

impl MapView {
    pub(super) fn focus_chrome(&self, w: &Window, cx: &App) -> Chrome {
        if !self.focus_mode.active {
            return Chrome::Normal;
        }
        let title = self
            .editors
            .current
            .as_ref()
            .is_some_and(|ed| ed.read(cx).title.read(cx).focus_handle(cx).is_focused(w));
        let visible = self
            .editors
            .current
            .as_ref()
            .and_then(|ed| ed.read(cx).pinned_tools(cx))
            .unwrap_or(self.focus_mode.revealed);
        if visible
            || self.tab_focus.is_focused(w)
            || title
            || self.explorer.picker.is_some()
            || self.links_panel
        {
            return Chrome::Floating(self.tab_height() + 58.);
        }
        let elapsed = self
            .focus_mode
            .hiding
            .map(|at| at.elapsed())
            .filter(|_| w.is_visible());
        #[cfg(feature = "screenshots")]
        let elapsed = self.focus_mode.sample.or(elapsed);
        if let Some(elapsed) = elapsed.filter(|d| *d < FADE)
            && !self.reduced_motion(cx)
        {
            // Drop both hit targets as soon as the surface is transparent.
            let (offset, opacity) = hide_frame(elapsed);
            return Chrome::Hiding {
                top: self.tab_height() + 58.,
                offset,
                opacity,
            };
        }
        Chrome::Hidden
    }

    pub(super) fn toggle_focus_mode(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.editors.current else {
            return;
        };
        let ed = editor.read(cx);
        if ed.title.read(cx).composing() {
            return;
        }
        // Do not blur a CSV cell, a credential field or the Python prompt.
        if self.tab_focus.is_focused(w)
            || self.explorer.tree_cursor.is_some()
            || ed.title.read(cx).focus_handle(cx).is_focused(w)
            || self.focus.is_focused(w)
        {
            self.explorer.tree_cursor = None;
            let surface = ed.expanded_board().unwrap_or_else(|| editor.clone());
            surface.read(cx).focus.clone().focus(w, cx);
        }
        self.links_panel = false;
        self.idea.dismiss_picker();
        self.focus_mode = State {
            active: !self.focus_mode.active,
            hiding: Some(Instant::now()),
            ..Default::default()
        };
        cx.notify();
    }

    // Called after the shell's modal guards, before a code block can consume
    // Escape as an editing command or clear the user's text selection.
    pub(super) fn focus_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        if !matches!(k.key.as_str(), "escape" | "f8")
            || k.modifiers != Modifiers::default()
            || self.explorer.picker.is_some()
            || self.explorer.transfer.active()
            || self.explorer.pane.drag.is_some()
            || self.explorer.selection.choosing
            || self.explorer.press.is_some()
            || self.explorer.resizing.is_some()
        {
            return false;
        }
        let Some(ed) = self.editors.current.as_ref().map(|ed| ed.read(cx)) else {
            return false;
        };
        if k.key == "escape" {
            if e.is_held {
                return true;
            }
            if !self.focus_mode.active
                || self.links_panel
                || self.tab_focus.is_focused(w)
                || self.explorer.tree_cursor.is_some()
                || !ed.focus.is_focused(w)
                || ed.local_escape(cx)
            {
                return false;
            }
        }
        if !e.is_held && !ed.composing_text(cx) {
            self.toggle_focus_mode(w, cx);
        }
        true
    }

    pub(super) fn focus_button(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.focus_mode.active;
        let label = if on {
            "Вернуть панели   F8"
        } else {
            "Режим сосредоточения   F8"
        };
        let button = session_panel::control("focus-mode", p, on)
            .flex_shrink_0()
            .w(px(32.))
            .px_0()
            .tooltip(move |_, cx| cx.new(move |_| Hint(label, p)).into())
            .on_click(cx.listener(|v, _, w, cx| v.toggle_focus_mode(w, cx)))
            .child(icon(Icon::Fit, if on { p.highlight } else { p.muted }));
        #[cfg(feature = "screenshots")]
        let button = crate::library_checks::watch_filter(button.relative(), "focus-mode");
        button
    }

    pub(super) fn tabs_row(&self, w: &Window, pal: Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .h(px(self.tab_height()))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(pal.divider()))
            .bg(rgb(pal.navigation()))
            .text_size(px(13.))
            .child(self.tab_strip(w, pal, cx))
            .when(self.editors.current.is_some(), |row| {
                row.pr_2().child(self.focus_button(pal, cx))
            })
    }

    pub(super) fn focus_surface(
        &self,
        canvas: AnyElement,
        w: &Window,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let editor = self.editors.current.as_ref().unwrap();
        let owner = cx.weak_entity();
        let hiding = matches!(editor.read(cx).chrome, Chrome::Hiding { .. });
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .bg(rgb(p.bg))
            .child(canvas)
            .when_some(
                editor.read(cx).chrome.header(),
                |root, (offset, opacity)| {
                    root.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(offset))
                            .opacity(opacity)
                            .occlude()
                            .flex()
                            .flex_col()
                            .when(self.tab_height() > 0., |r| r.child(self.tabs_row(w, p, cx)))
                            .child(self.editor_header(editor, p, cx)),
                    )
                },
            )
            .when(self.links_panel, |root| {
                root.child(self.editor_links(p, cx))
            })
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |_, _, w, _| {
                        // focus_chrome is also used for hit testing outside paint,
                        // where GPUI has no current view to schedule a frame for.
                        if hiding && w.is_visible() {
                            w.request_animation_frame();
                        }
                        // Capture also covers children which occlude the document.
                        let mut last = w.mouse_position();
                        w.on_mouse_event::<MouseMoveEvent>(move |event, phase, w, cx| {
                            if phase != DispatchPhase::Capture || last == event.position {
                                return;
                            }
                            last = event.position;
                            let _ = owner.update(cx, |v, cx| {
                                if event.pressed_button.is_none()
                                    && !v.access.menu
                                    && !v.search.open
                                    && !v.io.blocked()
                                    && !v.archive.open
                                    && !v.quick.showing()
                                {
                                    v.focus_hover(f32::from(event.position.y), w, cx);
                                }
                            });
                        });
                    },
                )
                .absolute()
                .size(px(1.)),
            )
    }

    pub(super) fn focus_hover(&mut self, y: f32, w: &Window, cx: &mut Context<Self>) {
        if !self.focus_mode.active {
            return;
        }
        let top = self.focus_chrome(w, cx);
        let mode = &mut self.focus_mode;
        if y <= 9. || (top != Chrome::Hidden && y <= top.top() + 46.) {
            mode.hide = None;
            mode.hiding = None;
            if !mode.revealed {
                mode.revealed = true;
                cx.notify();
            }
        } else if mode.revealed && mode.hide.is_none() {
            mode.hide = Some(cx.spawn(async move |owner, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(280))
                    .await;
                let _ = owner.update(cx, |v, cx| {
                    v.focus_mode.hide = None;
                    v.focus_mode.revealed = false;
                    v.focus_mode.hiding = Some(Instant::now());
                    cx.notify();
                });
            }));
        }
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn hiding_moves_eight_pixels_and_stops_intercepting_at_zero_opacity() {
    assert_eq!(hide_frame(Duration::ZERO), (0., 1.));
    let (shift, alpha) = hide_frame(Duration::from_millis(60));
    assert_eq!(shift, -6.);
    assert!((alpha - 0.4).abs() < 1e-6);
    assert_eq!(hide_frame(FADE).1, 0.);
    assert_eq!(hide_frame(SLIDE), (-8., 0.));
    assert_eq!(hide_frame(Duration::from_secs(3)), (-8., 0.));
    assert_eq!(Chrome::Hidden.header(), None);
}
