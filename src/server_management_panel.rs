use super::*;
use crate::server_projects::{Action as EditProject, Panel};
use std::path::Path;
use videron_map::sync_server::project::Link;

fn back(p: Palette, cx: &mut Context<MapView>) -> crate::session_panel::Control {
    button_for("project-back", Command::ServerBack, p, cx)
        .child(icon(Symbol::Back, p.muted))
        .child(crate::tr("Назад"))
}

fn folder_choice(
    link: Option<&Link>,
    folder: Option<&Path>,
    p: Palette,
    cx: &mut Context<MapView>,
) -> Div {
    let path = folder.or_else(|| link.and_then(|l| l.path().parent()));
    let name = path.map_or_else(
        || crate::tr_owned("По умолчанию в Videron"),
        |p| p.to_string_lossy().to_string(),
    );
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            row()
                .justify_between()
                .child(crate::tr("Рабочая папка на этом ПК"))
                .when(folder.is_some(), |d| {
                    d.child(
                        button_for(
                            "project-reset-folder",
                            Command::Project(EditProject::DefaultFolder),
                            p,
                            cx,
                        )
                        .child(sub(p).child(crate::tr(
                            if link.is_some() {
                                "Вернуть текущую"
                            } else {
                                "По умолчанию"
                            },
                        ))),
                    )
                }),
        )
        .child(
            row()
                .bg(rgb(p.bg))
                .border_1()
                .border_color(rgb(p.line))
                .rounded_md()
                .pl_2()
                .pr_1()
                .py_1()
                .child(icon(Symbol::Folder, p.muted))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_ellipsis_middle()
                        .child(name),
                )
                .child(
                    button_for(
                        "project-choose",
                        Command::Project(EditProject::ChooseFolder),
                        p,
                        cx,
                    )
                    .child(crate::tr("Выбрать…")),
                ),
        )
}

