//! An in-progress download or recording belongs to the panel that started it.
//! Its receiver and native worker are cancelled together on navigation or lock.
use super::*;
use videron_map::voice::{
    Preferences,
    speech::{Event, Session},
};

// Hardware names come directly from the OS and can match UI keys by chance.
pub(crate) fn input_label(name: &str, number: usize) -> String {
    if name.is_empty() {
        crate::tr_format("Микрофон {index}", &[("index", &number.to_string())])
    } else {
        name.to_owned()
    }
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub(crate) enum Phase {
    Checking,
    Offer { alternate: bool },
    Download,
    Loading,
    Opening,
    Listening,
    Finishing,
}
impl Phase {
    fn waiting(self, bytes: u64, total: u64) -> bool {
        match self {
            Self::Checking | Self::Loading | Self::Opening | Self::Finishing => true,
            // When all bytes have arrived the model still needs verification.
            Self::Download => bytes >= total,
            Self::Offer { .. } | Self::Listening => false,
        }
    }
}

pub(crate) struct Job {
    session: Session,
    _updates: Task<()>,
    pub phase: Phase,
    total: u64,
    bytes: u64,
    preview: bool,
    pub source: String,
    pub level: u8,
}

impl Job {
    pub fn start(
        view: &MapView,
        install: Option<Preferences>,
        field: Option<Entity<ink_text::CaptionInput>>,
        w: &mut Window,
        cx: &mut Context<MapView>,
    ) -> Result<Self, &'static str> {
        let profile = view
            .library
            .profile
            .as_ref()
            .ok_or("Локальный профиль недоступен")?;
        let root = Preferences::models(profile);
        let prepare = install.is_some();
        let prefs = match install {
            Some(p) => p,
            None => Preferences::load(profile)?,
        };
        let start = || Session::start(root, prefs, prepare);
        #[cfg(feature = "screenshots")]
        let start = || {
            if std::env::args().any(|a| a.starts_with("--library-check=speech-")) {
                Session::simulate(prepare)
            } else {
                start()
            }
        };
        let (session, events) = start()?;
        let updates = cx.spawn_in(w, async move |view, cx| {
            loop {
                let event = events
                    .recv()
                    .await
                    .unwrap_or(Event::Error("Голосовой ввод прерван"));
                let end = matches!(
                    event,
                    Event::Ready | Event::Done | Event::Input(_) | Event::Error(_)
                );
                // Let an active IME commit before applying a transcript. Only poll
                // while a final phrase is waiting on this particular composition.
                if matches!(event, Event::Text(_, true))
                    && let Some(input) = &field
                {
                    while input.read_with(cx, |field, _| field.composing()) {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(40))
                            .await;
                    }
                }
                let result = view.update_in(cx, |v, w, cx| {
                    if v.shielded() || session::pending(cx) {
                        return false;
                    }
                    if let Some(input) = &field {
                        v.dictation_event(input, event, w, cx)
                    } else {
                        v.models_event(event, cx)
                    }
                });
                if end || !matches!(result, Ok(true)) {
                    return;
                }
            }
        });
        Ok(Self::new(session, updates))
    }
    fn new(session: Session, updates: Task<()>) -> Self {
        Self {
            session,
            _updates: updates,
            phase: Phase::Checking,
            total: 0,
            bytes: 0,
            preview: false,
            source: String::new(),
            level: 0,
        }
    }
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::Offer {
                bytes,
                preview,
                alternate,
            } => {
                // A failed download can return to consent with a different size.
                self.bytes = 0;
                self.total = *bytes;
                self.preview = *preview;
                self.phase = Phase::Offer {
                    alternate: *alternate,
                };
            }
            Event::Progress(n) => {
                self.bytes = *n;
            }
            Event::Loading => self.phase = Phase::Loading,
            Event::Opening { name, number } => {
                self.source = input_label(name, *number);
                self.phase = Phase::Opening;
            }
            Event::Listening => self.phase = Phase::Listening,
            Event::Level(level) => self.level = *level,
            _ => {}
        }
    }
    pub fn confirm(&mut self, alternate: bool, clicks: usize) {
        // A stale primary button or the second tap of a double-click must
        // never approve a different source, even if it has already rendered.
        if self.phase == (Phase::Offer { alternate }) && (!alternate || clicks == 1) {
            self.phase = Phase::Download;
            self.session.confirm(alternate);
        }
    }
    pub fn stop(&mut self) {
        if self.phase == Phase::Listening {
            self.session.stop();
            self.phase = Phase::Finishing;
        }
    }
    pub fn indicator(&self, p: Palette) -> Option<AnyElement> {
        if self.phase.waiting(self.bytes, self.total) {
            Some(
                crate::activity::inline("voice-progress", p)
                    .after(150)
                    .into_any_element(),
            )
        } else if self.phase == Phase::Download {
            // total > bytes here. Use measured progress, even in reduced motion.
            Some(
                div()
                    .w(px(52.))
                    .h(px(4.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(rgb(p.line))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(rgb(p.outline[1]))
                            .w(relative(self.bytes as f32 / self.total as f32)),
                    )
                    .into_any_element(),
            )
        } else {
            None
        }
    }

    pub fn label(&self) -> String {
        match self.phase {
            Phase::Checking => crate::tr_owned("Проверяем модели…"),
            Phase::Offer { alternate: true } => crate::tr_format(
                "Резервный источник · Hugging Face · {size} МБ",
                &[("size", &self.total.div_ceil(1_000_000).to_string())],
            ),
            Phase::Offer { alternate: false } => crate::tr_format(
                "{name} · {size} МБ",
                &[
                    (
                        "name",
                        &crate::tr(if self.preview {
                            "Модели с предпросмотром"
                        } else {
                            "Модель для диктовки"
                        }),
                    ),
                    ("size", &self.total.div_ceil(1_000_000).to_string()),
                ],
            ),
            Phase::Download if self.bytes >= self.total => {
                crate::tr_owned("Проверка и распаковка…")
            }
            Phase::Download => crate::tr_format(
                "Загрузка · {percent}% из {size} МБ",
                &[
                    (
                        "percent",
                        &(self.bytes * 100 / self.total.max(1)).to_string(),
                    ),
                    ("size", &self.total.div_ceil(1_000_000).to_string()),
                ],
            ),
            Phase::Loading => crate::tr_owned("Запускаем распознавание…"),
            Phase::Opening => crate::tr_owned("Подключаем микрофон…"),
            Phase::Listening => crate::tr_format("Говорите · {time}", &[("time", &self.source)]),
            Phase::Finishing => crate::tr_owned("Завершаем фразу…"),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn waiting_indicator_does_not_run_on_offers_live_input_or_known_downloads() {
        use super::Phase::*;
        for idle in [
            Offer { alternate: false },
            Offer { alternate: true },
            Listening,
        ] {
            assert!(!idle.waiting(0, 0));
        }
        assert!(!Download.waiting(20, 40));
        assert!(Download.waiting(40, 40));
        assert!(Download.waiting(0, 0));
        for pending in [Checking, Loading, Opening, Finishing] {
            assert!(pending.waiting(0, 0));
        }
    }

    #[cfg(feature = "screenshots")]
    #[test]
    fn backup_offer_resets_progress_and_requires_a_new_confirmation() {
        use super::*;
        let (session, _events) = Session::simulate(true).unwrap();
        let mut job = Job::new(session, Task::ready(()));
        job.apply(&Event::Offer {
            bytes: 60_234_346,
            preview: false,
            alternate: false,
        });
        assert_eq!(job.label(), "Модель для диктовки · 61 МБ");
        job.confirm(false, 1);
        assert!(job.phase == Phase::Download);
        job.apply(&Event::Progress(30_117_173));
        job.apply(&Event::Offer {
            bytes: 80_123_456,
            preview: false,
            alternate: true,
        });
        job.confirm(false, 1);
        job.confirm(true, 2);
        assert_eq!(job.label(), "Резервный источник · Hugging Face · 81 МБ");
        job.confirm(true, 1);
        assert!(job.phase == Phase::Download);
        assert_eq!(job.label(), "Загрузка · 0% из 81 МБ");
    }

    #[test]
    fn only_unnamed_inputs_get_a_localized_label() {
        let mut language = crate::language_ui::State::default();
        language.start("en".to_owned());
        assert_eq!(super::input_label("", 3), "Microphone 3");
        assert_eq!(super::input_label("Микрофон 3", 1), "Микрофон 3");
        language.start("ru".to_owned());
        assert_eq!(super::input_label("", 3), "Микрофон 3");
    }
}
