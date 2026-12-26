use super::*;
use crate::server_projects::Action as ProjectAction;
#[path = "server_audit_panel.rs"]
mod audit;
#[path = "server_devices_panel.rs"]
mod devices;
#[path = "server_management_panel.rs"]
mod management;
use videron_map::sync_server::Error;

pub(super) fn switch(
    id: &'static str,
    cmd: Command,
    label: &'static str,
    enabled: bool,
    p: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    button_for(id, cmd, p, cx)
        .role(accesskit::Role::CheckBox)
        .accessibility_id(id)
        .aria_label(crate::tr(label))
        .aria_toggled(enabled.into())
        .justify_start()
        .child(
            div()
                .size(px(16.))
                .flex_shrink_0()
                .rounded(px(4.))
                .border_1()
                .flex()
                .items_center()
                .justify_center()
                .border_color(rgb(if enabled { p.text } else { p.muted }))
                .when(enabled, |d| {
                    d.bg(rgb(p.text)).child(icon(Symbol::Check, p.bg))
                }),
        )
        .child(crate::tr(label))
}
fn password_label(protected: Option<bool>) -> &'static str {
    match protected {
        Some(true) => "Установлен",
        Some(false) => "Не задан",
        None => "Не подтверждено",
    }
}

fn working_copy_details(
    state: &server_ui::State,
    store: &videron_map::storage::Store,
    p: Palette,
) -> Div {
    let transfer = &state.transfer;
    let local = store.encrypted();
    // A project may have become protected while this client was offline.
    // Only show a definite remote state after confirmation for this link.
    let remote = if !state.online() {
        None
    } else if transfer.error == Some(Error::Protected) {
        Some(true)
    } else if transfer.error.is_none() && transfer.last_success_ms.is_some() {
        Some(local)
    } else {
        None
    };
    let cell = |caption: &'static str, protected| {
        sub(p)
            .child(crate::tr(caption))
            .child(" · ")
            .child(crate::tr(password_label(protected)))
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .when_some(transfer.last_success_ms, |d, time| {
            d.child(sub(p).child(crate::tr_format(
                "Последняя успешная сверка · {time}",
                &[("time", &crate::backup_ui::date(time))],
            )))
        })
        .child(
            sub(p)
                .font_weight(FontWeight::SEMIBOLD)
                .child(crate::tr("Пароль пространства")),
        )
        .child(
            row()
                .flex_wrap()
                .justify_between()
                .child(cell("На компьютере", Some(local)))
                .child(cell("На сервере", remote)),
        )
}

