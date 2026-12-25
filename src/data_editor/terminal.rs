//! An explicitly started local Python session. Only the source belongs to
//! the note. Output and input drafts live no longer than the active editor.
use super::toolbar::{button, row, split};
use super::*;
use crate::library_tools::{Hint, Icon, icon};
use videron_map::{
    python_run::{self, Event, Run},
    terminal_log::{Kind, Log},
};

enum Status {
    Starting,
    Running,
    Stopping,
    Stopped,
    Exit(i32),
    Failed,
}
enum Change {
    Closed,
    Finished,
}
impl EventEmitter<Change> for Terminal {}

pub(super) struct Terminal {
    editor: FocusHandle,
    palette: Palette,
    width: f32,
    log: Log,
    // None follows the tail. A fixed absolute row survives trimming at the head.
    anchor: Option<usize>,
    rows: usize,
    field: Option<Entity<CaptionInput>>,
    run: Option<Run>,
    status: Status,
    error: Option<&'static str>,
    updates: Option<Task<()>>,
}

impl Pane {
    pub(super) fn end_python(&mut self, cx: &mut Context<Self>) {
        if let Some(term) = self.terminal.take() {
            // GPUI can keep a previously drawn entity for another frame.
            term.update(cx, |t, _| {
                t.updates = None;
                t.run = None;
                t.field = None;
                t.log.clear();
            });
            cx.notify();
        }
    }

    fn python_busy(&self, cx: &App) -> bool {
        self.terminal
            .as_ref()
            .is_some_and(|t| t.read(cx).run.is_some())
    }

    fn launch_python(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.language != "python" || !session::user_activity(cx) || self.python_busy(cx) {
            return;
        }
        self.menu = None;
        self.focus.focus(w, cx);
        if self.job.is_some() {
            self.status = Some("Дождитесь окончания обработки данных".into());
            cx.notify();
            return;
        }
        self.status = None;
        self.end_python(cx);
        let result = if self.buffer.len() > python_run::MAX_SOURCE {
            Err("Скрипт превышает 16 МиБ")
        } else {
            python_run::start(self.buffer.text())
        };
        let term =
            cx.new(|cx| Terminal::new(self.focus.clone(), self.palette, self.width, result, w, cx));
        cx.subscribe(&term, |v, sender, change, cx| {
            if v.terminal.as_ref() == Some(&sender) {
                if matches!(change, Change::Closed) {
                    v.terminal = None;
                }
                cx.notify();
            }
        })
        .detach();
        self.terminal = Some(term);
        cx.notify();
    }

    pub(super) fn terminal_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        if self.language != "python" {
            return false;
        }
        if let Some(t) = &self.terminal
            && let Some(field) = &t.read(cx).field
            && field.read(cx).focus_handle(cx).is_focused(w)
        {
            if field.read(cx).composing() {
                return false;
            }
            match k.key.as_str() {
                "enter" => {
                    if !e.is_held {
                        t.update(cx, |v, cx| v.send(w, cx));
                    }
                    return true;
                }
                "escape" => {
                    self.focus.focus(w, cx);
                    return true;
                }
                _ => return false,
            }
        }
        if k.key == "enter"
            && crate::shortcuts::command(k)
            && !k.modifiers.shift
            && self.focus.is_focused(w)
        {
            if !e.is_held {
                self.launch_python(w, cx);
            }
            return true;
        }
        false
    }

    pub(super) fn run_button(&self, cx: &mut Context<Self>) -> crate::session_panel::Control {
        let p = self.palette;
        let busy = self.python_busy(cx);
        button("python-run", p, false)
            .child(icon(Icon::Run, if busy { p.muted } else { p.outline[2] }))
            .when(self.width >= 515., |b| {
                b.child(crate::tr(if self.width >= 685. {
                    "Запустить Python"
                } else {
                    "Запуск"
                }))
            })
            .tooltip(move |_, cx| {
                cx.new(move |_| {
                    Hint(
                        if busy {
                            "Скрипт уже выполняется"
                        } else {
                            "Запустить на этом компьютере с вашими правами · Ctrl+Enter"
                        },
                        p,
                    )
                })
                .into()
            })
            .when(busy, |b| b.opacity(0.55).cursor_default())
            .when(!busy, |b| {
                b.text_color(rgb(p.outline[2]))
                    .on_click(cx.listener(|v, _, w, cx| v.launch_python(w, cx)))
            })
    }
}