impl MapView {
    pub(super) fn project_panel(
        &self,
        panel: &Panel,
        w: &Window,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.library.server;
        let form = &state.form;
        let mut body = div().flex().flex_col().gap_3();
        let management = state
            .live
            .as_ref()
            .is_some_and(|c| c.can_manage && c.access.can_edit_catalog());
        let error = |d: Div| {
            d.when_some(form.error, |d, e| {
                d.child(
                    sub(p)
                        .text_color(rgb(danger(p)))
                        .child(crate::tr(e.message())),
                )
            })
        };
        let folder = form.folder.as_deref();
        match panel {
            Panel::New | Panel::Empty(_) => {
                let name = self.library.name.as_ref().expect("project name field");
                let fresh = matches!(panel, Panel::New);
                let compact = form.compact.is_some();
                if fresh {
                    body = body
                        .child(heading().child(crate::tr(if compact {
                            "Проект с короткой историей"
                        } else {
                            "Новый проект на сервере"
                        })))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(crate::tr("Название проекта"))
                                .child(field_box(name, w, p, cx)),
                        );
                    if !compact {
                        let mut modes = row().gap_1().rounded_md().bg(rgb(p.bg)).p_1();
                        for (copy, title) in [(false, "С нуля"), (true, "Текущие заметки")]
                        {
                            modes = modes.child(
                                control(("project-source", copy as usize), p, form.copy == copy)
                                    .flex_1()
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.catalog_action(
                                            Command::Project(EditProject::Copy(copy)),
                                            w,
                                            cx,
                                        )
                                    }))
                                    .child(crate::tr(title)),
                            );
                        }
                        body = body.child(modes);
                    }
                } else {
                    body = body
                        .child(heading().child(crate::tr("Пустое пространство")))
                        .child(div().truncate().child(name.read(cx).as_str().to_owned()));
                }
                if form.copy {
                    let store = self.io.store.as_ref().unwrap();
                    let space = store.current_space();
                    let linked = state.links.iter().any(|l| l.matches(store));
                    body=body.child(row().child(icon(Symbol::Layers,p.muted))
                        .child(div().min_w_0().flex_1().truncate().child(space.name))
                        .child(sub(p).child(crate::tr_format("Заметок — {count}", &[("count", &space.notes.to_string())]))))
                        .child(sub(p).child(crate::tr(if compact {
                            "Новая копия сохранит до 64 последних версий, включая изменённые и удалённые записи. Исходный проект останется на сервере. На других устройствах откройте новый проект отдельно."
                        } else if store.shared_folder() && !linked {
                            "При первой публикации сохранятся до 64 последних версий, включая удалённые записи. Для длинной истории создадим отдельную копию."
                        } else {
                            "Будет создана отдельная копия текущего пространства. Оригинал останется на компьютере."
                        })))
                        .child(sub(p).text_color(rgb(if store.encrypted(){p.muted}else{danger(p)}))
                            .child(crate::tr(if store.encrypted(){"Копия сохранит защиту тем же паролем."}else{"У пространства нет пароля. Содержимое обычных заметок будет доступно серверу."})));
                } else {
                    body = body.child(switch(
                        "project-password",
                        Command::Protect,
                        "Зашифровать пространство",
                        self.library.passwords.is_some(),
                        p,
                        cx,
                    ));
                    if let Some(fields) = &self.library.passwords {
                        for (label, f) in
                            ["Пароль пространства · от 8 символов", "Повторите пароль"]
                                .into_iter()
                                .zip(fields)
                        {
                            body = body.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(sub(p).child(crate::tr(label)))
                                    .child(field_box(f, w, p, cx)),
                            );
                        }
                    } else {
                        body=body.child(sub(p).child(crate::tr("Откроется пустое пространство без пароля. Текущие заметки останутся на месте.")));
                    }
                }
                body = body
                    .child(folder_choice(None, folder, p, cx))
                    .when(folder.is_some(), |d| {
                        d.child(sub(p).child(crate::tr("Для нового проекта нужна пустая папка.")))
                    });
                error(body).child(row().justify_between().child(back(p, cx)).child(
                    primary("project-create", Command::Project(EditProject::Save), p, cx).child(
                        crate::tr(if compact {
                            "Создать отдельный проект"
                        } else if form.copy {
                            "Создать и опубликовать"
                        } else {
                            "Создать и открыть"
                        }),
                    ),
                ))
            }
            Panel::Copies(entry) => {
                let mut list = div()
                    .id("project-copies")
                    .max_h(px(190.))
                    .overflow_y_scroll()
                    .bg(rgb(p.bg))
                    .border_1()
                    .border_color(rgb(p.line))
                    .rounded_md()
                    .py_1();
                for (i, copy) in form.copies.iter().enumerate() {
                    let path = copy.path();
                    let dir = path.parent().unwrap_or(path);
                    let folder = dir.display().to_string();
                    let title = dir
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| folder.clone());
                    list = list.child(
                        row().px_1().child(
                            button_for(
                                ("project-use-copy", i),
                                Command::Project(EditProject::UseCopy(path.to_owned())),
                                p,
                                cx,
                            )
                            .role(accesskit::Role::Button)
                            .accessibility_id(format!("project-use-copy-{i}"))
                            .aria_label(format!("{} {folder}", crate::tr("Открыть")))
                            .min_w_0()
                            .flex_1()
                            .h(px(54.))
                            .child(icon(Symbol::Folder, p.muted))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        row().child(div().min_w_0().truncate().child(title)).when(
                                            copy.bound(),
                                            |d| {
                                                d.child(
                                                    sub(p)
                                                        .flex_shrink_0()
                                                        .child(crate::tr("Текущая папка")),
                                                )
                                            },
                                        ),
                                    )
                                    .child(sub(p).truncate().text_ellipsis_middle().child(folder)),
                            )
                            .child(crate::tr("Открыть"))
                            .child(icon(Symbol::Chevron, p.muted)),
                        ),
                    );
                }
                body = body
                    .child(heading().child(crate::tr("Выберите рабочую копию")))
                    .child(div().truncate().child(entry.display_name(crate::tr_owned)))
                    .child(sub(p).child(crate::tr(
                        "Синхронизация будет работать только с выбранной папкой. Файлы в других папках сохранятся.",
                    )))
                    .when(!form.copies.is_empty(), |d| d.child(list));
                if folder.is_some() {
                    body = body.child(folder_choice(None, folder, p, cx));
                }
                error(body).child(row().justify_between().child(back(p, cx)).child(
                    if folder.is_some() {
                        primary(
                            "project-open-here",
                            Command::Project(EditProject::OpenHere),
                            p,
                            cx,
                        )
                        .child(crate::tr("Открыть в этой папке"))
                    } else {
                        button_for(
                            "project-choose",
                            Command::Project(EditProject::ChooseFolder),
                            p,
                            cx,
                        )
                        .child(icon(Symbol::Folder, p.muted))
                        .child(crate::tr("Выбрать рабочую папку"))
                    },
                ))
            }
            Panel::Settings(entry) => {
                let name = self.library.name.as_ref().expect("project name field");
                let link = state.links.iter().find(|l| l.id() == entry.id);
                body = body.child(heading().child(crate::tr("Настройки проекта")));
                if management {
                    body = body.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(crate::tr("Название на сервере"))
                            .child(
                                row()
                                    .child(
                                        div().min_w_0().flex_1().child(field_box(name, w, p, cx)),
                                    )
                                    .child(
                                        button_for(
                                            "project-rename",
                                            Command::Project(EditProject::Save),
                                            p,
                                            cx,
                                        )
                                        .child(icon(Symbol::Edit, p.muted))
                                        .child(crate::tr("Переименовать")),
                                    ),
                            ),
                    );
                } else {
                    body = body
                        .child(div().truncate().child(entry.display_name(crate::tr_owned)))
                        .child(sub(p).child(crate::tr(
                            if state.access.as_ref().is_some_and(|a| !a.can_edit_catalog()) {
                                "Для управления проектами войдите с паролем сервера."
                            } else {
                                "Для переименования и удаления нужен Videron Sync 0.47 или новее."
                            },
                        )));
                }
                let moving =
                    link.is_some_and(|l| self.io.store.as_ref().is_some_and(|s| l.matches(s)));
                if moving
                    && let Some(link) = link
                    && state.transfer.link.as_ref() == Some(link)
                    && let Some(count) = state.transfer.versions
                {
                    let versions =
                        crate::language_ui::grouped_count(count, self.library.language.locale());
                    body = body.child(
                        row()
                            .flex_wrap()
                            .justify_between()
                            .child(sub(p).child(crate::tr_format(
                                if state.transfer.rolling
                                    && count <= videron_map::storage::Store::HISTORY_DEPTH
                                {
                                    "История проекта · {count} из 64"
                                } else {
                                    "История проекта · {count}"
                                },
                                &[("count", &versions)],
                            )))
                            .when(
                                management
                                    && !link.paused()
                                    && count > videron_map::storage::Store::HISTORY_DEPTH,
                                |d| {
                                    d.child(
                                        button_for(
                                            "project-compact",
                                            Command::Project(EditProject::Compact),
                                            p,
                                            cx,
                                        )
                                        .child(crate::tr("Копия с короткой историей")),
                                    )
                                },
                            ),
                    );
                }
                body=body.child(divider(p)).child(folder_choice(link,folder,p,cx))
                    .child(sub(p).child(crate::tr(if moving {
                        "Выберите пустую папку. Проект и история переедут вместе. В старой папке останется копия без подключения к серверу."
                    }else if link.is_some(){
                        "Выберите пустую папку или прежнюю копию этого проекта. Файлы в старой папке сохранятся."
                    }else{"Подойдёт пустая папка или рабочая копия этого проекта."})));
                if link.is_none()
                    && folder.is_none()
                    && let Some(previous) = &form.previous
                {
                    body = body.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .p_2()
                            .rounded_md()
                            .bg(rgb(p.bg))
                            .child(
                                sub(p)
                                    .truncate()
                                    .text_ellipsis_middle()
                                    .child(previous.to_string_lossy().into_owned()),
                            )
                            .child(
                                button_for(
                                    "project-reconnect",
                                    Command::Project(EditProject::Reconnect),
                                    p,
                                    cx,
                                )
                                .justify_start()
                                .child(icon(Symbol::Folder, p.muted))
                                .child(crate::tr("Снова подключить открытую папку")),
                            ),
                    );
                }
                if moving && folder.is_none() {
                    body = body.child(
                        row().child(
                            button_for("project-reveal", Command::Reveal, p, cx)
                                .child(icon(Symbol::Folder, p.muted))
                                .child(crate::tr("Показать в папке")),
                        ),
                    );
                }
                if folder.is_none()
                    && (moving
                        || self
                            .library
                            .profile
                            .as_ref()
                            .is_some_and(|p| p.external().len() > 1))
                {
                    body = body.child(
                        row().child(
                            button_for(
                                "project-copies",
                                Command::Project(EditProject::Copies),
                                p,
                                cx,
                            )
                            .child(icon(Symbol::Folder, p.muted))
                            .child(crate::tr("Другие рабочие копии…")),
                        ),
                    );
                }
                if folder.is_some() {
                    body = body.child(
                        row().justify_end().child(
                            primary(
                                "project-open-here",
                                Command::Project(EditProject::OpenHere),
                                p,
                                cx,
                            )
                            .child(crate::tr(if moving {
                                "Перенести"
                            } else {
                                "Открыть в этой папке"
                            })),
                        ),
                    );
                }
                if link.is_some() || management {
                    body = body.child(divider(p));
                }
                if link.is_some() {
                    body = body.child(
                        button_for(
                            "detach-project",
                            Command::Project(EditProject::AskDetach),
                            p,
                            cx,
                        )
                        .justify_start()
                        .child(icon(Symbol::Folder, p.muted))
                        .child(crate::tr("Отключить синхронизацию на этом ПК…")),
                    );
                }
                if moving && self.can_relocate() {
                    body = body.child(
                        button_for(
                            "project-remove-copy",
                            Command::Copy(library_ui::working_copy::Action::Remove),
                            p,
                            cx,
                        )
                        .justify_start()
                        .text_color(rgb(danger(p)))
                        .child(icon(Symbol::Computer, danger(p)))
                        .child(crate::tr("Удалить копию с диска…")),
                    );
                }
                if management {
                    body = body.child(
                        button_for(
                            "delete-project",
                            Command::Project(EditProject::AskDelete),
                            p,
                            cx,
                        )
                        .justify_start()
                        .text_color(rgb(danger(p)))
                        .child(icon(Symbol::Trash, danger(p)))
                        .child(crate::tr("Удалить с сервера для всех…")),
                    );
                }
                error(body).child(row().child(back(p, cx)))
            }
            Panel::Detach(entry, _) | Panel::Delete(entry) => {
                let delete = matches!(panel, Panel::Delete(_));
                let warning = if delete {
                    "С сервера исчезнут заметки, история и резервные копии проекта. Синхронизация остановится у всех. Рабочие папки на устройствах и архивы обслуживания сохранятся."
                } else {
                    "Обмен с этой папкой остановится. Проект останется на сервере и других устройствах. Локальные файлы сохранятся."
                };
                let title = if delete {
                    "Удалить проект для всех?"
                } else {
                    "Отключить синхронизацию на этом ПК?"
                };
                body = body
                    .child(heading().child(crate::tr(title)))
                    .child(
                        div()
                            .bg(rgb(p.bg))
                            .rounded_md()
                            .p_3()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(entry.display_name(crate::tr_owned)),
                            )
                            .child(sub(p).child(format!(
                                "{}  ·  {}",
                                state.access.as_ref().map_or("", |a| a.origin()),
                                crate::tr(if entry.id.is_empty() {
                                    "Основной проект"
                                } else {
                                    "Именованный проект"
                                })
                            ))),
                    )
                    .child(div().child(crate::tr(warning)));
                if let Panel::Detach(_, link) = panel {
                    body = body.child(
                        sub(p)
                            .truncate()
                            .text_ellipsis_middle()
                            .child(link.path().to_string_lossy().into_owned()),
                    );
                    if self.library.server.transfer.link.as_ref() != Some(link)
                        || !self.server_delivered()
                    {
                        body = body.child(
                            sub(p)
                                .child(crate::tr("Неотправленные правки останутся в этой папке.")),
                        );
                    }
                }
                if delete {
                    body = body.child(
                        sub(p)
                            .text_color(rgb(danger(p)))
                            .child(crate::tr("Отменить удаление с сервера нельзя.")),
                    )
                }
                error(body).child(row().justify_between().child(back(p, cx)).child(if delete {
                    primary(
                        "project-delete-all",
                        Command::Project(EditProject::Delete),
                        p,
                        cx,
                    )
                    .bg(rgb(0xb22f33))
                    .text_color(rgb(0xffffff))
                    .child(crate::tr("Удалить с сервера"))
                } else {
                    primary(
                        "project-detach",
                        Command::Project(EditProject::Detach),
                        p,
                        cx,
                    )
                    .child(crate::tr("Отключить синхронизацию"))
                }))
            }
        }
    }
}
