use super::*;
use crate::{
    library_tools::{Hint, Icon, icon},
    session_panel::control,
};

struct MicSource(String, Palette);
impl Render for MicSource {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .p_2()
            .rounded_md()
            .bg(rgb(self.1.panel))
            .text_size(px(12.))
            .text_color(rgb(self.1.text))
            .child(self.0.clone())
    }
}
fn watch<T: ParentElement>(element: T, _id: &'static str) -> T {
    #[cfg(feature = "screenshots")]
    return library_checks::watch_filter(element, _id);
    #[cfg(not(feature = "screenshots"))]
    element
}

fn primary(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .cursor_pointer()
        .gap_1()
        .px(px(8.))
        .h(px(30.))
        .items_center()
        .justify_center()
        .rounded_md()
}
const ADD: f32 = 126.;
const HEIGHT: f32 = 30.;

fn add_position(point: Pos, r: f32, view: Pos) -> Pos {
    let above = point.y - r - HEIGHT - 8.;
    let y = if above >= 6. {
        above
    } else {
        point.y + r + 24.
    };
    p(
        (point.x - ADD * 0.5).clamp(6., (view.x - ADD - 6.).max(6.)),
        y.clamp(6., (view.y - HEIGHT - 6.).max(6.)),
    )
}

fn place(view: Pos, node: Option<(Pos, f32)>) -> (Pos, Pos) {
    let size = p(
        (view.x - 20.).clamp(120., 424.),
        (view.y - 20.).clamp(104., 230.),
    );
    let center = (view - size) * 0.5;
    let desired = if let Some((point, r)) = node {
        let gap = r + 16.;
        let x = if point.x + gap + size.x <= view.x - 10. {
            point.x + gap
        } else if point.x - gap - size.x >= 10. {
            point.x - gap - size.x
        } else {
            center.x
        };
        p(x, point.y - size.y * 0.5)
    } else {
        center
    };
    let inset = p(10., 10.);
    (
        desired.max(inset).min((view - size - inset).max(inset)),
        size,
    )
}

fn panel(pal: Palette) -> Div {
    div()
        .absolute()
        .occlude()
        .flex()
        .flex_col()
        .cursor_default()
        .rounded(px(11.))
        .border_1()
        .border_color(rgb(pal.line))
        .bg(rgb(pal.panel))
        .text_size(px(13.))
        .text_color(rgb(pal.text))
        .shadow_lg()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
}

impl MapView {
    fn quick_at(&self, i: usize) -> Option<(Pos, f32)> {
        let scene = self.scene();
        let node = scene.nodes.get(i)?;
        if node.locked || !self.io.store.as_ref()?.can_add_quick_entry(&node.id) {
            return None;
        }
        Some((
            scene.camera.screen(node.pos),
            scene.radius(node) * scene.camera.zoom,
        ))
    }
    fn quick_bounds(&self, view: Pos) -> Pos {
        view - p(0., self.note_dock.map_or(0., |dock| dock.clearance))
    }
    // Preserve hover in the small gap between a node and its floating action.
    pub(in crate::quick) fn bridge(&self, i: usize, at: Pos, view: Pos) -> bool {
        let Some((node, r)) = self.quick_at(i) else {
            return false;
        };
        let top = add_position(node + view * 0.5, r, self.quick_bounds(view)) - view * 0.5;
        let y = if top.y > node.y {
            (node.y + r * 0.45, top.y + HEIGHT)
        } else {
            (top.y, node.y - r * 0.45)
        };
        at.x >= top.x - 2. && at.x <= top.x + ADD + 2. && at.y >= y.0 - 3. && at.y <= y.1 + 3.
    }
    pub(crate) fn quick_bridge(&self, hover: Option<usize>, at: Pos, view: Pos) -> bool {
        self.quick.has_notes && hover.is_some_and(|i| self.bridge(i, at, view))
    }

