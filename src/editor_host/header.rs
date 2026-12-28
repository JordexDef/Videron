//! One header for text, quick, canvas and data notes. Keep actions in
//! the same order at every width, including when a note is unlocked.
use super::*;
use crate::{
    ai_ui::AiButton,
    library_tools::{Hint, Icon, icon, tracked},
    session_panel::control,
};

#[derive(Clone, Copy)]
struct HeaderFit {
    wide: bool,
    labels: bool,
    ai: AiButton,
}

impl HeaderFit {
    fn new(width: f32, private: bool, tasks: bool, returning: bool, failed: bool) -> Self {
        // A wide header with history takes about 825 px before the title.
        // Reserve the unlocked status and the longer Lock action together.
        let available = width
            - if private { 152. } else { 0. }
            - if tasks { 132. } else { 0. }
            - if failed { 72. } else { 0. };
        let wide_space = available - if returning { 72. } else { 0. };
        let wide = wide_space >= 880.;
        Self {
            wide,
            labels: available >= 580.,
            ai: if wide_space >= 950. {
                AiButton::Note
            } else if wide {
                AiButton::Short
            } else {
                AiButton::Icon
            },
        }
    }
}

fn button(
    id: &'static str,
    text: &'static str,
    p: Palette,
    active: bool,
) -> crate::session_panel::Control {
    tracked(control(id, p, active), id)
        .role(accesskit::Role::Button)
        .aria_label(crate::tr(text))
        .flex_shrink_0()
        .tooltip(move |_, cx| cx.new(move |_| Hint(text, p)).into())
}

fn compact(button: crate::session_panel::Control) -> crate::session_panel::Control {
    button.w(px(30.)).px_0().gap_0()
}

fn unlocked(p: Palette) -> Div {
    let status = div()
        .text_size(px(11.))
        .line_height(px(14.))
        .text_color(rgb(p.muted))
        .child(crate::tr("Разблокирована"));
    #[cfg(feature = "screenshots")]
    let status = crate::library_checks::watch_filter(status.relative(), "ed-unlocked");
    status
}

// Only renders in the editor, independently of the server receipt in the sidebar.
fn save_stroke(ms: f32) -> [(f32, f32); 3] {
    let fraction = (ms / 220.).clamp(0., 1.);
    let down = (fraction * 3.).min(1.);
    let up = ((fraction * 3. - 1.) * 0.5).max(0.);
    let turn = (2. + down * 4., 8. + down * 4.);
    [(2., 8.), turn, (turn.0 + up * 8., turn.1 - up * 8.)]
}

fn saved_icon(at: Option<std::time::Instant>, color: u32) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, w, cx| {
            let ms = at
                .filter(|_| w.is_visible() && !crate::display::reduced_motion(cx))
                .map_or(220., |t| t.elapsed().as_secs_f32() * 1000.);
            if ms < 220. {
                w.request_animation_frame();
            }
            if ms > 0. {
                let mut path = gpui::PathBuilder::stroke(px(1.7));
                path.add_polygon(
                    &save_stroke(ms).map(|(x, y)| bounds.origin + point(px(x), px(y))),
                    false,
                );
                if let Ok(path) = path.build() {
                    w.paint_path(path, rgb(color));
                }
            }
        },
    )
    .size(px(16.))
    .flex_shrink_0()
}

