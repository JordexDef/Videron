//! A settings page owns the monitor and its subscriptions. Leaving the page
//! drops all three. No microphone or polling task lives in the map itself.
use super::*;
use std::time::Duration;
use videron_map::voice::{self, Devices, Failure, Language, Preferences, Probe};

use crate::speech_ui::{Job, Phase, input_label};
use voice::{Mode, speech::Event};
pub(crate) fn microphone(color: u32) -> impl IntoElement {
    icon(Symbol::Mic, color)
}
const LANGUAGES: [(Language, &str); 3] = [
    (Language::Auto, "Авто"),
    (Language::Ru, "Русский"),
    (Language::En, "English"),
];
const SYSTEM: &str = "Системный по умолчанию";
const MISSING: &str = "Выбранный микрофон недоступен";

pub(crate) fn error_text(reason: Failure) -> &'static str {
    match reason {
        Failure::Denied if cfg!(target_os = "windows") => {
            "Разрешите доступ к микрофону для классических приложений в параметрах конфиденциальности Windows."
        }
        Failure::Denied if cfg!(target_os = "macos") => {
            "Откройте настройки macOS → Конфиденциальность и безопасность → Микрофон. Разрешите доступ Videron."
        }
        Failure::Denied => "Разрешите Videron доступ к микрофону в настройках системы.",
        Failure::Unavailable => "Микрофон недоступен. Подключите устройство и обновите список.",
        Failure::Overrun => "Распознавание не успевает за речью. Выберите более быстрый режим.",
        Failure::Busy => {
            "Микрофон занят. Закройте другие программы, использующие его, и повторите проверку."
        }
        Failure::Disconnected => {
            "Микрофон отключён. Проверьте подключение или выберите другой вход."
        }
        Failure::Timeout => "Нет данных с микрофона. Проверьте подключение и разрешения.",
        Failure::Unsupported => {
            "Устройство не поддерживает доступный формат звука. Выберите другой вход."
        }
        Failure::Backend => {
            "Не удалось открыть аудиоустройство. Проверьте доступ к микрофону и повторите попытку."
        }
    }
}

struct Active {
    _probe: Probe,
    _updates: Task<()>,
}

pub(crate) struct Panel {
    prefs: Preferences,
    models: Option<Job>,
    result: Option<Result<(), &'static str>>,
    sources: Devices,
    loading: bool,
    scan: Option<Task<()>>,
    device_error: Option<Failure>,
    test_error: Option<Failure>,
    selected_row: Option<usize>,
    running: Option<Active>,
    display: Entity<Signal>,
    #[cfg(feature = "screenshots")]
    test_meter: Option<std::sync::Arc<voice::Meter>>,
}

struct Signal {
    palette: Palette,
    state: State,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Idle,
    Opening,
    Level(u8),
}

// Match the exact lit-segment threshold. A one-percent fluctuation
// within one segment must not invalidate the map behind this panel.
const BARS: u16 = 32;
fn lit(level: u8) -> u16 {
    (u16::from(level) * BARS).div_ceil(100)
}

impl Signal {
    fn set(&mut self, state: State, cx: &mut Context<Self>) {
        let previous = std::mem::replace(&mut self.state, state);
        if matches!((previous, state), (State::Level(a), State::Level(b)) if lit(a) == lit(b)) {
            return;
        }
        if previous != state {
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::lit;
    #[test]
    fn meter_repaint_buckets_match_every_visible_threshold() {
        for level in 0u8..=100 {
            let old_count = (0..32).filter(|i| i * 100 < i32::from(level) * 32).count();
            assert_eq!(usize::from(lit(level)), old_count);
        }
    }
}

impl Render for Signal {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let (level, label) = match self.state {
            State::Idle => (0, "Микрофон выключен"),
            State::Opening => (0, "Подключение…"),
            State::Level(value) => (
                value,
                if value > 0 {
                    "Есть сигнал"
                } else {
                    "Говорите в микрофон"
                },
            ),
        };
        let green = if p.bg == DARK.bg { 0x74d9ac } else { 0x14764e };
        let tone = if level > 0 { green } else { p.muted };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .child(
                row()
                    .justify_between()
                    .child(crate::tr("Уровень звука"))
                    .child(sub(p).text_color(rgb(tone)).child(crate::tr(label))),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, w, _| {
                        let unit = (f32::from(b.size.width) + 3.) / f32::from(BARS);
                        let count = lit(level);
                        for i in 0..BARS {
                            let color = if i >= count {
                                p.line
                            } else if i > 28 {
                                p.search
                            } else {
                                green
                            };
                            w.paint_quad(quad(
                                Bounds::new(
                                    b.origin + point(px(i as f32 * unit), px(0.)),
                                    size(px((unit - 3.).max(1.)), b.size.height),
                                ),
                                px(2.),
                                rgb(color),
                                px(0.),
                                rgb(color),
                                BorderStyle::Solid,
                            ));
                        }
                    },
                )
                .h(px(14.))
                .w_full(),
            )
    }
}

