//! Rows and actions for local workspaces and files registered on this device.
use super::*;
use std::path::Path;
use videron_map::storage::SpaceInfo;

pub(super) fn file_label(path: &Path) -> String {
    let filename = path.file_name().unwrap_or_default().to_string_lossy();
    if filename.eq_ignore_ascii_case("Videron.space")
        || filename.eq_ignore_ascii_case("library.json")
    {
        if let Some(parent) = path.parent().and_then(Path::file_name) {
            return parent.to_string_lossy().to_string();
        }
    }
    filename.to_string()
}

impl MapView {
    fn space_row(
        &self,
        i: usize,
        s: &SpaceInfo,
        active: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = s.id.clone();
        let color = p.muted;
        let details = format!(
            "{}  ·  {}",
            quantity(s.notes, ["заметка", "заметки", "заметок"]),
            quantity(s.folders, ["папка", "папки", "папок"])
        );
        row()
            .gap_1()
            .rounded_md()
            .p_1()
            .when(active, |d| d.bg(tint(accent(p), 23)))
            .child(
                div()
                    .id(("switch-item", i))
                    .role(accesskit::Role::Button)
                    .accessibility_id(format!("switch-item-{i}"))
                    .aria_label(format!("{} {}", crate::tr("Пространство"), i + 1))
                    .aria_toggled(active.into())
                    .cursor_pointer()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .px_1()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .size(px(32.))
                            .bg(tint(color, 32))
                            .child(icon(Symbol::Layers, color)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(s.name.clone()),
                            )
                            .child(sub(p).child(details)),
                    )
                    .when(active, |d| d.child(icon(Symbol::Check, accent(p))))
                    .hover(move |d| d.text_color(rgb(accent(p))))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.dismiss_session_menu(w, cx);
                        if !active {
                            v.switch_inline(id.clone(), cx);
                        }
                    })),
            )
            .child(
                button_for(("space-edit", i), Command::Rename(s.id.clone()), p, cx)
                    .role(accesskit::Role::Button)
                    .accessibility_id(format!("space-edit-{i}"))
                    .aria_label(format!(
                        "{} {}",
                        crate::tr("Переименовать пространство"),
                        i + 1
                    ))
                    .child(icon(Symbol::Edit, p.muted)),
            )
            .when(!s.id.is_empty(), |r| {
                r.child(
                    button_for(("space-delete", i), Command::Delete(s.id.clone()), p, cx)
                        .role(accesskit::Role::Button)
                        .accessibility_id(format!("space-delete-{i}"))
                        .aria_label(format!("{} {}", crate::tr("Удалить пространство?"), i + 1))
                        .child(icon(Symbol::Trash, p.muted)),
                )
            })
    }

    fn stored_file(
        &self,
        i: usize,
        path: &Path,
        home: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let locked = self
            .library
            .profile
            .as_ref()
            .is_some_and(|pr| pr.was_encrypted(path));
        let name = if home {
            crate::tr_owned("Личная библиотека")
        } else {
            self.library
                .server
                .project_for(path)
                .map(|(p, _)| p.display_name(crate::tr_owned))
                .or_else(|| {
                    self.access
                        .restored_names
                        .get(path)
                        .map(|name| name.to_string())
                })
                .unwrap_or_else(|| file_label(path))
        };
        let current = self.io.store.as_ref().is_some_and(|s| s.path() == path);
        let short = path.to_string_lossy().into_owned();
        let file = path.to_owned();
        row()
            .gap_1()
            .px_1()
            .child(
                div()
                    .id(("registered", i))
                    .role(accesskit::Role::Button)
                    .accessibility_id(format!("registered-{i}"))
                    .aria_label(format!("{} {}", crate::tr("Открыть файл"), i + 1))
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_1()
                    .flex_1()
                    .min_w_0()
                    .cursor_pointer()
                    .child(icon(
                        if home { Symbol::Layers } else { Symbol::Folder },
                        p.muted,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(name))
                            .child(sub(p).truncate().text_ellipsis_middle().child(short)),
                    )
                    .when(locked, |d| d.child(sub(p).child(crate::tr("Пароль"))))
                    .when(current, |d| d.child(icon(Symbol::Check, accent(p))))
                    .hover(move |d| d.text_color(rgb(accent(p))))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.dismiss_session_menu(w, cx);
                        v.switch_file(file.clone(), None, cx)
                    })),
            )
            .when(!home, |r| {
                r.child(
                    button_for(("detach-file", i), Command::Forget(path.to_owned()), p, cx)
                        .role(accesskit::Role::Button)
                        .accessibility_id(format!("detach-file-{i}"))
                        .aria_label(format!("{} {}", crate::tr("Убрать файл из списка?"), i + 1))
                        .child(icon(Symbol::Close, p.muted)),
                )
            })
    }

    pub(super) fn manage(&self, store: &Store, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut list = div().id("spaces-panel").max_h(px(342.)).overflow_y_scroll();
        if self.library.entries.is_empty() {
            if let Some(s) = &self.library.current {
                list = list.child(self.space_row(0, s, true, p, cx));
            }
        } else {
            for (i, s) in self.library.entries.iter().enumerate() {
                list = list.child(self.space_row(i, s, store.active() == Some(&s.id), p, cx));
            }
        }
        if let Some(profile) = &self.library.profile
            && !profile.external().is_empty()
        {
            list = list
                .child(divider(p).my_2())
                .child(sub(p).px_1().child(crate::tr("Подключённые файлы")));
            if store.path() != profile.personal() {
                list = list.child(self.stored_file(0, profile.personal(), true, p, cx));
            }
            for (i, path) in profile.external().iter().enumerate() {
                list = list.child(self.stored_file(i + 1, path, false, p, cx));
            }
            list = list.child(sub(p).p_2().child(crate::tr(
                "Крестик убирает файл из списка. На диске он останется.",
            )));
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(self.library.profile.is_some(), |d| {
                d.child(sub(p).child(crate::tr("Текущее расположение")))
                    .child(
                        div()
                            .truncate()
                            .text_ellipsis_middle()
                            .child(store.path().to_string_lossy().into_owned()),
                    )
                    .child(
                        row()
                            .child(
                                crate::accessible_button(
                                    button_for("reveal-workspace", Command::Reveal, p, cx),
                                    "reveal-workspace",
                                    crate::tr("Показать в папке"),
                                )
                                .child(icon(Symbol::Folder, p.muted))
                                .child(crate::tr("Показать в папке")),
                            )
                            .when(self.can_move_inline(), |r| {
                                r.child(
                                    crate::accessible_button(
                                        button_for("move-workspace", Command::Relocate, p, cx),
                                        "move-workspace",
                                        crate::tr("В папку…"),
                                    )
                                    .child(crate::tr("В папку…")),
                                )
                            })
                            .when(self.can_relocate(), |r| {
                                r.child(
                                    crate::accessible_button(
                                        button_for("move-workspace", Command::Relocate, p, cx),
                                        "move-workspace",
                                        crate::tr("Перенести…"),
                                    )
                                    .child(crate::tr("Перенести…")),
                                )
                                .child(
                                    button_for(
                                        "copy-options",
                                        Command::Copy(library_ui::working_copy::Action::Options),
                                        p,
                                        cx,
                                    )
                                    .role(accesskit::Role::Button)
                                    .accessibility_id("copy-options")
                                    .aria_label(crate::tr("Рабочая копия…"))
                                    .child(crate::tr("Рабочая копия…")),
                                )
                            }),
                    )
                    .child(divider(p))
            })
            .child(list)
            .child(divider(p))
            .child(
                row()
                    .justify_between()
                    .child(
                        crate::accessible_button(
                            button_for("manage-back", Command::Cancel, p, cx),
                            "manage-back",
                            crate::tr("Назад"),
                        )
                        .child(crate::tr("Назад")),
                    )
                    .child(
                        crate::accessible_button(
                            primary("manage-create", Command::Create, p, cx),
                            "manage-create",
                            crate::tr("Создать пространство"),
                        )
                        .child(crate::tr("Создать пространство")),
                    ),
            )
    }
}