    pub(crate) fn quick_button(
        &self,
        view: Pos,
        only_note: Option<usize>,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.quick.has_notes
            || self.quick.showing()
            || !self.can_connect()
            || self.tools.is_some()
            || self.space
            || self.hand
            || self.grid_drag.is_some()
            || self.draft.is_some()
            || self.scene().active()
            || self.drawing.open
            || self.explorer.pane.drag.is_some()
            || self.explorer.routes.open()
            || self.connect.is_some()
            || self.selected_grid.is_some()
            || self.explorer.press.is_some()
            || self.search.open
            || self.tasks.open
            || self.access.menu
            || self.archive.open
            || self.assignment.is_some()
            || self.note_style.is_some()
            || self.metrics.open()
            || self.explorer.naming.is_some()
            || self.explorer.resizing.is_some()
            || self.explorer.picker.is_some()
            || self.stage_popup.is_some()
        {
            return None;
        }
        let i = self.label_hits.borrow().hover.or(only_note)?;
        let (at, r) = self.quick_at(i)?;
        if at.x.abs() > view.x * 0.5 + r || at.y.abs() > view.y * 0.5 + r {
            return None;
        }
        let top = add_position(at + view * 0.5, r, self.quick_bounds(view));
        let id = self.scene().nodes[i].id.clone();
        let pending = self.quick.drafts.iter().any(|d| d.id == id);
        let record = id.clone();
        let b = primary("quick-add")
            .relative()
            .w(px(90.))
            .h(px(HEIGHT))
            .rounded(px(16.))
            .shadow_md()
            .bg(rgb(pal.text))
            .text_color(rgb(pal.bg))
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .hover(move |d| d.bg(rgb(pal.highlight)))
            .child(icon(if pending { Icon::Pen } else { Icon::Plus }, pal.bg))
            .child(crate::tr(if pending {
                "Дописать"
            } else {
                "Запись"
            }))
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |v, _, w, cx| v.start_quick(id.clone(), w, cx)));
        let mic = primary("quick-talk")
            .relative()
            .px_0()
            .w(px(30.))
            .rounded_full()
            .bg(rgb(pal.panel))
            .border_1()
            .border_color(rgb(pal.line))
            .shadow_md()
            .hover(move |d| d.border_color(rgb(pal.muted)))
            .child(voice_ui::microphone(pal.text))
            .tooltip(move |_, cx| cx.new(move |_| Hint("Диктовать", pal)).into())
            .on_click(cx.listener(move |v, _, w, cx| {
                v.start_quick(record.clone(), w, cx);
                if v.quick.active.as_ref().is_some_and(|a| a.id == record) {
                    v.begin_speech(w, cx);
                }
            }));
        Some(
            div()
                .absolute()
                .occlude()
                .left(px(top.x))
                .top(px(top.y))
                .flex()
                .gap(px(6.))
                .w(px(ADD))
                .h(px(HEIGHT))
                .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                .child(watch(b, "quick-add"))
                .child(watch(mic, "quick-talk"))
                .into_any_element(),
        )
    }

    pub(super) fn capture_rect(&self, w: &Window) -> (Pos, Pos) {
        let size = self.extent(w);
        let center = self.center(w);
        let anchor = self.quick.active.as_ref().and_then(|a| {
            if a.in_editor {
                return None;
            }
            let (page, i) = self.quick_target(&a.id)?;
            if self.listing() || self.show_tiles() || self.preview.is_some() || page != self.idx {
                return None;
            }
            let (node, r) = self.quick_at(i)?;
            Some((node + size * 0.5, r))
        });
        let (at, span) = place(size, anchor);
        (center - size * 0.5 + at, span)
    }

    fn speech_strip(&self, a: &Capture, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        use crate::speech_ui::Phase;
        let strip = div()
            .flex()
            .flex_shrink_0()
            .w_full()
            .h(px(a.speech_space() - 8.))
            .items_center()
            .gap_1()
            .text_size(px(12.));
        let Some(s) = &a.speech else {
            return strip
                .text_color(rgb(pal.muted))
                .child(crate::tr(a.speech_error.unwrap_or_default()))
                .into_any_element();
        };
        let job = &s.job;
        let listen = job.phase == Phase::Listening;
        let backup = matches!(job.phase, Phase::Offer { alternate: true });
        let label = if listen && !s.partial.is_empty() {
            s.partial.to_string()
        } else {
            job.label()
        };
        let mut strip = strip
            .children(job.indicator(pal))
            .when(listen, |d| {
                let mut meter = div().flex().items_center().gap(px(2.)).px_1();
                let level = job.level.div_ceil(10);
                for i in 0..10 {
                    meter = meter.child(
                        div()
                            .rounded_sm()
                            .w(px(2.))
                            .h(px(6. + (i % 4) as f32 * 2.))
                            .bg(rgb(if i < level { pal.text } else { pal.line })),
                    );
                }
                let name = job.source.clone();
                d.child(
                    div()
                        .id("live-level")
                        .child(meter)
                        .tooltip(move |_, cx| cx.new(|_| MicSource(name.clone(), pal)).into()),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(!backup, |d| d.truncate())
                    .when(backup, |d| d.line_height(px(16.)))
                    .when(listen, |d| d.text_ellipsis_start())
                    .child(label),
            );
        if let Phase::Offer { alternate } = job.phase {
            strip = strip.child(watch(
                crate::session_panel::filled_action("speech-confirm", pal)
                    .relative()
                    .child(crate::tr("Скачать"))
                    .on_click(cx.listener(move |v, e: &ClickEvent, _, cx| {
                        if let Some(s) = v.quick.active.as_mut().and_then(|a| a.speech.as_mut()) {
                            s.job.confirm(alternate, e.click_count());
                            cx.notify();
                        }
                    })),
                "speech-confirm",
            ));
        }
        if listen {
            strip = strip.child(watch(
                crate::session_panel::filled_action("speech-stop", pal)
                    .relative()
                    .gap_1()
                    .child(div().size(px(8.)).rounded(px(1.5)).bg(rgb(pal.text)))
                    .child(crate::tr("Стоп"))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.finish_speech(false, cx);
                    })),
                "speech-stop",
            ));
        }
        strip
            .child(watch(
                control("speech-cancel", pal, false)
                    .relative()
                    .child(crate::tr("Отмена"))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.cancel_speech(cx);
                    })),
                "speech-cancel",
            ))
            .into_any_element()
    }

    fn capture_panel(
        &self,
        a: &Capture,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (at, size) = self.capture_rect(w);
        let field = a.input.clone();
        let discard = control("quick-discard", pal, false)
            .relative()
            .w(px(30.))
            .px_0()
            .tooltip(move |_, cx| cx.new(move |_| Hint("Удалить черновик", pal)).into())
            .child(icon(Icon::Trash, pal.muted))
            .on_click(cx.listener(|v, _, w, cx| v.hide_quick(true, w, cx)));
        let hint = a.error.or_else(|| {
            a.speech.as_ref().filter(|s| s.hold).map(|s| {
                if s.job.phase == crate::speech_ui::Phase::Finishing {
                    "Завершаем фразу…"
                } else {
                    "Сначала нажмите «Стоп»"
                }
            })
        });
        let minimize = control("quick-hide", pal, false)
            .relative()
            .text_color(rgb(pal.muted))
            .tooltip(move |_, cx| cx.new(move |_| Hint("Закрыть · Esc", pal)).into())
            .child(crate::tr(if a.ready && !a.private {
                "Свернуть"
            } else {
                "Закрыть"
            }))
            .on_click(cx.listener(|v, _, w, cx| v.hide_quick(false, w, cx)));
        let save = primary("quick-save")
            .relative()
            .gap_1()
            .bg(rgb(pal.text))
            .text_color(rgb(pal.bg))
            .hover(move |b| b.bg(rgb(pal.highlight)))
            .font_weight(FontWeight::SEMIBOLD)
            .when(!a.ready && !a.recording(), |b| {
                b.opacity(0.44).cursor_default()
            })
            .child(icon(Icon::Check, pal.bg))
            .child(crate::tr("Сохранить"))
            .on_click(cx.listener(|v, _, w, cx| v.save_quick(w, cx)));
        let b = panel(pal)
            .left(px(at.x))
            .top(px(at.y))
            .w(px(size.x))
            .h(px(size.y))
            .p(px(9.))
            .gap(px(8.))
            .when(a.private && size.y >= 148., |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(pal.muted))
                        .child(crate::tr("При блокировке несохранённый текст исчезнет")),
                )
            })
            .when(!a.private && !a.recording(), |d| {
                d.on_mouse_down_out(cx.listener(|v, _, w, cx| v.hide_quick(false, w, cx)))
            })
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .p(px(8.))
                    .rounded(px(6.))
                    .bg(rgb(pal.bg))
                    .border_1()
                    .border_color(rgb(pal.muted))
                    .overflow_hidden()
                    .child(field),
            )
            .when(a.speech_space() > 0., |b| {
                b.child(self.speech_strip(a, pal, cx))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .w_full()
                    .flex_shrink_0()
                    .when(a.speech.is_none(), |d| {
                        d.child(watch(
                            control("speech-start", pal, false)
                                .relative()
                                .px_0()
                                .w(px(30.))
                                .child(voice_ui::microphone(pal.text))
                                .tooltip(move |_, cx| {
                                    cx.new(move |_| Hint("Диктовать", pal)).into()
                                })
                                .on_click(cx.listener(|v, _, w, cx| v.begin_speech(w, cx))),
                            "speech-start",
                        ))
                    })
                    .when(
                        a.ready && !a.private && !a.recording() && size.x > 302.,
                        |d| d.child(watch(discard, "quick-discard")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.5))
                            .text_color(rgb(pal.muted))
                            .truncate()
                            .when_some(hint, |b, e| b.child(crate::tr(e)))
                            .when(hint.is_none() && size.x >= 352., |b| {
                                b.child(if cfg!(target_os = "macos") {
                                    "⌘ Enter"
                                } else {
                                    "Ctrl + Enter"
                                })
                            }),
                    )
                    .when(!a.recording(), |d| d.child(watch(minimize, "quick-hide")))
                    .child(watch(save, "quick-save")),
            );
        watch(b, "quick-panel").into_any_element()
    }
}