impl Panel {
    fn new(prefs: Preferences, p: Palette, cx: &mut Context<MapView>) -> Self {
        Self {
            prefs,
            models: None,
            result: None,
            sources: Devices::default(),
            loading: false,
            scan: None,
            device_error: None,
            test_error: None,
            selected_row: None,
            running: None,
            display: cx.new(|_| Signal {
                palette: p,
                state: State::Idle,
            }),
            #[cfg(feature = "screenshots")]
            test_meter: None,
        }
    }
    fn available(&self) -> bool {
        self.sources
            .selected(self.prefs.device.as_deref())
            .is_some()
            && self.device_error.is_none()
    }
    fn stop(&mut self, cx: &mut Context<MapView>) {
        self.running = None;
        self.display.update(cx, |v, cx| v.set(State::Idle, cx));
    }
    fn apply_list(&mut self, result: Result<Devices, Failure>, cx: &mut Context<MapView>) {
        let previously_loading = std::mem::take(&mut self.loading);
        let (sources, error) = match result {
            Ok(devices) => (devices, None),
            Err(error) => (Devices::default(), Some(error)),
        };
        if !previously_loading && self.sources == sources && self.device_error == error {
            return;
        }
        let default_changed =
            self.prefs.device.is_none() && self.sources.default != sources.default;
        self.sources = sources;
        self.device_error = error;
        self.selected_row = None;
        if self.running.is_some() && (!self.available() || default_changed) {
            self.stop(cx);
            self.test_error = Some(Failure::Disconnected);
        }
        cx.notify();
    }
}

