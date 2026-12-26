//! Creation, renaming, relocation and removal prompts for the catalog.
use super::*;

impl MapView {
    pub(super) fn catalog_form(
        &self,
        store: &Store,
        w: &Window,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut body = div().flex().flex_col().gap_3();
        let mut confirm = "Сохранить";
        let mut submit = Command::Submit;
        let mut destructive = false;
        if let Some(input) = &self.library.name {
            body = body.child(
                div()
                    .id("catalog-name")
                    .role(accesskit::Role::Group)
                    .accessibility_id("catalog-name")
                    .aria_label(crate::tr("Название"))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(sub(p).child(crate::tr("Название")))
                    .child(field_box(input, w, p, cx)),
            );
        }
        match &self.library.page {
            Page::Note => {
                if let Some(input) = &self.library.body {
                    body = body
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(sub(p).child(crate::tr("Текст")))
                                .child(field_box(input, w, p, cx)),
                        )
                        .child(
                            row()
                                .justify_between()
                                .child(
                                    sub(p)
                                        .min_w_0()
                                        .flex_1()
                                        .truncate()
                                        .child(self.maps[self.idx].title.clone()),
                                )
                                .child(sub(p).child(if cfg!(target_os = "macos") {
                                    "⌘ + Enter"
                                } else {
                                    "Ctrl + Enter"
                                })),
                        );
                }
            }
            Page::Create => {
                confirm = "Создать";
                let external = self.library.folder;
                let location = self
                    .library
                    .directory
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| {
                        crate::tr_owned(if external {
                            "Папка не выбрана"
                        } else {
                            "В библиотеке Videron"
                        })
                    });
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(sub(p).child(crate::tr("Место хранения")))
                        .child(
                            row()
                                .child(icon(
                                    if external {
                                        Symbol::Folder
                                    } else {
                                        Symbol::Layers
                                    },
                                    p.muted,
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_ellipsis_middle()
                                        .child(location),
                                )
                                .child(
                                    crate::accessible_button(
                                        button_for("directory", Command::Choose, p, cx),
                                        "directory",
                                        crate::tr("Выбрать папку…"),
                                    )
                                    .border_1()
                                    .border_color(rgb(p.line))
                                    .child(crate::tr(
                                        if self.library.directory.is_some() {
                                            "Изменить…"
                                        } else {
                                            "Выбрать папку…"
                                        },
                                    )),
                                )
                                .when(external && store.library(), |d| {
                                    d.child(
                                        crate::accessible_button(
                                            button_for("clear-dir", Command::Inline, p, cx),
                                            "clear-dir",
                                            crate::tr("В библиотеке Videron"),
                                        )
                                        .child(icon(Symbol::Close, p.muted)),
                                    )
                                }),
                        ),
                );
                if external {
                    body = body
                        .child(sub(p).child(crate::tr(
                            "Для синхронизации выберите пустую папку на облачном диске.",
                        )))
                        .child(
                            button_for("protect", Command::Protect, p, cx)
                                .role(accesskit::Role::CheckBox)
                                .accessibility_id("protect")
                                .aria_label(crate::tr("Зашифровать пространство"))
                                .aria_toggled(self.library.passwords.is_some().into())
                                .justify_start()
                                .px_0()
                                .child(
                                    div()
                                        .size(px(17.))
                                        .border_1()
                                        .border_color(rgb(p.muted))
                                        .rounded_sm()
                                        .when(self.library.passwords.is_some(), |d| {
                                            d.child(icon(Symbol::Check, p.text))
                                        }),
                                )
                                .child(crate::tr("Зашифровать пространство")),
                        );
                    if let Some(fields) = &self.library.passwords {
                        for (f, (key, label)) in fields.iter().zip([
                            ("catalog-password", "Пароль · от 8 символов"),
                            ("catalog-repeat", "Повторите пароль"),
                        ]) {
                            body = body.child(
                                div()
                                    .id(key)
                                    .role(accesskit::Role::Group)
                                    .accessibility_id(key)
                                    .aria_label(crate::tr(label))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(sub(p).child(crate::tr(label)))
                                    .child(field_box(f, w, p, cx)),
                            );
                        }
                    }
                } else {
                    body = body.child(sub(p).child(crate::tr(if store.encrypted() {
                        "Используется пароль библиотеки."
                    } else {
                        "Для отдельного пароля выберите папку."
                    })));
                }
            }
            Page::Delete(id) => {
                confirm = "Удалить";
                destructive = true;
                if let Some(s) = self.library.entries.iter().find(|s| &s.id == id) {
                    body=body.child(div().child(format!("«{}» · {} · {}",s.name,quantity(s.notes,["заметка","заметки","заметок"]),quantity(s.folders,["папка","папки","папок"]))))
                        .child(sub(p).child(crate::tr("Из библиотеки будут удалены карта, заметки и вложения этого пространства. Отменить удаление нельзя.")))
                        .when(self.library.entries.len()==1,|d|d.child(sub(p).child(crate::tr("Вместо последнего пространства откроется пустое «Личное»."))));
                }
            }
            Page::Relocate(path) => {
                let folder = self.library.directory.as_ref();
                let source = if store.library() {
                    store.current_space().name
                } else {
                    path.parent().unwrap_or(path).to_string_lossy().into_owned()
                };
                body = body
                    .child(div().flex().flex_col().gap_1()
                        .child(sub(p).child(crate::tr("Откуда")))
                        .child(div().truncate().text_ellipsis_middle().child(source)))
                    .child(div().flex().flex_col().gap_1()
                        .child(sub(p).child(crate::tr("Куда")))
                        .child(row().rounded_md().border_1().border_color(rgb(p.line)).bg(rgb(p.bg)).p_1()
                            .child(icon(Symbol::Folder, p.muted))
                            .child(div().flex_1().min_w_0().truncate().text_ellipsis_middle()
                                .child(folder.map(|path| path.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| crate::tr_owned("Выберите пустую папку"))))
                            .when(folder.is_some(), |r| r.child(button_for("move-change", Command::Choose, p, cx).child(crate::tr("Изменить…"))))))
                    .child(sub(p).child(crate::tr(if store.library() {
                        "Карта, заметки и вложения этого пространства переедут в папку. Остальные пространства останутся в библиотеке."
                    } else {
                        "История и локальные правки переедут вместе с проектом. В старой папке останется копия без подключения к серверу."
                    })))
                    .when_some(self.library.move_password.as_ref(), |d, f| {
                        d.child(div().id("move-password")
                            .role(accesskit::Role::Group)
                            .accessibility_id("move-password")
                            .aria_label(crate::tr("Текущий пароль библиотеки"))
                            .flex().flex_col().gap_1()
                            .child(sub(p).child(crate::tr("Текущий пароль библиотеки")))
                            .child(field_box(f, w, p, cx)))
                    })
                    .when(store.encrypted(), |d| d.child(sub(p).child(crate::tr("Шифрование сохранится. Для нового расположения может потребоваться снова запомнить пароль."))));
                confirm = "Перенести";
            }
            Page::Forget(path, drafts) => {
                confirm = "Убрать из списка";
                if *drafts {
                    confirm = "Убрать и удалить черновики";
                    destructive = true;
                    submit = Command::DiscardAndForget(path.clone());
                }
                body = body
                    .child(
                        div()
                            .truncate()
                            .text_ellipsis_middle()
                            .child(path.to_string_lossy().into_owned()),
                    )
                    .child(sub(p).child(crate::tr(
                        "Файл и история останутся на диске. Подключение к серверу сохранится, если оно настроено.",
                    )))
                    .when(*drafts, |d| d.child(sub(p).text_color(rgb(danger(p))).child(crate::tr(
                        "Перед отключением сохраните черновики быстрых заметок. Они будут удалены с этого устройства.",
                    ))));
            }
            _ => {}
        }
        body.child(
            row()
                .flex_wrap()
                .justify_end()
                .mt_2()
                .child(
                    crate::accessible_button(
                        button_for("cancel-space", Command::Cancel, p, cx),
                        "cancel-space",
                        crate::tr("Отмена"),
                    )
                    .child(crate::tr("Отмена")),
                )
                .child(
                    if matches!(self.library.page, Page::Relocate(_))
                        && self.library.directory.is_none()
                    {
                        crate::accessible_button(
                            primary("move-choose", Command::Choose, p, cx),
                            "move-choose",
                            crate::tr("Выбрать папку…"),
                        )
                        .child(crate::tr("Выбрать папку…"))
                    } else {
                        crate::accessible_button(
                            primary("submit-space", submit, p, cx),
                            "submit-space",
                            crate::tr(confirm),
                        )
                        .when(destructive, |d| d.bg(rgb(danger(p))))
                        .child(crate::tr(confirm))
                    },
                ),
        )
    }
}