impl MapView {
    fn header_save(
        &self,
        fit: HeaderFit,
        words: Option<SharedString>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> crate::session_panel::Control {
        use crate::autosave::Feedback;
        let state = self.io.auto.feedback();
        let label = state.label();
        let action = if state == Feedback::Queued {
            "Сохранить сейчас"
        } else {
            label
        };
        let save = button("ed-save", action, p, false)
            .when(state == Feedback::Failed, |d| d.text_color(rgb(p.danger())))
            .on_click(cx.listener(|v, _, w, cx| v.act(Action::SaveFile, w, cx)));
        // History already uses a clock in compact headers. Keep the same
        // save glyph through the quiet period, marked with a small dot.
        let pending = || {
            div()
                .relative()
                .size(px(16.))
                .flex_shrink_0()
                .child(tab_icon::icon("phosphor/floppy-disk", p.muted, 16.))
                .child(
                    div()
                        .absolute()
                        .right(px(-1.))
                        .top(px(-1.))
                        .size(px(7.))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(p.bg))
                        .bg(rgb(p.outline[1])),
                )
                .into_any_element()
        };
        let icon = match state {
            Feedback::Idle => tab_icon::icon("phosphor/floppy-disk", p.muted, 16.),
            Feedback::Queued => pending(),
            Feedback::Writing => crate::activity::inline("ed-save-progress", p)
                .after(150)
                .pending(pending())
                .into_any_element(),
            Feedback::Saved => saved_icon(self.io.auto.published_at(), p.muted).into_any_element(),
            Feedback::Failed => tab_icon::icon("phosphor/floppy-disk", p.danger(), 16.),
        };
        if !fit.labels {
            return compact(save).child(icon);
        }
        // Keep the title and nearby controls still as the status changes.
        let caption = div()
            .flex()
            .min_w(px(94.))
            .justify_center()
            .items_center()
            .gap(px(4.))
            .child(icon)
            .child(crate::tr(label));
        save.child(caption).when_some(words, |button, words| {
            button.flex_col().gap_0().h(px(42.)).child(
                div()
                    .id("ed-word-count")
                    .text_size(px(11.))
                    .line_height(px(14.))
                    .text_color(rgb(p.muted))
                    .child(words),
            )
        })
    }