impl MapView {
    pub(crate) fn open_voice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let prefs = self
            .library
            .profile
            .as_ref()
            .map(Preferences::load)
            .transpose()
            .unwrap_or_else(|message| {
                self.io.error = Some(message);
                None
            })
            .unwrap_or_default();
        let p = if self.dark(w) { DARK } else { LIGHT };
        self.library.voice = Some(Panel::new(prefs, p, cx));
        #[cfg(feature = "screenshots")]
        if std::env::args().any(|arg| {
            arg.starts_with("--library-check=voice-")
                || arg.starts_with("--library-check=speech-")
                || arg.starts_with("--library-check=settings-")
                || arg.starts_with("--library-check=workspace-actions-poll-")
        }) {
            self.library.voice.as_mut().unwrap().test_meter = Some(Default::default());
        }
        self.scan_voice(cx);
        self.focus.focus(w, cx);
    }

    fn scan_voice(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.library.voice.as_mut() else {
            return;
        };
        if panel.loading {
            return;
        }
        panel.loading = true;
        panel.test_error = None;
        #[cfg(feature = "screenshots")]
        if panel.test_meter.is_some() {
            panel.apply_list(Ok(mock_devices()), cx);
            return;
        }
        self.watch_voice_devices(cfg!(target_os = "macos"), voice::devices, cx);
    }

    fn watch_voice_devices(
        &mut self,
        repeat: bool,
        enumerate: impl Fn() -> Result<Devices, Failure> + Clone + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.library.voice.as_mut() else {
            return;
        };
        panel.scan = Some(cx.spawn(async move |view, cx| {
            loop {
                let enumerate = enumerate.clone();
                let found = cx.background_spawn(async move { enumerate() }).await;
                if !view
                    .update(cx, |v, cx| {
                        let Some(page) = v.library.voice.as_mut() else {
                            return false;
                        };
                        page.apply_list(found, cx);
                        true
                    })
                    .unwrap_or(false)
                    || !repeat
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(1500))
                    .await;
            }
        }));
        cx.notify();
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_macos_scan(
        &mut self,
        cx: &mut Context<Self>,
    ) -> std::sync::Arc<std::sync::atomic::AtomicUsize> {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let starts = Arc::new(AtomicUsize::new(0));
        let count = starts.clone();
        self.watch_voice_devices(
            true,
            move || {
                count.fetch_add(1, Ordering::Relaxed);
                Ok(mock_devices())
            },
            cx,
        );
        starts
    }

    fn save_voice(&mut self, prefs: Preferences, cx: &mut Context<Self>) {
        let Some(panel) = self.library.voice.as_mut() else {
            return;
        };
        if prefs.language != panel.prefs.language
            || prefs.mode != panel.prefs.mode
            || prefs.preview != panel.prefs.preview
        {
            panel.models = None;
            panel.result = None;
        }
        if panel.prefs.device != prefs.device {
            panel.stop(cx);
            panel.test_error = None;
        }
        panel.selected_row = None;
        self.io.error = self
            .library
            .profile
            .as_ref()
            .and_then(|profile| prefs.save(profile).err());
        panel.prefs = prefs;
        cx.notify();
    }
    fn choose_input(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(page) = self.library.voice.as_ref() else {
            return;
        };
        let device = if row == 0 {
            None
        } else if let Some(input) = page.sources.inputs.get(row - 1) {
            Some(input.id.clone())
        } else {
            return;
        };
        self.save_voice(
            Preferences {
                device,
                ..page.prefs.clone()
            },
            cx,
        );
    }
    fn toggle_input_list(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.library.voice.as_mut() else {
            return;
        };
        page.selected_row = page.selected_row.is_none().then(|| {
            page.sources
                .inputs
                .iter()
                .position(|d| Some(&d.id) == page.prefs.device.as_ref())
                .map_or(0, |i| i + 1)
        });
        cx.notify();
    }

    pub(crate) fn voice_key(&mut self, k: &Keystroke, held: bool, cx: &mut Context<Self>) -> bool {
        let Some(page) = self.library.voice.as_mut() else {
            return false;
        };
        if let Some(index) = page.selected_row {
            let count = page.sources.inputs.len() + 1;
            match k.key.as_str() {
                "escape" => page.selected_row = None,
                "up" => page.selected_row = Some((index + count - 1) % count),
                "down" => page.selected_row = Some((index + 1) % count),
                "enter" => {
                    if !held {
                        self.choose_input(index, cx)
                    }
                }
                _ => return false,
            }
            cx.notify();
            return true;
        }
        false
    }

    fn toggle_voice(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.library.voice.as_mut() else {
            return;
        };
        page.selected_row = None;
        page.test_error = None;
        if page.running.is_some() {
            page.stop(cx);
            cx.notify();
            return;
        }
        if !page.available() || session::pending(cx) {
            return;
        }
        let device = page.prefs.device.clone();
        let start = || Probe::open(device);
        #[cfg(feature = "screenshots")]
        let start = || match &mut page.test_meter {
            Some(_) if page.prefs.device.as_deref() == Some("denied") => Err(Failure::Denied),
            Some(meter) => {
                *meter = Default::default();
                Probe::simulated(meter.clone())
            }
            None => start(),
        };
        match start() {
            Err(e) => page.test_error = Some(e),
            Ok((probe, events)) => {
                page.display.update(cx, |d, cx| d.set(State::Opening, cx));
                let display = page.display.downgrade();
                let task = cx.spawn(async move |view, cx| {
                    let error = loop {
                        match events.recv().await {
                            Ok(Ok(value)) => {
                                if display
                                    .update(cx, |d, cx| d.set(State::Level(value), cx))
                                    .is_err()
                                {
                                    return;
                                }
                            }
                            Ok(Err(failure)) => break failure,
                            Err(_) => break Failure::Backend,
                        }
                    };
                    let _ = view.update(cx, |v, cx| {
                        if let Some(panel) = v.library.voice.as_mut() {
                            panel.stop(cx);
                            panel.test_error = Some(error);
                            cx.notify();
                        }
                    });
                });
                page.running = Some(Active {
                    _probe: probe,
                    _updates: task,
                });
            }
        }
        cx.notify();
    }
}