impl MapView {
    pub(crate) fn quick_overlay(
        &self,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.quick.confirm_exit {
            let count = self.quick.total()
                + usize::from(self.quick.active.as_ref().is_some_and(|a| a.ready));
            let message = if self.quick.other.is_empty() {
                "При выходе черновики пропадут. Вернитесь к ним, чтобы сохранить записи."
            } else {
                "Есть черновики в других пространствах. При выходе все несохранённые записи пропадут."
            };
            return Some(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(rgba(0x00000050))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        panel(pal)
                            .relative()
                            .p_4()
                            .gap_3()
                            .w(px(372.))
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(crate::tr_format(
                                        "Незавершённые записи · {count}",
                                        &[("count", &count.to_string())],
                                    )),
                            )
                            .child(div().text_color(rgb(pal.muted)).child(crate::tr(message)))
                            .child(
                                div()
                                    .flex()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        control("quick-quit", pal, false)
                                            .child(crate::tr("Отбросить и выйти"))
                                            .on_click(cx.listener(|v, _, w, cx| {
                                                if let Err(message) = v.quick.discard_drafts() {
                                                    v.notice = Some(message);
                                                    v.resume_quick_exit(w, cx);
                                                    return;
                                                }
                                                v.quick = Default::default();
                                                if v.request_close(w, cx) {
                                                    w.remove_window();
                                                }
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        crate::session_panel::filled_action("quick-back", pal)
                                            .child(crate::tr("Вернуться"))
                                            .on_click(cx.listener(|v, _, w, cx| {
                                                v.resume_quick_exit(w, cx)
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element(),
            );
        }
        if let Some(a) = self.quick.active.as_ref() {
            if !a.private && !a.recording() {
                return Some(self.capture_panel(a, w, pal, cx));
            }
            // No private draft may enter the public drawer. Keep background
            // navigation inert until the user finishes or discards this input.
            let backdrop = div()
                .absolute()
                .inset_0()
                .occlude()
                .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation());
            if a.discard_prompt {
                let (at, size) = self.capture_rect(w);
                let prompt = panel(pal)
                    .left(px(at.x))
                    .top(px(at.y))
                    .w(px(size.x))
                    .p_4()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::tr("Отбросить запись?")),
                    )
                    .child(div().text_color(rgb(pal.muted)).child(crate::tr(
                        "Текст из защищённой заметки не сохраняется в черновиках.",
                    )))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(watch(
                                control("entry-abandon", pal, false)
                                    .relative()
                                    .child(crate::tr("Отбросить"))
                                    .on_click(cx.listener(|v, _, w, cx| v.hide_quick(true, w, cx))),
                                "entry-abandon",
                            ))
                            .child(watch(
                                crate::session_panel::filled_action("entry-continue", pal)
                                    .relative()
                                    .child(crate::tr("Продолжить"))
                                    .on_click(
                                        cx.listener(|v, _, w, cx| v.resume_secret_entry(w, cx)),
                                    ),
                                "entry-continue",
                            )),
                    );
                return Some(backdrop.child(prompt).into_any_element());
            }
            return Some(
                backdrop
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _, w, cx| v.hide_quick(false, w, cx)),
                    )
                    .child(self.capture_panel(a, w, pal, cx))
                    .into_any_element(),
            );
        }
        if self.quick.drafts.is_empty()
            || !self.can_connect()
            || self.tools.is_some()
            || self.access.menu
            || self.archive.open
            || self.preview.is_some()
            || self.search.open
            || self.tasks.open
            || self.explorer.picker.is_some()
            || self.explorer.naming.is_some()
            || self.explorer.routes.open()
            || self.assignment.is_some()
            || self.drawing.open
            || self.metrics.open()
            || self.note_style.is_some()
            || self.scene().active()
            || self.draft.is_some()
            || self.grid_drag.is_some()
            || self.explorer.pane.drag.is_some()
            || self.stage_popup.is_some()
        {
            return None;
        }
        let view = self.extent(w);
        let origin = self.center(w) - view * 0.5;
        let width = (view.x - 24.).clamp(128., 292.);
        let at = origin
            + p(
                (view.x / 2. - 67.).clamp(4., (view.x - 138.).max(4.)),
                if self.listing() || self.show_tiles() || view.x < 580. {
                    self.quick_bounds(view).y - 60.
                } else {
                    18.
                },
            );
        if !self.quick.menu {
            let b = control("quick-drafts", pal, false)
                .absolute()
                .occlude()
                .left(px(at.x))
                .top(px(at.y))
                .h(px(34.))
                .bg(rgb(pal.panel))
                .shadow_sm()
                .border_1()
                .border_color(rgb(pal.line))
                .child(icon(Icon::Quick, pal.outline[0]))
                .child(crate::tr_format(
                    "Черновики · {count}",
                    &[("count", &self.quick.draft_count().to_string())],
                ))
                .child(icon(Icon::Down, pal.muted))
                .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|v, _, w, cx| {
                    v.quick.menu = true;
                    v.focus.focus(w, cx);
                    cx.notify();
                }));
            return Some(watch(b, "quick-drafts").into_any_element());
        }
        let mut rows = div()
            .id("parked-entries")
            .max_h(px((view.y - 136.).clamp(44., 288.)))
            .overflow_y_scroll();
        for (i, d) in self.quick.drafts.iter().enumerate() {
            let Some((page, index)) = self.quick_target(&d.id) else {
                continue;
            };
            let node = &self.maps[page].scene.nodes[index];
            let title = if node.title.is_empty() {
                crate::tr_owned("Без названия")
            } else {
                node.title.clone()
            };
            let id = d.id.clone();
            let row = control(("quick-resume", i), pal, false)
                .relative()
                .h(px(38.))
                .justify_start()
                .child(icon(Icon::Quick, pal.outline[0]))
                .child(div().flex_1().min_w_0().truncate().child(title))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(pal.muted))
                        .child(crate::tr("Продолжить")),
                )
                .on_click(cx.listener(move |v, _, w, cx| {
                    if v.idx != page {
                        v.explorer.list = false;
                        v.navigate_in(page, None, page > FOLDERS);
                        v.rebuild_path();
                    }
                    if !v.listing() && !v.show_tiles() {
                        if let Some((at, _)) = v.quick_at(index) {
                            let half = v.extent(w) * 0.5;
                            if at.x.abs() > half.x - 40. || at.y.abs() > half.y - 40. {
                                v.scene_mut().camera.center = v.scene().nodes[index].pos;
                            }
                        }
                    }
                    v.start_quick(id.clone(), w, cx)
                }));
            rows = rows.child(if i == 0 {
                watch(row, "quick-resume")
            } else {
                row
            });
        }
        let menu = panel(pal)
            .w(px(width))
            .left(px(origin.x + (view.x - width) * 0.5))
            .map(|b| {
                if at.y - origin.y < 60. {
                    b.top(px(at.y))
                } else {
                    b.bottom(w.viewport_size().height - px(at.y + 34.))
                }
            })
            .on_mouse_down_out(cx.listener(|v, _, _, cx| {
                v.quick.menu = false;
                cx.notify();
            }))
            .p(px(6.))
            .child(
                div()
                    .flex()
                    .px_2()
                    .items_center()
                    .h(px(31.))
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::tr("Черновики")),
                    )
                    .child(control("quick-menu-hide", pal, false).child("×").on_click(
                        cx.listener(|v, _, _, cx| {
                            v.quick.menu = false;
                            cx.notify();
                        }),
                    )),
            )
            .child(rows)
            .child(
                div()
                    .text_color(rgb(pal.muted))
                    .text_size(px(11.5))
                    .p_2()
                    .child(crate::tr("Хранятся до блокировки или выхода")),
            );
        Some(menu.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{ADD, HEIGHT, add_position, p, place};
    #[test]
    fn quick_overlay_keeps_map_controls_reachable_at_each_edge() {
        for view in [p(300., 160.), p(460., 310.), p(1120., 720.)] {
            for x in [0., view.x * 0.5, view.x] {
                for y in [0., view.y * 0.5, view.y] {
                    let pt = p(x, y);
                    let a = add_position(pt, 31., view);
                    assert!(
                        a.x >= 0. && a.y >= 0. && a.x + ADD <= view.x && a.y + HEIGHT <= view.y
                    );
                    let (at, size) = place(view, Some((pt, 31.)));
                    assert!(
                        at.x >= 0.
                            && at.y >= 0.
                            && at.x + size.x <= view.x
                            && at.y + size.y <= view.y
                    );
                }
            }
        }
    }
}
