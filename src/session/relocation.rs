//! Move the *saved local* document, including unpublished changes. Opening
//! a server project from scratch would silently change its offline base.
use super::*;
use videron_map::sync_server::{
    Error,
    project::{self, Cancel},
};

fn move_error(error: Error) -> &'static str {
    match error {
        Error::NotEmpty => "Папка занята. Выберите пустую папку.",
        Error::Cancelled => "Перенос отменён",
        Error::Corrupt => {
            "Не удалось проверить историю. Дождитесь загрузки всех файлов и повторите перенос."
        }
        _ => error.message(),
    }
}

impl MapView {
    pub(crate) fn can_move_inline(&self) -> bool {
        self.io.store.as_ref().is_some_and(|s| {
            s.library()
                && self
                    .library
                    .profile
                    .as_ref()
                    .is_some_and(|p| p.active() == s.path() && p.personal() == s.path())
        })
    }

    pub(crate) fn can_relocate(&self) -> bool {
        self.io.store.as_ref().is_some_and(|s| {
            !s.library()
                && s.shared_folder()
                && s.path().ends_with("Videron.space")
                && self
                    .library
                    .profile
                    .as_ref()
                    .is_some_and(|p| p.active() == s.path())
        })
    }

    pub(crate) fn reveal_working_file(&mut self, cx: &mut Context<Self>) {
        let (Some(profile), Some(store)) = (self.library.profile.clone(), &self.io.store) else {
            return;
        };
        let source = store.path().to_owned();
        let ticket = epoch(cx);
        let check = cx.background_spawn(async move {
            let path = profile.resolve(&source);
            (source, path)
        });
        cx.spawn(async move |view, cx| {
            let (source, result) = check.await;
            let _ = view.update(cx, |v, cx| {
                if !valid(ticket, cx)
                    || !v.access.menu
                    || v.shielded()
                    || v.io.store.as_ref().is_none_or(|s| s.path() != source)
                {
                    return;
                }
                match result {
                    Ok(file) => cx.reveal_path(&file),
                    Err(message) => {
                        v.io.error = Some(message);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(crate) fn relocate_workspace(
        &mut self,
        source: PathBuf,
        folder: PathBuf,
        cx: &mut Context<Self>,
    ) {
        if self.shielded() || pending(cx) || self.io.blocked() || self.io.closing {
            return;
        }
        let inline = self.can_move_inline();
        if !(inline || self.can_relocate())
            || self.io.store.as_ref().is_none_or(|s| s.path() != source)
        {
            self.io.error = Some(Error::Changed.message());
            cx.notify();
            return;
        }
        self.commit_data_cell(cx);
        if self.io.auto.running {
            self.after_write(autosave::AfterWrite::Relocate(source, folder), cx);
            return;
        }
        if self.io.private.is_some()
            || self.io.shared.busy
            || self.io.shared.conflict.is_some()
            || self.io.shared.waiting.is_some()
            || self.library.server.transfer.busy
            || self.library.cleanup_pending
            || self.library.server.form.job.is_some()
            || self.access.writing
            || self.archive.version.is_some()
        {
            self.io.error = Some(if self.io.private.is_some() {
                "Закройте защищённую заметку перед переносом"
            } else {
                "Завершите сверку и проверку пространства перед переносом"
            });
            cx.notify();
            return;
        }

        let password = if inline && self.io.store.as_ref().is_some_and(|s| s.encrypted()) {
            let input = self.library.move_password.as_ref();
            let pass = input.map(|input| {
                input.update(cx, |field, cx| {
                    cx.notify();
                    field.take_password()
                })
            });
            if pass.as_ref().is_none_or(|p| p.is_empty()) {
                self.io.error = Some("Введите текущий пароль библиотеки");
                cx.notify();
                return;
            }
            pass
        } else {
            None
        };
        self.stop_mcp();
        self.cancel_drag();
        self.finish_board();
        self.flush_current_view(cx);
        // Committing a CSV cell can change the store. Only now is its
        // snapshot in step with the map and the autosave queue.
        let (Some(mut profile), Some(mut store)) =
            (self.library.profile.clone(), self.io.store.clone())
        else {
            return;
        };
        let layout = Layout::capture(&self.maps[FOLDERS..]);
        let changed = store.changed(&layout) || self.io.auto.dirty();
        let ticket = epoch(cx);
        let current_device = device(cx);
        let cancel = Cancel::default();
        self.access.relocating = Some(cancel.clone());
        self.access.relocation_pulse = Some(server_projects::progress_task(cx, |v| {
            v.access.relocating.as_ref()
        }));
        self.access.writing = true;
        self.io.error = None;
        self.io.busy = Some(if inline {
            "Переношу пространство в папку…"
        } else {
            "Переношу проект и историю…"
        });
        let task = cx.background_spawn(async move {
            let mut saved = None;
            let mut status = device_ui::Status::default();
            let result = (|| {
                if changed {
                    saved = Some(store.flush(&layout)?);
                }
                let (opened, link) = if inline {
                    let opened = store.move_inline(
                        &mut profile,
                        &layout,
                        &folder,
                        password.as_ref().map(|p| p.as_str()),
                        &|| cancel.stopped(),
                    )?;
                    (opened, None)
                } else {
                    project::relocate(&mut profile, &store, &layout, &folder, &cancel)
                        .map_err(move_error)?
                };
                if let Some(d) = current_device.as_ref()
                    && let Ok(target) = opened.store.current_file_target()
                {
                    status = device_ui::Status::lookup(d, target);
                }
                Ok::<_, &'static str>((opened, link))
            })();
            (store, saved, profile, result, status)
        });
        cx.spawn(async move |view, cx| {
            let (store, saved, profile, result, status) = task.await;
            let _ = view.update(cx, |v, cx| {
                v.io.busy = None;
                v.access.relocating = None;
                v.access.relocation_pulse = None;
                let active = valid(ticket, cx) && !v.shielded();
                if let Some(history) = saved {
                    // Failure to move must not invalidate a successful save.
                    v.io.store = Some(store.clone());
                    v.io.auto.reset(v.board.revision(), true);
                    if active {
                        v.archive.reset_for_document(history);
                    }
                }
                match result {
                    Ok((opened, link)) => {
                        let dest = opened.store.path().to_owned();
                        v.library.profile = Some(profile);
                        v.access.recent.retain(|(p, _)| p != &source && p != &dest);
                        v.copy_views_to(&opened.store);
                        if !active {
                            v.access.committed = Some((dest, opened.store.encrypted()));
                            v.io.device.file = status;
                        } else {
                            let warning = opened.store.recovery_warning();
                            if inline {
                                let key = store
                                    .access()
                                    .filter(|k| device(cx).is_none_or(|d| d.allowed(&k.target())));
                                v.access.recent.insert(0, (source.clone(), key));
                            }
                            let tabs = v.take_tab_state();
                            let note = v.preview_id().map(str::to_owned);
                            if let Some(name) = v.access.restored_names.remove(&source) {
                                v.access.restored_names.insert(dest, name);
                            }
                            v.access.menu = false;
                            v.library.clear_form();
                            v.io.dismiss();
                            v.install_file(opened, note.as_deref(), cx);
                            v.restore_tab_state(tabs);
                            if let Some(id) = store.active() {
                                v.undo_sessions.forget_project(&store, id);
                                v.quick.forget_project(&store, id);
                            } else {
                                v.undo_sessions.forget_file(&source);
                                v.quick.forget_file(&source);
                            }
                            v.file_ready(status, false, cx);
                            // The connected account may belong to another
                            // server with the same project ID.
                            let state = &mut v.library.server;
                            if let Some(slot) =
                                state.links.iter_mut().find(|old| old.path() == source)
                                && let Some(link) = link
                            {
                                *slot = link.clone();
                                state.visit = None;
                                if state.permits(&link) {
                                    state.transfer.link = Some(link);
                                }
                            }
                            v.notice = warning.or(Some(if inline {
                                "Пространство перенесено в папку"
                            } else {
                                "Рабочая папка изменена · Старая копия осталась на диске"
                            }));
                        }
                    }
                    Err(message) if active => {
                        v.io.error = Some(message);
                    }
                    _ => {}
                }
                v.wrote(cx);
                if active && !v.access.menu {
                    v.poll_project(false, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }
}