#[cfg(feature = "screenshots")]
fn mock_devices() -> Devices {
    use voice::Device;
    Devices {
        default: Some("1".into()),
        inputs: vec![
            Device {
                id: "1".into(),
                name: crate::tr_owned("Встроенный микрофон"),
            },
            Device {
                id: "2".into(),
                name: "Студийный микрофон USB".into(),
            },
            Device {
                id: "denied".into(),
                name: String::new(),
            },
        ],
    }
}

fn watched<T: ParentElement>(control: T, _name: impl Into<String>) -> T {
    #[cfg(feature = "screenshots")]
    return crate::library_checks::watch_filter(control, _name);
    #[cfg(not(feature = "screenshots"))]
    control
}
impl MapView {
    pub(crate) fn models_event(&mut self, event: Event, cx: &mut Context<Self>) -> bool {
        let Some(panel) = self.library.voice.as_mut() else {
            return false;
        };
        let Some(job) = panel.models.as_mut() else {
            return false;
        };
        job.apply(&event);
        match event {
            Event::Ready => {
                panel.models = None;
                panel.result = Some(Ok(()));
            }
            Event::Error(e) => {
                panel.models = None;
                panel.result = Some(Err(e));
            }
            _ => {}
        }
        cx.notify();
        true
    }
    fn prepare_models(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = &self.library.voice else {
            return;
        };
        if page.models.is_some() {
            return;
        }
        let result = Job::start(self, Some(page.prefs.clone()), None, w, cx);
        let page = self.library.voice.as_mut().unwrap();
        page.result = None;
        match result {
            Ok(job) => page.models = Some(job),
            Err(err) => page.result = Some(Err(err)),
        }
        cx.notify();
    }
    fn model_controls(&self, panel: &Panel, p: Palette, cx: &mut Context<Self>) -> Div {
        let auto = panel.prefs.language == Language::Auto;
        let mode = panel.prefs.effective_mode();
        let mut modes = row()
            .gap_1()
            .rounded_md()
            .p(px(2.))
            .bg(rgb(p.bg))
            .border_1()
            .border_color(rgb(p.line));
        for (i, (choice, label)) in [
            (Mode::Live, "Вживую"),
            (Mode::Fast, "Быстрее"),
            (Mode::Accurate, "Точнее"),
        ]
        .into_iter()
        .enumerate()
        {
            if auto && choice == Mode::Live {
                continue;
            }
            let control = control(("voice-mode", i), p, mode == choice)
                .relative()
                .h(px(26.))
                .child(crate::tr(label))
                .on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(page) = &v.library.voice {
                        v.save_voice(
                            Preferences {
                                mode: choice,
                                ..page.prefs.clone()
                            },
                            cx,
                        );
                    }
                }));
            modes = modes.child(watched(control, format!("voice-mode-{i}")));
        }
        let mut d = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                row()
                    .justify_between()
                    .flex_wrap()
                    .child(crate::tr("Распознавание"))
                    .child(modes),
            )
            .child(sub(p).child(crate::tr(match (mode, auto) {
                (Mode::Live, _) => "Vosk показывает слова сразу. Всё работает на компьютере.",
                (_, true) => {
                    "Whisper определит язык по речи. Для показа слов на лету выберите язык."
                }
                (Mode::Fast, _) => "Whisper Base распознаёт короткие фразы на компьютере.",
                (Mode::Accurate, _) => {
                    "Whisper Small уточняет фразы после паузы. Требует больше ресурсов."
                }
            })));
        if !auto && mode != Mode::Live {
            let enabled = panel.prefs.preview;
            let toggle = control("voice-preview", p, enabled)
                .relative()
                .gap_1()
                .child(crate::tr(if enabled {
                    "✓ Показывать слова сразу"
                } else {
                    "Показывать слова сразу"
                }))
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(page) = &v.library.voice {
                        v.save_voice(
                            Preferences {
                                preview: !page.prefs.preview,
                                ..page.prefs.clone()
                            },
                            cx,
                        );
                    }
                }));
            d = d.child(
                row()
                    .child(watched(toggle, "voice-preview"))
                    .child(sub(p).child(crate::tr("Черновик Vosk"))),
            );
        }
        let mut footer = row().justify_between().flex_wrap();
        if let Some(job) = &panel.models {
            footer = footer.child(
                row()
                    .children(job.indicator(p))
                    .child(sub(p).child(job.label())),
            );
            let mut actions = row().gap_1();
            if let Phase::Offer { alternate } = job.phase {
                actions = actions.child(watched(
                    session_panel::filled_action("models-get", p)
                        .relative()
                        .child(crate::tr("Скачать"))
                        .on_click(cx.listener(move |v, e: &ClickEvent, _, cx| {
                            if let Some(j) =
                                v.library.voice.as_mut().and_then(|p| p.models.as_mut())
                            {
                                j.confirm(alternate, e.click_count());
                                cx.notify();
                            }
                        })),
                    "models-get",
                ));
            }
            footer = footer.child(
                actions.child(
                    control("models-cancel", p, false)
                        .child(crate::tr("Отмена"))
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(p) = &mut v.library.voice {
                                p.models = None;
                                cx.notify();
                            }
                        })),
                ),
            );
        } else {
            footer = footer
                .child(sub(p).child(crate::tr(if panel.result == Some(Ok(())) {
                    "Готово для работы без сети"
                } else {
                    "Загрузка при первом запуске"
                })))
                .child(watched(
                    control("models-prepare", p, false)
                        .relative()
                        .child(crate::tr("Подготовить модели"))
                        .on_click(cx.listener(|v, _, w, cx| v.prepare_models(w, cx))),
                    "models-prepare",
                ));
        }
        d = d.child(footer);
        if let Some(Err(message)) = panel.result {
            d = d.child(sub(p).text_color(rgb(danger(p))).child(crate::tr(message)));
        }
        d
    }
    pub(super) fn voice_panel(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let Some(panel) = self.library.voice.as_ref() else {
            return div();
        };
        let running = panel.running.is_some();
        let available = panel.available();
        let selected = panel
            .sources
            .selected_numbered(panel.prefs.device.as_deref());
        let label = if panel.loading {
            crate::tr_owned("Поиск устройств…")
        } else if panel.prefs.device.is_none() {
            crate::tr_owned(SYSTEM)
        } else {
            selected.map_or_else(
                || crate::tr_owned(MISSING),
                |(number, d)| input_label(&d.name, number),
            )
        };
        let picker = control("voice-list", p, false)
            .relative()
            .h(px(36.))
            .bg(rgb(p.bg))
            .border_1()
            .border_color(rgb(p.line))
            .justify_start()
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(if panel.loading {
                crate::activity::inline("scan-devices-progress", p)
                    .after(150)
                    .into_any_element()
            } else {
                icon(Symbol::Chevron, p.muted).into_any_element()
            })
            .on_click(cx.listener(|v, _, _, cx| v.toggle_input_list(cx)));
        let enabled = running || available && !panel.loading;
        let test = row()
            .id("voice-test")
            .rounded_md()
            .justify_center()
            .relative()
            .h(px(34.))
            .px_3()
            .when(!enabled, |d| d.opacity(0.45).cursor_default())
            .bg(rgb(if running { p.active } else { p.text }))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .hover(|h| h.opacity(0.85))
                    .active(|h| h.opacity(0.75))
            })
            .text_color(rgb(if running { p.text } else { p.bg }))
            .when(!running, |d| d.child(icon(Symbol::Mic, p.bg)))
            .when(running, |d| {
                d.child(div().size(px(10.)).rounded_sm().bg(rgb(danger(p))))
            })
            .child(crate::tr(if running {
                "Остановить"
            } else {
                "Проверить микрофон"
            }))
            .on_click(cx.listener(move |v, _, _, cx| {
                if enabled {
                    v.toggle_voice(cx)
                }
            }));
        let refresh = control("voice-scan", p, false)
            .relative()
            .text_color(rgb(p.muted))
            .child(crate::tr("Обновить список"))
            .on_click(cx.listener(|v, _, _, cx| v.scan_voice(cx)));
        let message = panel
            .device_error
            .or(panel.test_error)
            .map(error_text)
            .or_else(|| {
                (!panel.loading && !available).then_some(if panel.prefs.device.is_some() {
                    "Подключите выбранный микрофон или выберите другой вход."
                } else if panel.sources.inputs.is_empty() {
                    "Подключите микрофон и обновите список."
                } else {
                    "В системе нет входа по умолчанию. Выберите микрофон из списка."
                })
            });
        let list = row()
            .justify_between()
            .child(crate::tr("Микрофон"))
            .child(watched(refresh, "voice-scan"));
        let mut page = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(list)
                    .child(watched(picker, "voice-list"))
                    .when_some(panel.selected_row, |d, row_index| {
                        let mut items = div()
                            .id("voice-items")
                            .flex()
                            .flex_col()
                            .max_h(px(146.))
                            .overflow_y_scroll()
                            .bg(rgb(p.bg))
                            .border_1()
                            .border_color(rgb(p.line))
                            .rounded_md()
                            .p_1();
                        let choices = std::iter::once((None, SYSTEM)).chain(
                            panel
                                .sources
                                .inputs
                                .iter()
                                .map(|d| (Some(&d.id), d.name.as_str())),
                        );
                        for (i, (id, name)) in choices.enumerate() {
                            let chosen = panel.prefs.device.as_ref() == id;
                            let option = control(("input-device", i), p, i == row_index)
                                .relative()
                                .justify_start()
                                .flex_shrink_0()
                                .child(
                                    div()
                                        .w(px(16.))
                                        .when(chosen, |d| d.child(icon(Symbol::Check, p.text))),
                                )
                                .child(div().min_w_0().truncate().child(if id.is_none() {
                                    crate::tr_owned(SYSTEM)
                                } else {
                                    input_label(name, i)
                                }))
                                .on_click(cx.listener(move |v, _, _, cx| v.choose_input(i, cx)));
                            items = items.child(watched(option, format!("input-device-{i}")));
                        }
                        d.child(items)
                    })
                    .when(
                        panel.selected_row.is_none()
                            && panel.prefs.device.is_none()
                            && !panel.loading,
                        |d| {
                            d.when_some(selected, |d, (number, input)| {
                                d.child(sub(p).truncate().child(input_label(&input.name, number)))
                            })
                        },
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .bg(rgb(p.bg))
                    .border_1()
                    .border_color(rgb(p.line))
                    .rounded_lg()
                    .p_3()
                    .child(panel.display.clone())
                    .child(
                        row()
                            .flex_wrap()
                            .justify_between()
                            .child(sub(p).child(crate::tr("Звук не сохраняется")))
                            .child(watched(test, "voice-test")),
                    ),
            );
        if let Some(message) = message {
            page = page.child(sub(p).text_color(rgb(danger(p))).child(crate::tr(message)));
        }
        let mut languages = row()
            .gap_1()
            .rounded_md()
            .p(px(2.))
            .bg(rgb(p.bg))
            .border_1()
            .border_color(rgb(p.line));
        for (i, (language, label)) in LANGUAGES.into_iter().enumerate() {
            let choice = control(("voice-lang", i), p, panel.prefs.language == language)
                .relative()
                .h(px(26.))
                .child(crate::tr(label))
                .on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(page) = &v.library.voice {
                        v.save_voice(
                            Preferences {
                                language,
                                ..page.prefs.clone()
                            },
                            cx,
                        );
                    }
                }));
            languages = languages.child(watched(choice, format!("voice-lang-{i}")));
        }
        page.child(divider(p))
            .child(
                row()
                    .justify_between()
                    .flex_wrap()
                    .child(crate::tr("Язык диктовки"))
                    .child(languages),
            )
            .child(self.model_controls(panel, p, cx))
    }
}

