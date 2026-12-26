//! Workspace switcher and lock controls. The locked view never renders document
//! names, paths, or any of the hidden map's widgets.
use super::*;
use crate::session;
use ink_text::CaptionInput;

pub(crate) mod motion;
pub(crate) mod time_picker;

pub(crate) use motion::Button as Control;

pub(super) fn control(id: impl Into<ElementId>, pal: Palette, active: bool) -> Control {
    Control::session(id, pal, active)
}

pub(super) fn filled_action(id: impl Into<ElementId>, pal: Palette) -> Control {
    control(id, pal, false)
        .filled(pal)
        .text_color(rgb(pal.highlight))
}

pub(super) fn disabled_control(id: impl Into<ElementId>, pal: Palette) -> Control {
    Control::frame(control_base(id, pal, false), pal)
        .cursor_default()
        .opacity(0.38)
        .a11y_synthetic_children(|node| node.parent_node().set_disabled())
}

fn control_base(id: impl Into<ElementId>, pal: Palette, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .gap_2()
        .items_center()
        .justify_center()
        .h(px(30.))
        .px_2()
        .rounded_md()
        .when(active, |d| {
            d.bg(rgb(pal.active)).text_color(rgb(pal.highlight))
        })
}

pub(super) fn password_control(id: &'static str, p: Palette) -> Control {
    let b = control(id, p, false);
    #[cfg(feature = "screenshots")]
    let b = crate::library_checks::watch_filter(b.relative(), id);
    b
}

fn title(label: &'static str) -> Div {
    div()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(crate::tr(label))
}

impl MapView {
    pub(super) fn restore_focus(
        &self,
        previous: Option<WeakFocusHandle>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A CSV cell can commit on blur. Avoid restoring an invisible child.
        let target = previous
            .and_then(|f| f.upgrade())
            .filter(|f| f.is_rendered(w))
            .or_else(|| {
                self.editors
                    .current
                    .as_ref()
                    .map(|ed| ed.read(cx).focus.clone())
            });
        target.as_ref().unwrap_or(&self.focus).focus(w, cx);
    }
    pub(super) fn dismiss_session_menu(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.decline_visible_acp();
        self.access.menu = false;
        let previous = self.library.return_focus.take();
        self.library.clear_form();
        self.access.custom = None;
        self.io.error = None;
        self.restore_focus(previous, w, cx);
        cx.notify();
    }

    fn set_idle(&mut self, minutes: u32, cx: &mut Context<Self>) {
        self.io.error = session::set_minutes(minutes, cx).err();
        if self.io.error.is_none() {
            self.access.custom = None;
            self.io.refocus = true;
        }
        cx.notify();
    }

    pub(super) fn apply_minutes(&mut self, cx: &mut Context<Self>) {
        let Some(input) = &self.access.custom else {
            return;
        };
        let value = input.read(cx).value();
        if let Ok(minutes) = value.trim().parse::<u32>()
            && minutes > 0
        {
            self.set_idle(minutes, cx);
        } else {
            self.io.error = Some("Укажите целое число минут больше нуля");
            cx.notify();
        }
    }

    fn choose_idle(&mut self, minutes: Option<u32>, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(minutes) = minutes {
            self.set_idle(minutes, cx);
            return;
        }
        let current = session::preferences(cx).idle_minutes;
        let value = if current == 0 {
            String::new()
        } else {
            current.to_string()
        };
        let input = cx.new(|cx| {
            let mut input = CaptionInput::single_line(value, cx);
            input.dark = self.dark(w);
            input.compact(98.).placeholder("Свой срок…")
        });
        input.update(cx, |field, cx| field.focus_and_select(w, cx));
        self.access.custom = Some(input);
        self.io.error = None;
        cx.notify();
    }

