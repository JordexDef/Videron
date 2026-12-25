//! No credential text is kept by the notification or its timer. Replacing
//! the last attempt drops its task, including on a second click of the same key.
use super::*;
use crate::editor_widgets::plain::{CONFIRMATION, Outcome};

pub(super) struct Feedback {
    pub row: usize,
    pub entry: usize,
    pub key: &'static str,
    pub outcome: Outcome,
    _timer: Option<Task<()>>,
}

impl Feedback {
    pub(super) fn message(&self) -> &'static str {
        match self.outcome {
            Outcome::Failed => "Не удалось скопировать",
            #[cfg(not(windows))]
            Outcome::Unconfirmed => "Копирование не подтверждено",
            Outcome::Copied => match self.key {
                "login" => "Логин скопирован",
                "password" => "Пароль скопирован",
                _ => "Логин и пароль скопированы",
            },
        }
    }

    pub(super) fn success(&self) -> bool {
        self.outcome == Outcome::Copied
    }
}

impl Editor {
    // Called only by the login/password/pair buttons, never on a focus,
    // keyboard navigation or pointer-down event.
    fn copy_secret(
        &mut self,
        row: usize,
        entry: usize,
        key: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.private || session::pending(cx) {
            return;
        }
        self.hide_secret(cx);
        let Some(value) = self
            .doc
            .body
            .get(row)
            .and_then(|b| copy_value(&b["entries"][entry], key))
        else {
            return;
        };
        // Suppressing blur on mouse-down kept the intended button in place.
        // Leave the edited row only now, after resolving this click.
        if !self.widgets.field.as_ref().is_some_and(|f| {
            f.row == row && matches!(f.slot, Slot::Login { entry: i, .. } if i == entry)
        }) {
            self.widgets.field = None;
            self.focus.focus(w, cx);
            let at = crate::editor_doc::Pos { row, byte: 0 };
            self.doc.select(at, at);
        }
        let outcome = self.widgets.write_plain(value, cx);
        let state = &mut self.widgets.credentials;
        state.feedback = None;
        let timer = (outcome == Outcome::Copied).then(|| {
            let delay = cx.background_executor().timer(CONFIRMATION);
            cx.spawn(async move |owner, cx| {
                delay.await;
                let _ = owner.update(cx, |v, cx| {
                    v.widgets.credentials.feedback = None;
                    cx.notify();
                });
            })
        });
        state.feedback = Some(Feedback {
            row,
            entry,
            key,
            outcome,
            _timer: timer,
        });
        cx.notify();
    }

    pub(super) fn copy_control(
        &self,
        row: usize,
        entry: usize,
        key: &'static str,
        enabled: bool,
        p: Palette,
        cx: &Context<Self>,
    ) -> crate::session_panel::Control {
        let label = match key {
            "login" => "Скопировать логин",
            "password" => "Скопировать пароль",
            _ => "Скопировать логин:пароль",
        };
        let state = &self.widgets.credentials;
        let copied = state
            .feedback
            .as_ref()
            .is_some_and(|f| (f.row, f.entry, f.key) == (row, entry, key) && f.success());
        let button = control(key, p, false)
            .w(px(if key == "pair" { 34. } else { 26. }))
            .h(px(26.))
            .px_0()
            .flex_shrink_0()
            .role(accesskit::Role::Button)
            .aria_label(crate::tr(label))
            .tooltip(move |_, cx| cx.new(|_| Hint(label, p)).into())
            .text_size(px(12.))
            .text_color(rgb(if copied { p.outline[2] } else { p.muted }))
            .when(!enabled, |d| d.invisible())
            .child(if copied {
                "✓"
            } else if key == "pair" {
                "a:b"
            } else {
                "⧉"
            })
            .on_mouse_down(MouseButton::Left, keep_focus)
            .on_click(cx.listener(move |v, _, w, cx| v.copy_secret(row, entry, key, w, cx)));
        state.target(button, row, entry, key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn only_a_confirmed_write_gets_a_check_mark() {
        let mut f = Feedback {
            row: 1,
            entry: 2,
            key: "pair",
            outcome: false.into(),
            _timer: None,
        };
        assert!(!f.success());
        assert_eq!(f.message(), "Не удалось скопировать");
        f.outcome = true.into();
        assert!(f.success());
        assert_eq!(f.message(), "Логин и пароль скопированы");
        assert_eq!(CONFIRMATION.as_millis(), 1400);
    }
}
