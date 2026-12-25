//! A single preview owns the snapshot, the native picker and its worker.
//! Scope changes invalidate consent. Dismissal cancels unpublished output.
use super::*;
use library_ui::{Command, Page};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use videron_map::{
    note_export::{Format, Source, Summary},
    save_layout::Layout,
};

#[derive(Clone, Copy)]
pub(super) enum Action {
    Open,
    Scope,
    Select(usize),
    Confirm,
    Pick(Format),
}

pub(super) struct Panel {
    pub source: Arc<Source>,
    pub index: usize,
    pub cursor: usize,
    pub scroll: UniformListScrollHandle,
    pub choosing: bool,
    pub consent: bool,
    pub busy: bool,
    pub done: Option<(PathBuf, Format, Summary)>,
    cancel: Arc<AtomicBool>,
}
impl Panel {
    fn folder(&self) -> &str {
        &self.source.folders()[self.index].id
    }
    pub fn summary(&self) -> Summary {
        self.source.folders()[self.index].summary()
    }
    pub fn enabled(&self) -> bool {
        !self.busy
            && !self.choosing
            && self.done.is_none()
            && self.summary().notes > 0
            && (!self.source.encrypted() || self.consent)
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release)
    }
}

impl MapView {
    pub(super) fn export_key(
        &mut self,
        k: &Keystroke,
        held: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(panel) = self.library.exporting.as_ref() else {
            return true;
        };
        let action = match k.key.as_str() {
            "escape" if panel.choosing => Command::Export(Action::Scope),
            "escape" => Command::Cancel,
            "enter" if !held && panel.done.is_some() => Command::Cancel,
            "enter" if !held && panel.choosing => Command::Export(Action::Select(panel.cursor)),
            "enter" if !held && panel.enabled() => Command::Export(Action::Pick(Format::Folder)),
            "space" if !held && panel.source.encrypted() => Command::Export(Action::Confirm),
            "up" | "down" if panel.choosing => {
                let next = if k.key == "up" {
                    panel.cursor.saturating_sub(1)
                } else {
                    (panel.cursor + 1).min(panel.source.folders().len() - 1)
                };
                if let Some(panel) = self.library.exporting.as_mut() {
                    panel.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
                    panel.cursor = next;
                    cx.notify()
                }
                return true;
            }
            _ => return true,
        };
        self.catalog_action(action, w, cx);
        true
    }

    pub(super) fn export_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.idx < FOLDERS || self.archive.version.is_some() {
            return;
        }
        if matches!(action, Action::Open) {
            self.open_catalog(cx);
            let Some(store) = &self.io.store else { return };
            let source = match store.export_source(&Layout::capture(&self.maps[FOLDERS..])) {
                Ok(s) => s,
                Err(e) => {
                    self.io.error = Some(e);
                    cx.notify();
                    return;
                }
            };
            let current = &self.maps[self.idx].id;
            let index = source
                .folders()
                .iter()
                .position(|f| f.id == *current)
                .unwrap_or_default();
            self.library.page = Page::Export;
            self.library.exporting = Some(Panel {
                source: Arc::new(source),
                index,
                cursor: index,
                scroll: Default::default(),
                choosing: false,
                consent: false,
                busy: false,
                done: None,
                cancel: Arc::default(),
            });
            self.focus.focus(w, cx);
            cx.notify();
            return;
        }
        let Some(panel) = &mut self.library.exporting else {
            return;
        };
        if panel.busy || panel.done.is_some() {
            return;
        }
        match action {
            Action::Open => (),
            Action::Scope => {
                panel.choosing = !panel.choosing;
                panel.cursor = panel.index;
                if panel.choosing {
                    panel
                        .scroll
                        .scroll_to_item(panel.index, ScrollStrategy::Nearest);
                }
            }
            Action::Select(i) if i < panel.source.folders().len() => {
                if panel.index != i {
                    panel.consent = false
                }
                panel.index = i;
                panel.choosing = false;
            }
            Action::Confirm if !panel.choosing && panel.source.encrypted() => {
                panel.consent = !panel.consent
            }
            Action::Pick(format) if panel.enabled() => {
                let ticket = session::epoch(cx);
                let cancel = Arc::clone(&panel.cancel);
                let picker = match format {
                    Format::Folder => {
                        let prompt = cx.prompt_for_paths(PathPromptOptions {
                            files: false,
                            directories: true,
                            multiple: false,
                            prompt: Some(crate::tr("Сохранить в эту папку")),
                        });
                        cx.spawn(async move |_, _| match prompt.await {
                            Ok(Ok(paths)) => Ok(paths.and_then(|mut items| items.pop())),
                            _ => Err("Не удалось выбрать папку"),
                        })
                    }
                    Format::Zip => {
                        let Ok(file) = panel.source.zip_name(panel.folder()) else {
                            return;
                        };
                        crate::import_ui::picker::save_zip(file, w, cx)
                    }
                };
                panel.busy = true;
                cx.spawn(async move |view, cx| {
                    let result = picker.await;
                    let _ = view.update(cx, |v, cx| {
                        if !session::valid(ticket, cx)
                            || cancel.load(Ordering::Acquire)
                            || v.shielded()
                        {
                            return;
                        }
                        let Some(panel) = v.library.exporting.as_mut() else {
                            return;
                        };
                        panel.busy = false;
                        match result {
                            Ok(Some(path)) => v.write_export(path, format, cx),
                            Ok(None) => (),
                            Err(e) => v.io.error = Some(e),
                        }
                        cx.notify()
                    });
                })
                .detach();
            }
            _ => (),
        }
        cx.notify()
    }
    pub(super) fn write_export(&mut self, path: PathBuf, format: Format, cx: &mut Context<Self>) {
        if !matches!(self.library.page, Page::Export)
            || self.io.blocked()
            || self.shielded()
            || session::pending(cx)
        {
            return;
        }
        let Some(panel) = self.library.exporting.as_mut().filter(|p| p.enabled()) else {
            return;
        };
        let source = Arc::clone(&panel.source);
        let scope = panel.folder().to_owned();
        let consent = panel.consent;
        let cancel = Arc::clone(&panel.cancel);
        let worker = Arc::clone(&cancel);
        let ticket = session::epoch(cx);
        panel.busy = true;
        self.io.error = None;
        let language = crate::language_ui::output_language();
        let task = cx.background_spawn(async move {
            let cancelled = || worker.load(Ordering::Acquire);
            let batch = source.build_localized(&scope, consent, &language, &cancelled)?;
            let target = batch.write(format, &path, &cancelled)?;
            Ok((target, format, *batch.summary()))
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx) || cancel.load(Ordering::Acquire) || v.shielded() {
                    return;
                }
                let Some(panel) = v.library.exporting.as_mut() else {
                    return;
                };
                panel.busy = false;
                match result {
                    Ok(done) => panel.done = Some(done),
                    Err(message) => v.io.error = Some(message),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