    pub(super) fn idle_controls(&self, pal: Palette, cx: &mut Context<Self>) -> Div {
        let field = if let Some(input) = &self.access.custom {
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .justify_between()
                .gap_2()
                .child(crate::tr("Блокировка при бездействии, мин"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            div()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(pal.highlight))
                                .bg(rgb(pal.bg))
                                .child(input.clone()),
                        )
                        .child(
                            crate::accessible_button(
                                password_control("cancel-minutes", pal),
                                "cancel-minutes",
                                crate::tr("Отмена"),
                            )
                            .child(crate::tr("Отмена"))
                            .on_click(cx.listener(|v, _, w, cx| {
                                v.catalog_action(library_ui::Command::Cancel, w, cx)
                            })),
                        )
                        .child(
                            crate::accessible_button(
                                password_control("apply-minutes", pal).filled(pal),
                                "apply-minutes",
                                crate::tr("Применить"),
                            )
                            .text_color(rgb(pal.highlight))
                            .child(crate::tr("Применить"))
                            .on_click(cx.listener(|v, _, _, cx| v.apply_minutes(cx))),
                        ),
                )
        } else {
            let prefs = session::preferences(cx);
            let minutes = prefs.idle_choices();
            let selected = minutes
                .binary_search(&prefs.idle_minutes)
                .unwrap_or_default();
            let mut options = minutes
                .iter()
                .map(|&n| {
                    if n == 0 {
                        crate::tr("Без таймера")
                    } else {
                        format!("{} {}", n, crate::tr("мин")).into()
                    }
                })
                .collect::<Vec<_>>();
            options.push(crate::tr("Свой срок…"));
            self.library
                .idle_picker
                .get_or_init(|| time_picker::TimePicker::new(cx))
                .row(
                    time_picker::Choices {
                        id: "idle-time",
                        label: "Блокировка при бездействии",
                        selected,
                        options,
                    },
                    pal,
                    cx,
                    |v| v.library.idle_picker.get_mut(),
                    move |v, i, w, cx| v.choose_idle(minutes.get(i).copied(), w, cx),
                )
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(field)
            .when_some(session::warning(cx), |d, error| {
                d.child(
                    div()
                        .px_2()
                        .text_color(rgb(pal.outline[3]))
                        .child(crate::tr(error)),
                )
            })
    }

    pub(super) fn lock_screen(
        &self,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let frozen = self.access.frozen.as_ref();
        let error = frozen.and_then(|state| state.error);
        let (detail, action) = match frozen {
            None => ("Сохраняю изменения…", None),
            Some(_) if self.access.writing => ("Сохраняю изменения…", None),
            Some(s) if s.pending.is_some() && error.is_none() => ("Сохраняю изменения…", None),
            Some(s) if s.pending.is_some() => (
                "Правки ещё не сохранены. Повторяю попытку каждые 10 секунд.",
                Some("Повторить сейчас"),
            ),
            Some(_) if error.is_some() => ("Не удалось открыть пространство.", Some("Открыть")),
            Some(s) if s.encrypted => (
                "Чтобы открыть пространство, введите пароль.",
                Some("Ввести пароль"),
            ),
            Some(_) => ("Защищённые заметки закрыты.", Some("Продолжить")),
        };
        div()
            .w(px(392.))
            .rounded_lg()
            .border_1()
            .border_color(rgb(pal.line))
            .bg(rgb(pal.panel))
            .shadow_md()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .text_color(rgb(pal.text))
            .text_size(px(13.))
            .child(title("Сеанс заблокирован"))
            .when(self.library.paused.is_some(),|card|card.child(div().child(crate::tr("Остался черновик заметки. Разблокируйте окно, чтобы сохранить или отменить ввод."))))
            .child(div().text_color(rgb(pal.muted)).child(crate::tr(detail)))
            .when_some(error, |card, message| {
                card.child(
                    div()
                        .text_color(rgb(if self.dark(w) { 0xffb09c } else { 0xb63420 }))
                        .child(crate::tr(message)),
                )
            })
            .when_some(action, |card, label| {
                card.child(
                    div().flex().justify_end().child(
                        filled_action("session-resume", pal)
                            .child(crate::tr(label))
                            .child(div().text_size(px(11.)).text_color(rgb(pal.muted))
                                .rounded_sm().border_1().border_color(rgb(pal.line)).px_1().child("Enter"))
                            .on_click(cx.listener(|v, _, w, cx| v.resume_session(w, cx))),
                    ),
                )
            })
            .into_any_element()
    }
}
