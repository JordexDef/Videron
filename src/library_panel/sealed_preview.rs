//! Disposable, read-only view. No editor, map lease or remembered key is created.
use super::*;
use std::sync::Arc;
use videron_map::storage::SharedConflict;
use zeroize::Zeroizing;

pub(crate) struct Form {
    pub(crate) remote: bool,
    pub(crate) input: Entity<ink_text::CaptionInput>,
    pub(crate) busy: bool,
    pub(crate) error: Option<&'static str>,
    pub(crate) text: Option<Zeroizing<String>>,
    step: SharedConflict,
    request: Arc<()>,
}

impl Form {
    pub(crate) fn matches(&self, c: &SharedConflict) -> bool {
        self.step.same_step(c)
    }
}

pub(super) fn control(
    c: &SharedConflict,
    remote: bool,
    busy: bool,
    p: Palette,
    cx: &mut Context<MapView>,
) -> Option<crate::session_panel::Control> {
    if busy || !c.can_preview(remote) {
        return None;
    }
    let id = if remote {
        "compare-show-remote"
    } else {
        "compare-show-local"
    };
    Some(
        session_panel::password_control(id, p)
            .on_click(cx.listener(move |v, _, w, cx| v.show_sealed_preview(remote, w, cx)))
            .child(crate::tr("Показать содержимое")),
    )
}

impl MapView {
    pub(crate) fn show_sealed_preview(
        &mut self,
        remote: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shielded()
            || session::pending(cx)
            || self.io.shared.busy
            || !self.access.menu
            || !matches!(self.library.page, Page::Sync)
        {
            return;
        }
        let Some(step) = self
            .io
            .shared
            .conflict
            .as_ref()
            .filter(|c| c.can_preview(remote))
            .cloned()
        else {
            return;
        };
        let input = cx.new(ink_text::CaptionInput::password);
        input.focus_handle(cx).focus(w, cx);
        self.library.sealed_preview = Some(Form {
            remote,
            input,
            busy: false,
            error: None,
            text: None,
            step,
            request: Arc::new(()),
        });
        cx.notify();
    }

    pub(crate) fn hide_sealed_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.library.sealed_preview = None;
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(crate) fn submit_sealed_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shielded()
            || session::pending(cx)
            || self.io.shared.busy
            || !self.access.menu
            || !matches!(self.library.page, Page::Sync)
        {
            return;
        }
        let Some(form) = self.library.sealed_preview.as_mut() else {
            return;
        };
        if form.busy || form.text.is_some() {
            return;
        }
        if !self
            .io
            .shared
            .conflict
            .as_ref()
            .is_some_and(|c| c.same_step(&form.step))
        {
            self.hide_sealed_preview(w, cx);
            return;
        }
        let pass = form.input.update(cx, |field, _| field.take_password());
        if pass.is_empty() {
            form.error = Some("Введите пароль");
            form.input.focus_handle(cx).focus(w, cx);
            cx.notify();
            return;
        }
        form.busy = true;
        form.error = None;
        let (step, remote, request) = (form.step.clone(), form.remote, form.request.clone());
        let ticket = session::epoch(cx);
        let work = cx.background_spawn(async move { step.unlock_preview(remote, &pass) });
        let window = w.window_handle();
        self.focus.focus(w, cx);
        cx.spawn(async move |view, cx| {
            let result = work.await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |v, cx| {
                    let Some(form) = v.library.sealed_preview.as_ref() else {
                        return;
                    };
                    if !Arc::ptr_eq(&form.request, &request) {
                        return;
                    }
                    if !session::valid(ticket, cx)
                        || v.shielded()
                        || !v.access.menu
                        || !matches!(v.library.page, Page::Sync)
                        || !v
                            .io
                            .shared
                            .conflict
                            .as_ref()
                            .is_some_and(|c| c.same_step(&form.step))
                    {
                        v.library.sealed_preview = None;
                        cx.notify();
                        return;
                    }
                    let form = v.library.sealed_preview.as_mut().unwrap();
                    form.busy = false;
                    match result {
                        Ok(text) => form.text = Some(text),
                        Err(error) => {
                            form.error = Some(error);
                            form.input.focus_handle(cx).focus(w, cx);
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn preview_panel(
        &self,
        w: &Window,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let form = self.library.sealed_preview.as_ref()?;
        if self.shielded()
            || session::pending(cx)
            || !self
                .io
                .shared
                .conflict
                .as_ref()
                .is_some_and(|c| c.same_step(&form.step))
        {
            return None;
        }
        let title = if !form.remote {
            "На этом компьютере"
        } else if self.library.server.transfer.link.is_some() {
            "С сервера"
        } else {
            "Из общей папки"
        };
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading().child(crate::tr(title)))
            .child(sub(p).child(crate::tr(
                "Только для просмотра. После закрытия снова понадобится пароль.",
            )));
        let mut footer = row()
            .child(
                session_panel::password_control("compare-preview-close", p)
                    .child(crate::tr("К сравнению"))
                    .on_click(cx.listener(|v, _, w, cx| v.hide_sealed_preview(w, cx))),
            )
            .child(div().flex_1());
        if let Some(content) = &form.text {
            panel = panel.child(
                div()
                    .id("compare-unlocked")
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .bg(rgb(p.active))
                    .p_2()
                    .rounded_md()
                    .child(if content.trim().is_empty() {
                        crate::tr("Нет текста для просмотра")
                    } else {
                        content.as_str().to_owned().into()
                    }),
            );
        } else if form.busy {
            footer = footer
                .child(crate::activity::inline("compare-unlocking", p))
                .child(sub(p).child(crate::tr("Проверяю пароль…")));
        } else {
            panel = panel
                .child(sub(p).child(crate::tr("Пароль заметки")))
                .child(field_box(&form.input, w, p, cx))
                .when_some(form.error, |d, e| {
                    d.child(sub(p).text_color(rgb(danger(p))).child(crate::tr(e)))
                });
            footer = footer.child(
                session_panel::password_control("compare-preview-open", p)
                    .child(crate::tr("Показать содержимое"))
                    .on_click(cx.listener(|v, _, w, cx| v.submit_sealed_preview(w, cx))),
            );
        }
        Some(panel.child(footer))
    }
}