    pub(crate) fn editor_header(
        &self,
        ed: &Entity<Editor>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let e = ed.read(cx);
        let note_id = e.id.clone();
        let [total, done, cancelled] = e.header_tasks(e.width);
        let progress = total + cancelled >= 2;
        let private = e.private;
        let fit = HeaderFit::new(
            e.width,
            private,
            progress,
            self.returning_search(),
            self.io.auto.feedback() == crate::autosave::Feedback::Failed,
        );
        let data_editor = e.data.is_some();
        let expanded = e.expanded_board().is_some()
            && !matches!(self.editors.drawing, Some(drawing::View::Canvas));
        let words = (self.editors.drawing.is_none()
            && fit.wide
            && !data_editor
            && !e.is_canvas()
            && !e.is_quick()
            && !expanded)
            .then(|| e.word_label(self.library.language.locale()));
        let back = if expanded {
            "←   К заметке"
        } else if self.from_tasks() {
            "←   К задачам"
        } else if self.listing() {
            "←   К списку"
        } else {
            "←   К карте"
        };
        let protection = if private {
            "Заблокировать"
        } else {
            "Защитить"
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(px(58.))
            .px(px(if fit.wide { 16. } else { 8. }))
            .gap(px(if fit.wide { 8. } else { 2. }))
            .bg(rgb(p.bg))
            .text_color(rgb(p.muted))
            .border_b_1()
            .border_color(rgb(p.divider()))
            .text_size(px(13.))
            .child(
                button("ed-back", back, p, false)
                    .when(!fit.wide, compact)
                    .child(crate::tr(if fit.wide { back } else { "←" }))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        if expanded {
                            v.back_to_note(w, cx)
                        } else {
                            v.act(Action::Close, w, cx)
                        }
                    })),
            )
            .child(div().w(px(1.)).h(px(16.)).bg(rgb(p.divider())))
            .child({
                let field = div()
                    .min_w_0()
                    .flex_1()
                    .overflow_hidden()
                    .child(e.title.clone());
                #[cfg(feature = "screenshots")]
                let field = crate::library_checks::watch_filter(field.relative(), "ed-title");
                field
            })
            .when(progress, |d| {
                d.child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .w(px(52.))
                                .h(px(3.))
                                .rounded_md()
                                .bg(rgb(p.line))
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_md()
                                        .bg(rgb(p.outline[2]))
                                        .w(px(52. * done as f32 / total.max(1) as f32)),
                                ),
                        )
                        .child(format!("{done} / {total}"))
                        .when(cancelled > 0, |d| d.child(format!("× {cancelled}"))),
                )
            })
            .when_some(self.editors.drawing.as_ref(), |d, view| {
                let label = if matches!(view, drawing::View::Source) {
                    "Рисунок"
                } else {
                    "Исходный текст"
                };
                d.child(
                    button("drawing-source", label, p, false)
                        .when(fit.labels, |b| b.child(crate::tr(label)))
                        .when(!fit.labels, |b| {
                            compact(b).child(if matches!(view, drawing::View::Source) {
                                "▧"
                            } else {
                                "</>"
                            })
                        })
                        .on_click(cx.listener(|v, _, w, cx| v.toggle_drawing_source(w, cx))),
                )
            })
            .child(self.header_save(fit, words, p, cx))
            .child(self.ai_button(note_id, fit.ai, p, cx))
            .when(private, |d| {
                d.child(
                    button("ed-password", "Пароль…", p, false)
                        .when(!fit.labels, |b| b.px_1())
                        .flex_col()
                        .gap_0()
                        .h(px(42.))
                        .child(crate::tr("Пароль…"))
                        .child(unlocked(p))
                        .on_click(cx.listener(|v, _, w, cx| v.act(Action::ProtectNote, w, cx))),
                )
            })
            .child(
                button("ed-lock", protection, p, false)
                    .when(fit.labels, |b| b.child(crate::tr(protection)))
                    .when(!fit.labels, |b| {
                        compact(b).child(tab_icon::icon(
                            if private {
                                "phosphor/lock-key"
                            } else {
                                "lucide/shield-check"
                            },
                            p.muted,
                            16.,
                        ))
                    })
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.act(
                            if private {
                                Action::LockNote
                            } else {
                                Action::ProtectNote
                            },
                            w,
                            cx,
                        )
                    })),
            )
            .when(self.archive.source.is_some(), |d| {
                d.child(
                    button("ed-history", "История", p, self.archive.open)
                        .when(fit.labels, |b| b.child(crate::tr("История")))
                        .when(!fit.labels, |b| {
                            compact(b).child(tab_icon::icon("lucide/clock-3", p.muted, 16.))
                        })
                        .on_click(cx.listener(|v, _, w, cx| v.act(Action::Versions, w, cx))),
                )
            })
            .child(
                button("ed-links", "Папка и связи", p, self.links_panel)
                    .when(fit.wide, |b| b.child(crate::tr("Папка и связи")))
                    .when(!fit.wide, |b| {
                        compact(b).child(icon(
                            Icon::Link,
                            if self.links_panel {
                                p.accent()
                            } else {
                                p.muted
                            },
                        ))
                    })
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.set_details(!v.links_panel);
                        cx.notify();
                    })),
            )
            .when(!data_editor, |bar| {
                bar.child(self.editor_search_button(p, fit.wide, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{AiButton, HeaderFit};
    #[test]
    fn save_mark_draws_the_short_leg_first_and_stops_at_220_ms() {
        assert_eq!(super::save_stroke(0.), [(2., 8.); 3]);
        assert_eq!(super::save_stroke(110.), [(2., 8.), (6., 12.), (8., 10.)]);
        assert_eq!(super::save_stroke(220.), [(2., 8.), (6., 12.), (14., 4.)]);
        assert_eq!(super::save_stroke(1000.), super::save_stroke(220.));
    }
    #[test]
    fn header_reserves_space_for_unlocked_and_error_labels() {
        let regular = |w| HeaderFit::new(w, false, false, false, false);
        assert!(regular(636.).labels && !regular(636.).wide);
        assert!(!HeaderFit::new(636., true, false, false, false).labels);
        assert!(!HeaderFit::new(885., false, true, true, false).wide);
        assert!(!HeaderFit::new(860., false, false, false, true).wide);
        assert!(regular(996.).ai == AiButton::Note);
        assert!(HeaderFit::new(1056., true, false, false, false).ai == AiButton::Short);
        assert!(HeaderFit::new(1240., true, true, false, false).ai == AiButton::Note);
        // Returning to search also needs room for the longer caption.
        assert!(HeaderFit::new(1240., true, true, true, false).ai == AiButton::Short);
        assert!(HeaderFit::new(465., true, false, true, true).ai == AiButton::Icon);
    }
}