#[cfg(feature = "screenshots")]
impl Panel {
    pub(crate) fn model_stage(&self) -> &'static str {
        match (&self.models, self.result) {
            (Some(j), _) if matches!(j.phase, Phase::Offer { alternate: true }) => "alternate",
            (Some(j), _) if matches!(j.phase, Phase::Offer { .. }) => "offer",
            (None, Some(Ok(()))) => "ready",
            _ => "other",
        }
    }
    pub(crate) fn check_level(&self, cx: &App) -> Option<u8> {
        if let State::Level(value) = self.display.read(cx).state {
            Some(value)
        } else {
            None
        }
    }
    pub(crate) fn check_meter(&self) -> std::sync::Arc<voice::Meter> {
        assert!(self.running.is_some());
        self.test_meter.clone().unwrap()
    }
    pub(crate) fn check_inactive(
        &self,
        device: Option<&str>,
        lang: Language,
        error: Option<Failure>,
    ) {
        assert!(self.test_meter.is_some() && self.running.is_none());
        assert_eq!(self.prefs.device.as_deref(), device);
        assert_eq!(self.prefs.language, lang);
        assert_eq!(self.test_error, error);
    }
    pub(crate) fn check_unplug(&mut self, cx: &mut Context<MapView>) {
        let mut sources = mock_devices();
        sources.inputs.remove(1);
        self.apply_list(Ok(sources), cx);
    }
    pub(crate) fn check_absent(&mut self, cx: &mut Context<MapView>) {
        self.apply_list(Ok(Devices::default()), cx);
    }
}