impl Terminal {
    fn new(
        editor: FocusHandle,
        palette: Palette,
        width: f32,
        result: Result<Run, &'static str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut t = Self {
            editor,
            palette,
            width,
            log: Log::default(),
            anchor: None,
            rows: 8,
            field: None,
            run: None,
            status: Status::Starting,
            error: None,
            updates: None,
        };
        match result {
            Err(error) => {
                t.status = Status::Failed;
                t.log.push(Kind::Err, &crate::tr(error));
            }
            Ok(run) => {
                let events = run.events();
                t.run = Some(run);
                let epoch = session::epoch(cx);
                // Sleep on the channel while Python is idle. No timer and no
                // editor change notification for an output-only batch.
                t.updates = Some(cx.spawn_in(w, async move |view, cx| {
                    loop {
                        let event = events.recv().await.unwrap_or_else(|_| {
                            Event::Failed("Соединение с Python прервано".into())
                        });
                        let result = view.update_in(cx, |t, w, cx| {
                            if !session::valid(epoch, cx) || t.run.is_none() {
                                t.run = None;
                                return false;
                            }
                            t.receive(event, w, cx);
                            while t.run.is_some() {
                                let Ok(next) = events.try_recv() else { break };
                                t.receive(next, w, cx);
                            }
                            cx.notify();
                            t.run.is_some()
                        });
                        if !matches!(result, Ok(true)) {
                            break;
                        }
                    }
                }));
            }
        }
        t
    }
    pub(super) fn resize(&mut self, width: f32, palette: Palette, cx: &mut Context<Self>) {
        self.width = width;
        self.palette = palette;
        cx.notify();
    }
    fn receive(&mut self, event: Event, w: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Started => {
                if !matches!(self.status, Status::Stopping) {
                    self.status = Status::Running;
                    let field = cx.new(|cx| {
                        CaptionInput::single_line(String::new(), cx).placeholder("Ввод для скрипта")
                    });
                    self.field = Some(field);
                }
            }
            Event::Stdout(text) => self.log.push(Kind::Out, &text),
            Event::Stderr(text) => self.log.push(Kind::Err, &text),
            Event::Truncated => {
                self.log.truncate_notice();
                self.anchor = None;
            }
            Event::Exit(code) => self.finish(Status::Exit(code), w, cx),
            Event::Stopped => self.finish(Status::Stopped, w, cx),
            Event::Failed(reason) => {
                // This event is a host diagnostic. Never translate stdout or stderr.
                self.log.push(Kind::Err, &crate::tr_owned(&reason));
                self.finish(Status::Failed, w, cx);
            }
        }
    }
    fn release_input(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = self.field.take()
            && input.read(cx).focus_handle(cx).is_focused(w)
        {
            self.editor.focus(w, cx);
        }
        self.error = None;
    }
    fn finish(&mut self, status: Status, w: &mut Window, cx: &mut Context<Self>) {
        self.run = None;
        self.status = status;
        self.release_input(w, cx);
        cx.emit(Change::Finished);
    }
    fn stop(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(run) = &self.run {
            self.status = Status::Stopping;
            run.stop();
            self.release_input(w, cx);
            cx.notify();
        }
    }
    fn send(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(run), Some(input)) = (&self.run, &self.field) else {
            return;
        };
        if !session::user_activity(cx) || input.read(cx).composing() {
            return;
        }
        let value = input.read(cx).as_str();
        match run.input(value.to_owned()) {
            Ok(()) => {
                self.error = None;
                self.log.push(Kind::Input, value);
                self.log.push(Kind::Input, "\n");
                self.anchor = None;
                input.update(cx, |v, cx| v.set_display_value("", w, cx));
            }
            Err(e) => self.error = Some(e),
        }
        input.read(cx).focus_handle(cx).focus(w, cx);
        cx.notify();
    }
    fn first(&self) -> usize {
        let bottom = self.log.len().saturating_sub(self.rows);
        self.anchor.map_or(bottom, |a| {
            a.saturating_sub(self.log.discarded()).min(bottom)
        })
    }
    fn scroll(&mut self, by: i32) {
        let actual = self.first().saturating_add_signed(by as isize);
        self.anchor = (actual < self.log.len().saturating_sub(self.rows))
            .then(|| self.log.discarded() + actual);
    }
    fn alert(&self) -> u32 {
        if self.palette.bg == DARK.bg {
            0xff9388
        } else {
            0xb13327
        }
    }
}

