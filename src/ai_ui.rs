//! Explicit copy only. A worker prepares the payload; the UI revalidates the
//! active session and the exact document before publishing it.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
#[cfg(windows)]
use videron_map::ai_copy;

const CONFIRM: &str = "В буфере заметка будет без шифрования. Нажмите ещё раз для копирования";
const WORKING: &str = "Готовлю заметку для ИИ…";

pub(super) struct Job {
    id: String,
    confirm: bool,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AiButton {
    Map,
    Note,
    Short,
    Icon,
}

impl MapView {
    pub(super) fn ai_button(
        &self,
        id: String,
        style: AiButton,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let editor = style != AiButton::Map;
        let wide = matches!(style, AiButton::Map | AiButton::Note);
        let compact = style == AiButton::Icon;
        let job = self.ai_job.as_ref().filter(|j| j.id == id);
        let label = match job {
            Some(j) if j.confirm => "Подтвердить",
            Some(_) => "Готовлю…",
            None if wide => "Копировать для ИИ",
            None => "Для ИИ",
        };
        let share = self.mcp_button(&id, editor, compact, p, cx);
        let copy = session_panel::password_control(if editor { "ed-ai" } else { "map-ai" }, p)
            .role(accesskit::Role::Button)
            .aria_label(crate::tr(if job.is_none() {
                "Копировать для ИИ"
            } else {
                label
            }))
            .when(compact, |b| b.w(px(30.)).px_0().flex_shrink_0())
            .when(wide || compact, |b| {
                if compact && job.is_some_and(|j| j.confirm) {
                    b.bg(rgb(p.selection()))
                        .child(library_tools::icon(library_tools::Icon::Check, p.accent()))
                } else if job.is_some_and(|j| !j.confirm) {
                    b.child(crate::activity::inline("ai-copy-progress", p).after(150))
                } else {
                    b.child(tab_icon::icon("lucide/sparkles", p.muted, 15.))
                }
            })
            .when(!compact, |b| b.child(crate::tr(label)))
            .tooltip(move |_, cx| {
                cx.new(move |_| {
                    library_tools::Hint(
                        "Копировать заметку, таблицы и рисунки без блоков учётных данных",
                        p,
                    )
                })
                .into()
            })
            .on_click(cx.listener(move |v, _, _, cx| v.copy_for_ai(&id, editor, cx)));
        div()
            .flex()
            .gap_1()
            .items_center()
            .child(copy)
            .children(share)
    }

    pub(super) fn cancel_ai(&mut self) {
        self.ai_job = None;
        if matches!(self.notice, Some(CONFIRM | WORKING)) {
            self.notice = None;
        }
    }

    pub(super) fn copy_for_ai(&mut self, id: &str, editor: bool, cx: &mut Context<Self>) {
        if self.shielded()
            || self.io.blocked()
            || session::pending(cx)
            || (editor && self.preview_id() != Some(id))
            || self
                .ai_job
                .as_ref()
                .is_some_and(|j| j.id == id && !j.confirm)
        {
            return;
        }
        if editor {
            self.commit_data_cell(cx);
        }
        let Some(store) = self.io.store.as_ref() else {
            return;
        };
        let private = store.protected(id);
        if private && (!editor || self.io.private.as_ref().is_none_or(|n| n.id() != id)) {
            self.notice = Some("Сначала разблокируйте заметку");
            cx.notify();
            return;
        }
        let confirm = (private || store.encrypted())
            && !self
                .ai_job
                .as_ref()
                .is_some_and(|j| j.id == id && j.confirm && self.notice == Some(CONFIRM));
        let cancelled = Arc::new(AtomicBool::new(false));
        self.ai_job = Some(Job {
            id: id.to_owned(),
            confirm,
            cancelled: cancelled.clone(),
        });
        cx.notify();
        if confirm {
            self.notice = Some(CONFIRM);
            cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(4))
                    .await;
                let _ = view.update(cx, |v, cx| {
                    if !cancelled.load(Ordering::Acquire) {
                        v.cancel_ai();
                        cx.notify();
                    }
                });
            })
            .detach();
            return;
        }
        let source = match store.copy_source(id, self.io.private.as_ref()) {
            Ok(source) => source,
            Err(e) => {
                self.ai_job = None;
                self.notice = Some(e);
                return;
            }
        };
        let ticket = session::epoch(cx);
        #[cfg(windows)]
        let generation = ai_copy::windows::generation();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let prepare_rich = crate::native_clipboard::supported(cx);
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let prepare_rich = cfg!(windows);
        let flag = cancelled.clone();
        let work = cx.background_spawn(async move {
            let result = source.prepare(prepare_rich, &|| flag.load(Ordering::Acquire));
            #[cfg(windows)]
            let result = result.map(|copy| {
                let native = ai_copy::windows::encode(&copy.text);
                (copy, native)
            });
            (source, result)
        });
        self.notice = Some(WORKING);
        cx.spawn(async move |view, cx| {
            let (source, result) = work.await;
            let _ = view.update(cx, |v, cx| {
                if cancelled.load(Ordering::Acquire) {
                    return;
                }
                let Some(job) = v.ai_job.take() else { return };
                cx.notify();
                if !session::valid(ticket, cx)
                    || v.shielded()
                    || v.io.blocked()
                    || (editor && v.preview_id() != Some(&job.id))
                {
                    v.cancel_ai();
                    return;
                }
                if !v
                    .io
                    .store
                    .as_ref()
                    .is_some_and(|s| source.current(s, v.io.private.as_ref()))
                {
                    v.notice = Some("Заметка изменилась. Повторите копирование");
                    return;
                }
                let payload = match result {
                    Ok(p) => p,
                    Err(e) => {
                        v.notice = Some(e);
                        return;
                    }
                };
                #[cfg(windows)]
                let (payload, native) = payload;
                #[cfg(not(windows))]
                let mut payload = payload;
                #[cfg(feature = "screenshots")]
                let test = v.ai_test.is_some();
                #[cfg(not(feature = "screenshots"))]
                let test = false;
                let rich = if test {
                    payload.html.is_some()
                } else {
                    #[cfg(windows)]
                    match ai_copy::windows::publish(&native, payload.html.as_deref(), generation) {
                        Ok(rich) => rich,
                        Err(e) => {
                            v.notice = Some(e);
                            return;
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        // Transfer the prepared projection, not the editor document.
                        // A large X11 selection can now own both buffers without cloning.
                        let rich = payload.html.is_some();
                        if !crate::editor::write_selection(
                            std::mem::take(&mut payload.text),
                            payload.html.take(),
                            cx,
                        ) {
                            v.notice = Some("Буфер обмена недоступен. Повторите копирование");
                            return;
                        }
                        rich
                    }
                };
                let partial =
                    payload.images + payload.drawings > if rich { payload.embedded } else { 0 };
                v.notice = Some(match (payload.redacted > 0, partial) {
                    (true, true) => {
                        "Скопировано без учётных данных. Часть иллюстраций передана текстом"
                    }
                    (true, false) => "Скопировано для ИИ без учётных данных",
                    (_, true) => "Скопировано для ИИ. Часть иллюстраций передана текстом",
                    _ => "Заметка скопирована для ИИ",
                });
                #[cfg(feature = "screenshots")]
                if let Some(test) = &mut v.ai_test {
                    test.push(payload);
                }
            });
        })
        .detach();
    }
}