// Additional pass of --measure. Uses the loaded 10k search-map fixture.
// No hardware, permission dialogs or filesystem reads in this pass.
pub(crate) async fn measure(h: WindowHandle<MapView>, cx: &mut AsyncApp) {
    use std::{hint::black_box, time::Instant};
    let display = h
        .update(cx, |v, _, cx| {
            v.open_catalog(cx);
            v.library.page = Page::Voice;
            let mut panel = Panel::new(Preferences::default(), DARK, cx);
            panel.sources = Devices {
                inputs: vec![voice::Device {
                    id: "fixture".into(),
                    name: "Synthetic input".into(),
                }],
                default: Some("fixture".into()),
            };
            let display = panel.display.clone();
            v.library.voice = Some(panel);
            cx.notify();
            display
        })
        .unwrap();
    let draw = |cx: &mut AsyncApp| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap()
    };
    draw(cx);
    cx.background_executor()
        .timer(Duration::from_millis(350))
        .await;
    draw(cx);
    let frame_count = |cx: &AsyncApp| h.read_with(cx, |v, _| v.frames).unwrap();
    let idle = frame_count(cx);
    cx.background_executor().timer(Duration::from_secs(2)).await;
    println!("voice idle frames in 2s {}", frame_count(cx) - idle);
    let meter = voice::Meter::default();
    let mut cpu = Vec::new();
    let mut ui = Vec::new();
    let before = frame_count(cx);
    for i in 0..70 {
        let signal = [if i % 2 == 0 { 0.25f32 } else { 0.01 }; 480];
        let start = Instant::now();
        for _ in 0..5 {
            meter.push(black_box(&signal).iter().copied());
        }
        let value = meter.read_level().unwrap();
        let process = start.elapsed();
        let start = Instant::now();
        display.update(cx, |d, cx| d.set(State::Level(value), cx));
        draw(cx);
        if i >= 10 {
            ui.push(start.elapsed().as_secs_f64() * 1000.);
            cpu.push(process.as_secs_f64() * 1000.);
        }
    }
    println!(
        "voice root renders for 70 changes {}",
        frame_count(cx) - before
    );
    // Give the host a chance to present the last forced frame first.
    cx.background_executor()
        .timer(Duration::from_millis(180))
        .await;
    let stable = frame_count(cx);
    for value in [32, 34].into_iter().cycle().take(10) {
        display.update(cx, |d, cx| d.set(State::Level(value), cx));
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
    println!(
        "voice root renders for 10 changes within one segment {}",
        frame_count(cx) - stable
    );
    for (name, mut values) in [("samples", cpu), ("level to draw", ui)] {
        values.sort_by(f64::total_cmp);
        println!(
            "voice {name} ms p50 {:.5} p95 {:.5} max {:.5}",
            (values[29] + values[30]) * 0.5,
            values[56],
            values[59]
        );
    }
}