impl MapView {
    pub(super) fn server_panel(&self, w: &Window, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.library.server;
        let mut body = div().flex().flex_col().gap_3();
        let good = if p.bg == DARK.bg { 0x98d6a7 } else { 0x23693d };
        if let Some(panel) = &state.devices {
            return self.device_panel(panel, w, p, good, cx);
        }
        if let Some(job) = &state.form.job {
            let plan = job.history_progress();
            let done = plan.done;
            let total = plan.data_files + plan.versions;
            let locale = self.library.language.locale();
            return body
                .child(
                    row()
                        .when(total == 0, |d| {
                            d.child(crate::activity::opening("project-progress", p))
                        })
                        .child(heading().child(crate::activity::status(state.form.status))),
                )
                .when(total > 0, |d| {
                    d.child(crate::activity::transfer_progress(
                        p,
                        good,
                        done,
                        total,
                        "Файлы истории проекта",
                        row()
                            .flex_wrap()
                            .justify_between()
                            .child(crate::tr_format(
                                "Версии проекта · {count}",
                                &[(
                                    "count",
                                    &crate::language_ui::grouped_count(plan.versions, locale),
                                )],
                            ))
                            .child(crate::tr_format(
                                "Файлы данных · {count}",
                                &[(
                                    "count",
                                    &crate::language_ui::grouped_count(plan.data_files, locale),
                                )],
                            )),
                    ))
                })
                .child(sub(p).child(crate::tr(if state.form.sending {
                    "При остановке созданный проект и уже переданные файлы останутся на сервере."
                } else {
                    "Остановка не отменяет уже выполненные действия."
                })))
                .child(
                    row().justify_end().child(
                        button_for("project-stop", Command::ServerBack, p, cx)
                            .child(crate::tr("Остановить")),
                    ),
                );
        }
        if let Some(panel) = &state.form.panel {
            return self.project_panel(panel, w, p, cx);
        }
        if let Some(panel) = &state.audit {
            return self.audit_panel(panel, p, cx);
        }
        if let Some(id) = &state.form.confirm {
            let project = state
                .projects()
                .iter()
                .find(|p| p.id == *id)
                .map_or_else(|| crate::tr_owned("Проект"), |p| p.name.clone());
            let store = self.io.store.as_ref().unwrap();
            let space = store.current_space();
            return body.child(heading().child(crate::tr("Опубликовать пространство?")))
                .child(sub(p).child(crate::tr_format("На сервере проект «{project}» пуст.", &[("project", &project)])))
                .child(divider(p))
                .child(row().child(icon(Symbol::Layers,p.muted)).child(div().flex_1().truncate().child(space.name))
                    .child(sub(p).child(crate::tr_format("Заметок — {count}", &[("count", &space.notes.to_string())]))))
                .when_some(state.form.folder.as_ref(), |d, folder| d.child(sub(p).truncate().text_ellipsis_middle().child(folder.display().to_string())))
                .child(sub(p).child(crate::tr(if store.shared_folder() && !state.links.iter().any(|l|l.matches(store)){
                    "При первой публикации сохранятся до 64 последних версий, включая удалённые записи. Для длинной истории создадим отдельную копию."
                }else{
                    "Создадим отдельную рабочую копию этого пространства и откроем её. Оригинал останется на компьютере. Другие пространства и расширения не отправятся."
                })))
                .child(sub(p).text_color(rgb(if store.encrypted(){good}else{danger(p)})).child(crate::tr(if store.encrypted(){
                    "Копия сохранит защиту тем же паролем."
                }else{
                    "У пространства нет пароля. Сервер получит его в открытом виде. Отдельно защищённые заметки останутся зашифрованными."
                })))
                .when_some(state.form.error, |d,e| d.child(sub(p).text_color(rgb(danger(p))).child(crate::tr(e.message()))))
                .child(row().justify_between().child(button_for("project-back",Command::ServerBack,p,cx).child(crate::tr("Назад")))
                    .child(button_for("project-empty",Command::Project(ProjectAction::StartEmpty),p,cx).child(crate::tr("Начать с нуля")))
                    .child(primary("project-publish",Command::ServerPublish,p,cx).child(crate::tr("Опубликовать"))));
        }
        if let Some(access) = &state.access {
            body = body.child(
                row()
                    .gap_2()
                    .child(if state.busy {
                        crate::activity::inline("server-refresh-progress", p).into_any_element()
                    } else {
                        icon(Symbol::Server, p.muted).into_any_element()
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(access.origin().trim_start_matches("https://").to_owned()),
                    )
                    .child(
                        sub(p)
                            .text_color(rgb(if state.online() { good } else { p.muted }))
                            .child(crate::tr(state.status())),
                    ),
            );
            if let Some(c) = &state.live {
                let details = crate::tr("Параметры подключения");
                body = body
                    .child(
                        row()
                            .justify_between()
                            .child(
                                crate::accessible_button(
                                    button_for("server-details", Command::ServerDetails, p, cx),
                                    "server-details",
                                    details.clone(),
                                )
                                .aria_expanded(state.details)
                                .min_w_0()
                                .child(div().truncate().child(details))
                                .child(if state.details {
                                    "⌃"
                                } else {
                                    "⌄"
                                }),
                            )
                            .child(
                                button_for(
                                    "server-devices",
                                    Command::Device(server_ui::DeviceAction::Open),
                                    p,
                                    cx,
                                )
                                .flex_shrink_0()
                                .child(icon(Symbol::Computer, p.muted))
                                .child(crate::tr("Устройства"))
                                .child(icon(Symbol::Chevron, p.muted)),
                            ),
                    )
                    .when(state.details, |d| {
                        let mode = crate::tr(if access.tunnel() {
                            "Туннель WebSocket"
                        } else {
                            "Напрямую"
                        });
                        let exchange = if c.tls.exchange.is_empty() {
                            crate::tr_owned("не определён")
                        } else {
                            c.tls.exchange.clone()
                        };
                        d.child(
                            sub(p).child(format!("{mode}  ·  {}  ·  {exchange}", c.tls.version)),
                        )
                    })
                    // Always show a fallback or unconfirmed exchange, even when collapsed.
                    .when(
                        state.details || !c.tls.hybrid || c.tls.exchange.is_empty(),
                        |d| {
                            d.child(sub(p).child(crate::tr(if c.tls.exchange.is_empty() {
                                "Обмен ключами не подтверждён"
                            } else if c.tls.hybrid {
                                "Постквантовый обмен ключами подтверждён"
                            } else {
                                "Классический обмен ключами"
                            })))
                        },
                    )
                    .when(!state.busy && (state.details || state.strict), |d| {
                        d.child(switch(
                            "server-policy",
                            Command::ServerStrict,
                            "Требовать постквантовый обмен",
                            state.strict,
                            p,
                            cx,
                        ))
                    })
                    .child(divider(p))
                    .child(
                        row()
                            .justify_between()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(crate::tr("Проекты на сервере")),
                            )
                            .when(c.catalog && access.can_edit_catalog(), |d| {
                                d.child(
                                    button_for(
                                        "new-server-project",
                                        Command::Project(ProjectAction::New),
                                        p,
                                        cx,
                                    )
                                    .child(icon(Symbol::Plus, p.text))
                                    .child(crate::tr("Новый проект")),
                                )
                            }),
                    );
                let mut list = div()
                    .id("server-projects")
                    .flex()
                    .flex_col()
                    .max_h(px(154.))
                    .overflow_y_scroll()
                    .bg(rgb(p.bg))
                    .border_1()
                    .border_color(rgb(p.line))
                    .rounded_md()
                    .py_1();
                let t = &state.transfer;
                for (i, project) in state.projects().iter().enumerate() {
                    let active = t.link.as_ref().is_some_and(|l| l.id() == project.id);
                    let retry = active && self.io.auto.error.is_some();
                    let open = button_for(
                        ("open-project", i),
                        if active {
                            Command::ServerSync
                        } else {
                            Command::ServerProject(project.id.clone())
                        },
                        p,
                        cx,
                    )
                    .h(px(34.))
                    .flex_shrink_0()
                    .min_w_0()
                    .flex_1()
                    .px_2()
                    .child(icon(
                        if active {
                            Symbol::Check
                        } else {
                            Symbol::Layers
                        },
                        if active { good } else { p.muted },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(project.name.clone()),
                    )
                    .child(
                        sub(p).child(crate::tr(if retry {
                            "Повторить отправку"
                        } else if active {
                            "Сверить"
                        } else if state
                            .links
                            .iter()
                            .any(|l| l.id() == project.id && l.paused())
                        {
                            "Возобновить"
                        } else {
                            "Открыть"
                        })),
                    )
                    .child(icon(Symbol::Chevron, p.muted));
                    #[cfg(feature = "screenshots")]
                    let open = open.when(retry, |d| {
                        crate::library_checks::watch_filter(d.relative(), "server-retry")
                    });
                    list = list.child(
                        row().gap_1().px_1().flex_shrink_0().child(open).child(
                            button_for(
                                ("manage-project", i),
                                Command::Project(ProjectAction::Settings(project.id.clone())),
                                p,
                                cx,
                            )
                            .child(icon(Symbol::Tune, p.muted))
                            .tooltip(move |_, cx| {
                                cx.new(move |_| crate::library_tools::Hint("Настройки проекта", p))
                                    .into()
                            }),
                        ),
                    );
                }
                if state.projects().is_empty() {
                    list = list.child(
                        sub(p)
                            .p_2()
                            .child(crate::tr("На сервере пока нет проектов")),
                    );
                }
                body = body.child(list).child(
                    button_for(
                        "server-audit",
                        Command::Audit(server_ui::audit::Action::Open),
                        p,
                        cx,
                    )
                    .justify_start()
                    .child(icon(Symbol::List, p.muted))
                    .child(crate::tr("Ревизия сервера"))
                    .child(div().flex_1())
                    .child(icon(Symbol::Chevron, p.muted)),
                );
                if !access.can_edit_catalog() {
                    body = body.child(sub(p).child(crate::tr(
                        "Для управления проектами войдите с паролем сервера.",
                    )));
                } else if !c.catalog {
                    body = body.child(sub(p).child(crate::tr(
                        "Для нескольких проектов нужен Videron Sync 0.46 или новее.",
                    )));
                }
            }
            let t = &state.transfer;
            if let Some(store) = self.io.store.as_ref()
                && let Some(link) = state
                    .links
                    .iter()
                    .find(|l| l.matches(store))
                    .or_else(|| t.link.as_ref().filter(|l| l.matches(store)))
            {
                let active = state.permits(link);
                let automatic = state.automatic.enabled(link.path());
                body = body
                    .child(
                        row()
                            .justify_between()
                            .child(
                                row()
                                    .when(
                                        t.busy && t.error.is_none() && !self.server_delivered(),
                                        |d| {
                                            d.child(
                                                crate::activity::inline("delivery-progress", p)
                                                    .after(150),
                                            )
                                        },
                                    )
                                    .text_color(rgb(if self.server_delivered() {
                                        good
                                    } else {
                                        p.text
                                    }))
                                    .child(crate::tr(if active {
                                        self.delivery_label()
                                    } else {
                                        "Обмен приостановлен"
                                    })),
                            )
                            .when(state.online() && t.link.is_some() && active, |d| {
                                d.child(
                                    button_for("pause-project", Command::ServerPause, p, cx)
                                        .child(crate::tr("Приостановить")),
                                )
                            })
                            .when(state.online() && !active, |d| {
                                let action = if link.paused() {
                                    Command::ServerProject(link.id().to_owned())
                                } else {
                                    Command::ServerResume
                                };
                                d.child(button_for("resume-project", action, p, cx).child(
                                    crate::tr(if automatic {
                                        "Возобновить"
                                    } else {
                                        "Подключиться"
                                    }),
                                ))
                            }),
                    )
                    .child(
                        sub(p)
                            .truncate()
                            .text_ellipsis_middle()
                            .child(link.path().to_string_lossy().to_string()),
                    )
                    .child(switch(
                        "project-auto",
                        Command::ServerAutomatic,
                        "Подключаться при открытии этой копии",
                        automatic,
                        p,
                        cx,
                    ))
                    .when(!automatic && !link.paused(), |d| {
                        d.child(sub(p).child(crate::tr(if active {
                            "Обмен включён до выхода из пространства"
                        } else {
                            "Подключение вручную до выхода из пространства"
                        })))
                    })
                    .when(active, |d| d.child(working_copy_details(state, store, p)))
                    .when(state.online() && self.backup_link().is_some(), |d| {
                        d.child(
                            row().child(
                                button_for(
                                    "project-backups",
                                    Command::Backup(backup_ui::Action::Open),
                                    p,
                                    cx,
                                )
                                .child(icon(Symbol::Server, p.muted))
                                .child(crate::tr("Резервные копии…")),
                            ),
                        )
                    })
                    .when(
                        self.io.shared.conflict.is_some() || self.io.shared.waiting.is_some(),
                        |d| {
                            d.child(
                                button_for("project-changes", Command::Sync, p, cx)
                                    .child(crate::tr("Сравнить изменения")),
                            )
                        },
                    );
            }
            if state.online() {
                if t.error == Some(Error::Protected) {
                    body = body.child(
                        primary(
                            "server-adopt",
                            Command::Shield(space_protection::Action::Open),
                            p,
                            cx,
                        )
                        .child(crate::tr("Ввести пароль пространства…")),
                    );
                }
                if let Some(e) = state.form.error.or(t.error) {
                    body = body.child(
                        sub(p)
                            .text_color(rgb(danger(p)))
                            .child(crate::tr(e.message())),
                    );
                }
            }
            if let Some(e) = state.error {
                if state.live.is_none() {
                    body = body.child(sub(p).child(crate::tr("Обмен ключами не подтверждён")));
                    if let Some(tls) = &state.last_exchange {
                        body = body.child(sub(p).child(crate::tr_format(
                            "Последнее соединение · {tls}",
                            &[("tls", tls)],
                        )));
                    }
                }
                body = body.child(
                    sub(p)
                        .text_color(rgb(danger(p)))
                        .child(crate::tr(e.message())),
                );
                if matches!(e, Error::Offline | Error::Rate) {
                    body = body.child(
                        sub(p).child(crate::tr("Попробуем подключиться снова автоматически.")),
                    );
                }
            }
            if !state.busy {
                body = body
                    .child(divider(p))
                    .when(state.live.is_none(), |d| {
                        d.child(switch(
                            "server-policy",
                            Command::ServerStrict,
                            "Требовать постквантовый обмен",
                            state.strict,
                            p,
                            cx,
                        ))
                    })
                    .when(state.online() || state.remembered, |d| {
                        d.child(switch(
                            "server-auto",
                            Command::ServerRemember,
                            "Входить на сервер при запуске",
                            state.remembered,
                            p,
                            cx,
                        ))
                    })
                    .when(state.remembered, |d| {
                        d.child(
                            sub(p).child(crate::tr("Ключ входа сохранён в системном хранилище.")),
                        )
                    });
            }
            body = body.child(
                row()
                    .justify_between()
                    .child(
                        button_for("server-disconnect", Command::ServerDisconnect, p, cx)
                            .text_color(rgb(danger(p)))
                            .child(crate::tr("Выйти с сервера")),
                    )
                    .when(!state.busy, |d| {
                        d.child(
                            primary("server-refresh", Command::ServerRefresh, p, cx).child(
                                crate::tr(if state.online() {
                                    "Обновить список"
                                } else {
                                    "Подключиться снова"
                                }),
                            ),
                        )
                    }),
            );
        } else if state.busy {
            body = body
                .child(
                    row()
                        .child(crate::activity::opening("server-connect-progress", p))
                        .child(crate::tr("Проверяю доступ и получаю список проектов…")),
                )
                .child(row().justify_end().child(
                    button_for("server-cancel", Command::Cancel, p, cx).child(crate::tr("Отмена")),
                ));
        } else if state.denied && state.password.is_none() {
            body = body.child(heading().child(crate::tr("Сервер отклонил доступ")))
                .child(sub(p).child(crate::tr("Синхронизация остановлена. Локальные файлы и правки остались на этом устройстве.")))
                .child(row().justify_end().child(primary("device-login", Command::Server, p, cx).child(crate::tr("Войти заново"))));
        } else if let (Some(name), Some(pw)) = (&self.library.name, &self.library.server.password) {
            if state.denied {
                body = body.child(sub(p).child(crate::tr("Доступ к серверу закрыт. Войдите заново, чтобы синхронизировать локальные правки.")));
            }
            if !state.pair {
                body = body.child(
                    div()
                        .id("server-address")
                        .role(accesskit::Role::Group)
                        .accessibility_id("server-address")
                        .aria_label(crate::tr("Адрес сервера"))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(crate::tr("Адрес сервера"))
                        .child(field_box(name, w, p, cx)),
                );
            }
            let credential = crate::tr(if state.pair {
                "Код подключения"
            } else {
                "Пароль сервера"
            });
            let mode = crate::tr(if state.pair {
                "Войти с паролем"
            } else {
                "Использовать код подключения"
            });
            body = body
                .child(
                    div()
                        .id("server-credential")
                        .role(accesskit::Role::Group)
                        .accessibility_id("server-credential")
                        .aria_label(credential.clone())
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(credential)
                        .child(field_box(pw, w, p, cx)),
                )
                .child(switch(
                    "server-strict",
                    Command::ServerStrict,
                    "Требовать постквантовый обмен",
                    state.strict,
                    p,
                    cx,
                ))
                .when_some(state.error, |d, e| {
                    d.child(
                        sub(p)
                            .text_color(rgb(danger(p)))
                            .child(crate::tr(e.message())),
                    )
                })
                .child(
                    row()
                        .flex_wrap()
                        .justify_between()
                        .child(
                            crate::accessible_button(
                                button_for("server-mode", Command::ServerMode, p, cx),
                                "server-mode",
                                mode.clone(),
                            )
                            .child(mode),
                        )
                        .child(
                            crate::accessible_button(
                                primary("server-submit", Command::Submit, p, cx),
                                "server-submit",
                                crate::tr("Подключиться"),
                            )
                            .child(crate::tr("Подключиться")),
                        ),
                );
        }
        body
    }
}