const LINE: f32 = 19.;
impl Terminal {
    fn header(&self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let alert = self.alert();
        let (caption, color) = match self.status {
            Status::Starting => (crate::tr_owned("Запуск…"), p.muted),
            Status::Running => (crate::tr_owned("Выполняется"), p.outline[2]),
            Status::Stopping => (crate::tr_owned("Остановка…"), p.search),
            Status::Stopped => (crate::tr_owned("Остановлен"), p.muted),
            Status::Exit(code) => (
                crate::tr_format("Код выхода: {code}", &[("code", &code.to_string())]),
                if code == 0 { p.outline[2] } else { alert },
            ),
            Status::Failed => (crate::tr_owned("Ошибка запуска"), alert),
        };
        let narrow = self.width < 670.;
        let running = self.run.is_some();
        let stopping = matches!(self.status, Status::Stopping);
        let empty = self.log.is_empty() && !self.log.truncated();
        row()
            .h(px(38.))
            .w_full()
            .px_2()
            .bg(rgb(p.panel))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(icon(Icon::Console, p.muted))
            .when(!narrow, |d| {
                d.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::tr("Терминал")),
                )
                .child(split(p))
            })
            // A running process may spend hours waiting for stdin. Keep
            // that state static and only animate start and stop requests.
            .child(
                if matches!(self.status, Status::Starting | Status::Stopping) {
                    crate::activity::inline("terminal-progress", p)
                        .after(150)
                        .into_any_element()
                } else {
                    div()
                        .rounded_full()
                        .size(px(6.))
                        .bg(rgb(color))
                        .into_any_element()
                },
            )
            .child(
                div()
                    .text_color(rgb(color))
                    .text_size(px(12.))
                    .truncate()
                    .child(caption),
            )
            .child(div().flex_1())
            .when(self.anchor.is_some(), |d| {
                d.child(
                    button("terminal-tail", p, false)
                        .child(icon(Icon::Down, p.outline[1]))
                        .when(!narrow, |b| b.child(crate::tr("Вниз")))
                        .tooltip(move |_, cx| cx.new(move |_| Hint("К последней строке", p)).into())
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.anchor = None;
                            cx.notify();
                        })),
                )
            })
            .when(running, |d| {
                d.child(
                    button("terminal-stop", p, false)
                        .text_color(rgb(alert))
                        .child(icon(Icon::Stop, alert))
                        .when(self.width >= 480., |b| b.child(crate::tr("Остановить")))
                        .tooltip(move |_, cx| {
                            cx.new(move |_| Hint("Остановить скрипт и дочерние процессы", p))
                                .into()
                        })
                        .when(stopping, |b| b.opacity(0.5).cursor_default())
                        .when(!stopping, |b| {
                            b.on_click(cx.listener(|v, _, w, cx| v.stop(w, cx)))
                        }),
                )
            })
            .child(
                button("terminal-copy", p, false)
                    .child(icon(Icon::Copy, p.muted))
                    .tooltip(move |_, cx| cx.new(move |_| Hint("Скопировать вывод", p)).into())
                    .when(empty, |b| b.opacity(0.4).cursor_default())
                    .when(!empty, |b| {
                        b.on_click(cx.listener(|v, _, _, cx| {
                            if !session::user_activity(cx) {
                                return;
                            }
                            v.error = (!crate::editor::write_selection(v.log.text(), None, cx))
                                .then_some("Буфер обмена недоступен");
                            cx.notify();
                        }))
                    }),
            )
            .child(
                button("terminal-clear", p, false)
                    .child(icon(Icon::Trash, p.muted))
                    .tooltip(move |_, cx| cx.new(move |_| Hint("Очистить вывод", p)).into())
                    .when(empty, |b| b.opacity(0.4).cursor_default())
                    .when(!empty, |b| {
                        b.on_click(cx.listener(|v, _, _, cx| {
                            v.log.clear();
                            v.anchor = None;
                            v.error = None;
                            cx.notify();
                        }))
                    }),
            )
            .when(!running, |d| {
                d.child(
                    button("terminal-close", p, false)
                        .text_size(px(18.))
                        .child("×")
                        .tooltip(move |_, cx| cx.new(move |_| Hint("Закрыть терминал", p)).into())
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.editor.focus(w, cx);
                            cx.emit(Change::Closed);
                        })),
                )
            })
    }

    fn output(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let first = self.first();
        let mut lines = div()
            .flex()
            .flex_col()
            .min_w_full()
            .font_family(paint::FACE)
            .text_size(px(14.))
            .line_height(px(LINE));
        for row in first..(first + self.rows).min(self.log.len()) {
            let (kind, body) = self.log.line(row);
            let tint = match kind {
                Kind::Out => p.text,
                Kind::Input => p.outline[1],
                Kind::Info => p.muted,
                Kind::Err => self.alert(),
            };
            lines = lines.child(
                div()
                    .h(px(LINE))
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .text_color(rgb(tint))
                    .child(body.replace('\t', "    ")),
            );
        }
        let count = self.log.len();
        let extent = self.rows as f32 * LINE;
        let thumb = (extent * self.rows as f32 / count.max(1) as f32).clamp(16., extent);
        let top = (extent - thumb) * first as f32 / count.saturating_sub(self.rows).max(1) as f32;
        super::toolbar::watch(
            div()
                .relative()
                .w_full()
                .h(px(extent))
                .flex_shrink_0()
                .px_3()
                .child(
                    div()
                        .id("python-scrollback")
                        .size_full()
                        .overflow_x_scroll()
                        .child(lines),
                )
                .when(count > self.rows, |d| {
                    d.child(
                        div()
                            .absolute()
                            .right(px(3.))
                            .w(px(5.))
                            .h(px(thumb))
                            .top(px(top))
                            .rounded_full()
                            .bg(rgb(p.muted))
                            .opacity(0.6),
                    )
                })
                .on_scroll(cx.listener(|v, e: &ScrollEvent, _, cx| {
                    let pixels = e.delta.pixel_delta(px(LINE));
                    let y = f32::from(pixels.y);
                    if e.modifiers.shift || y == 0. {
                        return;
                    }
                    let by = -(y.signum() * (y.abs() / LINE).round().max(1.)) as i32;
                    v.scroll(by);
                    cx.stop_propagation();
                    cx.notify();
                })),
            "terminal-output",
        )
        .into_any_element()
    }
}
impl Render for Terminal {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        self.rows =
            ((f32::from(w.viewport_size().height) * 0.22 / LINE).floor() as usize).clamp(4, 16);
        let root = div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .bg(rgb(p.bg))
            .text_color(rgb(p.text))
            .border_t_1()
            .border_color(rgb(p.line))
            .pb_2()
            .gap_2()
            .child(self.header(cx))
            .when(self.log.truncated(), |d| {
                d.child(
                    div()
                        .ml_3()
                        .text_size(px(12.))
                        .text_color(rgb(p.muted))
                        .child(crate::tr("Показан конец вывода")),
                )
            })
            .child(self.output(cx))
            .when_some(self.error, |d, s| {
                d.child(
                    div()
                        .ml_3()
                        .text_size(px(12.))
                        .text_color(rgb(self.alert()))
                        .child(crate::tr(s)),
                )
            });
        if let Some(field) = self.field.clone() {
            let width = (self.width - 170.).max(60.);
            field.update(cx, |v, cx| v.resize(width, p.bg == DARK.bg, cx));
            let focused = field.read(cx).focus_handle(cx).is_focused(w);
            root.child(
                row()
                    .w_full()
                    .px_3()
                    .gap_2()
                    .child(super::toolbar::watch(
                        row()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .rounded_md()
                            .h(px(32.))
                            .px_2()
                            .bg(rgb(p.panel))
                            .border_1()
                            .border_color(rgb(if focused { p.outline[1] } else { p.line }))
                            .child(div().text_color(rgb(p.outline[1])).child("›"))
                            .child(field),
                        "terminal-input",
                    ))
                    .child(
                        button("terminal-send", p, true)
                            .child(crate::tr("Отправить"))
                            .tooltip(move |_, cx| {
                                cx.new(move |_| Hint("Отправить строку · Enter", p)).into()
                            })
                            .on_click(cx.listener(|v, _, w, cx| v.send(w, cx))),
                    ),
            )
        } else {
            root
        }
    }
}

#[cfg(feature = "screenshots")]
impl Pane {
    pub(crate) fn python_check(&self, cx: &App) -> (Option<i32>, String, bool, bool) {
        let Some(t) = &self.terminal else {
            return (None, String::new(), false, false);
        };
        let t = t.read(cx);
        let code = match t.status {
            Status::Stopped => Some(-1),
            Status::Exit(c) => Some(c),
            Status::Failed => Some(-2),
            _ => None,
        };
        (code, t.log.text(), t.anchor.is_some(), t.log.truncated())
    }
    pub(crate) fn python_input(&self, cx: &App) -> Entity<CaptionInput> {
        self.terminal
            .as_ref()
            .unwrap()
            .read(cx)
            .field
            .clone()
            .unwrap()
    }
    pub(crate) fn python_focus(&self, w: &mut Window, cx: &mut App) {
        self.focus.focus(w, cx);
    }
}
