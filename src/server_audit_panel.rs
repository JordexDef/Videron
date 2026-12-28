//! Inventory is project-scoped. The list only creates controls for files
//! visible in the viewport, regardless of the total size of the history.
use super::*;
use crate::{
    language_ui::grouped_count,
    library_panel::backups::size,
    server_ui::audit::{Action as Act, Details, Group, Panel},
};
use std::sync::Arc;
use videron_map::{storage::server_files::audit::Breakdown, sync_server::Audit};

fn amount(bytes: Option<u64>, locale: &str) -> String {
    bytes.map_or_else(|| "—".into(), |n| size(n, locale))
}

fn short_name(id: &str) -> String {
    if id.len() == 64 && id.is_ascii() {
        format!("{}…{}.json", &id[..12], &id[56..])
    } else {
        format!("{id}.json")
    }
}

fn card(p: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .rounded_md()
        .border_1()
        .border_color(rgb(p.line))
}

fn version_count(n: usize) -> String {
    crate::quantity(n, ["версия", "версии", "версий"])
}

fn summary_row(id: &'static str, key: &'static str, value: String) -> impl IntoElement {
    let label = crate::tr(key);
    row()
        .id(id)
        .role(accesskit::Role::Label)
        .aria_label(format!("{label} · {value}"))
        .min_h(px(24.))
        .justify_between()
        .flex_wrap()
        .child(label)
        .child(div().font_weight(FontWeight::SEMIBOLD).child(value))
}

fn usage_table(data: Breakdown, locale: &str, p: Palette) -> Div {
    let count = |n| grouped_count(n, locale);
    let mut table = card(p)
        .px_3()
        .py_2()
        .gap_1()
        .child(
            row()
                .child(sub(p).flex_1().child(crate::tr("По назначению")))
                .child(sub(p).w(px(66.)).text_right().child(crate::tr("Записей")))
                .child(sub(p).w(px(82.)).text_right().child(crate::tr("Размер"))),
        )
        .child(divider(p));
    for (label, usage) in [
        ("Заметки", data.note_data),
        ("История", data.history),
        ("Фрагменты вложений и текста", data.fragments),
        ("Карта и папки", data.map),
        ("Прочие и служебные данные", data.other),
    ] {
        table = table.child(
            row()
                .min_h(px(21.))
                .child(div().min_w_0().flex_1().child(crate::tr(label)))
                .child(
                    sub(p)
                        .w(px(66.))
                        .flex_shrink_0()
                        .text_right()
                        .child(count(usage.files)),
                )
                .child(
                    div()
                        .w(px(82.))
                        .flex_shrink_0()
                        .text_right()
                        .child(size(usage.bytes, locale)),
                ),
        );
    }
    table
}

fn button(
    id: &'static str,
    action: Act,
    label: &'static str,
    p: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    crate::accessible_button(
        button_for(id, Command::Audit(action), p, cx),
        id,
        crate::tr(label),
    )
    .child(crate::tr(label))
}

impl MapView {
    pub(super) fn audit_panel(&self, panel: &Panel, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.library.server;
        let locale = self.library.language.locale();
        let host = state
            .access
            .as_ref()
            .map_or("", |a| a.origin())
            .trim_start_matches("https://")
            .to_owned();
        let mut body = div().flex().flex_col().gap_3().child(
            row()
                .child(icon(Symbol::Server, p.muted))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(host),
                )
                .when(panel.entered, |d| {
                    if state.busy {
                        d.child(crate::activity::inline("audit-refresh-progress", p))
                    } else {
                        d.child(button("audit-refresh", Act::Refresh, "Обновить", p, cx))
                    }
                }),
        );
        if !panel.entered {
            return body
                .child(heading().child(crate::tr("Проверить файлы на сервере?")))
                .child(div().child(crate::tr("Здесь видны проекты, доступные вашему аккаунту, и занимаемое ими место. Просмотр не меняет данные.")))
                .child(card(p).p_3().gap_1()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(crate::tr("Перед удалением")))
                    .child(sub(p).child(crate::tr("Удаление проекта затронет всех участников. Вернуть удалённые проекты и резервные копии с сервера нельзя. Для удаления потребуется отдельное подтверждение."))))
                .child(row().justify_between()
                    .child(button("audit-cancel",Act::Back,"Назад",p,cx))
                    .child(primary("audit-enter",Command::Audit(Act::Enter),p,cx).child(crate::tr("Посмотреть проекты"))));
        }
        if !state.online() {
            return body.child(sub(p).child(crate::tr(
                state.error.map_or_else(|| state.status(), |e| e.message()),
            )));
        }
        if let Some(details) = &panel.details {
            body = body.child(
                row()
                    .child(button("audit-projects", Act::Back, "Все проекты", p, cx))
                    .child(icon(Symbol::Chevron, p.muted))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(details.project.display_name(crate::tr_owned)),
                    ),
            );
            if !state.projects().contains(&details.project) {
                return body
                    .child(sub(p).child(crate::tr("Проект недоступен. Обновите список проектов")));
            }
            return match &details.result {
                None => body.child(
                    row()
                        .child(crate::activity::inline("audit-reading", p))
                        .child(sub(p).child(crate::tr("Получаю список записей…"))),
                ),
                Some(Err(e)) => body.child(
                    sub(p)
                        .text_color(rgb(danger(p)))
                        .child(crate::tr(e.message())),
                ),
                Some(Ok(files)) => self.audit_contents(body, details, files, p, cx),
            };
        }
        let count = grouped_count(state.projects().len(), locale);
        body = body.child(
            row()
                .justify_between()
                .flex_wrap()
                .child(heading().child(crate::tr_format(
                    "Доступные проекты · {count}",
                    &[("count", &count)],
                )))
                .when(!state.audit_can_manage(), |d| {
                    d.child(sub(p).child(crate::tr("Только просмотр")))
                }),
        );
        if state.projects().is_empty() {
            return body.child(sub(p).child(crate::tr("На сервере пока нет проектов")));
        }
        let active = self.backup_link().map(|link| link.id());
        let mut list = card(p)
            .id("audit-project-list")
            .max_h(px(258.))
            .overflow_y_scroll()
            .p_1();
        for (i, project) in state.projects().iter().enumerate() {
            list = list.child(
                button_for(
                    ("audit-project", i),
                    Command::Audit(Act::Select(project.clone())),
                    p,
                    cx,
                )
                .role(accesskit::Role::Button)
                .accessibility_id(format!("audit-project-{i}"))
                .aria_label(project.display_name(crate::tr_owned))
                .h(px(42.))
                .flex_shrink_0()
                .min_w_0()
                .child(icon(Symbol::Layers, p.muted))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .child(project.display_name(crate::tr_owned)),
                )
                .child(
                    sub(p).child(crate::tr(if Some(project.id.as_str()) == active {
                        "Открыт на этом устройстве"
                    } else if project.id.is_empty() {
                        "Основной проект"
                    } else {
                        "Именованный проект"
                    })),
                )
                .child(icon(Symbol::Chevron, p.muted)),
            );
        }
        body.child(list).child(sub(p).child(crate::tr("Выберите проект, чтобы увидеть состав и размер данных. Резервные копии учитываются отдельно.")))
    }

    fn audit_contents(
        &self,
        mut body: Div,
        details: &Details,
        files: &Arc<Audit>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let locale = self.library.language.locale();
        let state = &self.library.server;
        if files.count() == 0 {
            body = body.child(sub(p).child(crate::tr("В проекте пока нет записей")));
        } else {
            let active = self
                .backup_link()
                .is_some_and(|link| link.id() == details.project.id);
            let usage = details
                .breakdown
                .filter(|(version, _)| {
                    active
                        && self
                            .io
                            .store
                            .as_ref()
                            .is_some_and(|store| store.server_version() == *version)
                })
                .map(|(_, usage)| usage);
            // The server lists the current revision too. Count revisions even
            // when the working copy is unavailable for record classification.
            let mut summary = card(p).px_3().py_2().gap_1();
            if let Some(data) = usage {
                summary = summary.child(summary_row(
                    "audit-notes",
                    "Заметки",
                    grouped_count(data.notes, locale),
                ));
            }
            summary = summary.child(summary_row(
                "audit-history",
                "История",
                version_count(files.revisions.len()),
            ));
            if let Some(bytes) = files.disk_bytes {
                summary = summary.child(summary_row("audit-size", "На диске", size(bytes, locale)));
            }
            body = body.child(summary).child(
                button("audit-details", Act::ToggleDetails, "Подробности", p, cx)
                    .aria_expanded(details.expanded)
                    .justify_start()
                    .child(div().flex_1())
                    .child(sub(p).child(if details.expanded { "⌄" } else { "›" })),
            );
            if details.expanded {
                body = body.child(self.audit_records(details, files, usage, active, p, cx));
            }
        }
        let project = &details.project;
        if !state.audit_can_manage() {
            let text = if state.access.as_ref().is_some_and(|a| !a.can_edit_catalog()) {
                "Для управления проектами войдите с паролем сервера."
            } else {
                "Только просмотр"
            };
            return body.child(sub(p).child(crate::tr(text)));
        }
        if self.audit_backup_available(project) {
            body = body.child(
                button(
                    "audit-backups",
                    Act::Backups(project.clone()),
                    "Резервные копии",
                    p,
                    cx,
                )
                .justify_start()
                .child(div().flex_1())
                .child(icon(Symbol::Chevron, p.muted)),
            );
        } else if files.count() > 0 {
            body=body.child(sub(p).child(crate::tr("Чтобы управлять резервными копиями, откройте этот проект на компьютере и дождитесь синхронизации.")));
        }
        body.child(divider(p)).child(
            button_for(
                "audit-delete",
                Command::Audit(Act::AskDelete(project.clone())),
                p,
                cx,
            )
            .justify_start()
            .text_color(rgb(danger(p)))
            .child(icon(Symbol::Trash, danger(p)))
            .child(crate::tr("Удалить проект…")),
        )
    }

    fn audit_records(
        &self,
        details: &Details,
        files: &Arc<Audit>,
        usage: Option<Breakdown>,
        active: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let locale = self.library.language.locale();
        let mut body = div().flex().flex_col().gap_3();
        if let (Some(disk_files), Some(containers)) = (files.disk_files, files.container_count) {
            body = body.child(
                row()
                    .justify_between()
                    .flex_wrap()
                    .child(sub(p).child(crate::tr_format(
                        "Файлов на диске · {count}",
                        &[("count", &grouped_count(disk_files, locale))],
                    )))
                    .child(sub(p).child(crate::tr_format(
                        "Из них контейнеров · {count}",
                        &[("count", &grouped_count(containers, locale))],
                    ))),
            );
        }
        let count = grouped_count(files.count(), locale);
        body = body.child(
            row()
                .justify_between()
                .flex_wrap()
                .child(heading().child(crate::tr_format(
                    "Записи проекта · {count}",
                    &[("count", &count)],
                )))
                .when_some(files.bytes, |d, n| {
                    d.child(heading().child(size(n, locale)))
                }),
        );
        if files.bytes.is_none() {
            body = body
                .child(sub(p).child(crate::tr("Эта версия сервера не сообщает размеры записей.")));
        } else if let Some(usage) = usage {
            body = body.child(usage_table(usage, locale, p))
                .child(sub(p).child(crate::tr("В сводке учтена и текущая версия. В строке «История» показаны записи, которые нужны только для восстановления прошлых версий.")));
        } else {
            body = body.child(sub(p).child(crate::tr(if active {
                "Не удалось сверить записи с открытой копией. Завершите синхронизацию и обновите список."
            } else {
                "Чтобы увидеть состав проекта, откройте его на этом устройстве и дождитесь синхронизации."
            })));
        }
        let mut tree = card(p).p_1().gap_1();
        if let Some(main) = &files.main {
            tree = tree.child(
                row()
                    .h(px(32.))
                    .px_2()
                    .child(icon(Symbol::Map, p.muted))
                    .child(div().min_w_0().flex_1().truncate().child(main.id.clone()))
                    .child(sub(p).child(amount(main.bytes, locale))),
            );
        }
        for group in [Group::Revisions, Group::Objects] {
            let (id, label) = match group {
                Group::Revisions => ("audit-revisions", "Версии проекта"),
                Group::Objects => ("audit-objects", "Записи данных"),
            };
            let rows = group.records(files);
            if rows.is_empty() {
                continue;
            }
            let open = details.group == Some(group);
            let label = crate::tr(label);
            tree = tree.child(divider(p)).child(
                crate::accessible_button(
                    button_for(id, Command::Audit(Act::Toggle(group)), p, cx),
                    id,
                    label.clone(),
                )
                .aria_expanded(open)
                .h(px(34.))
                .min_w_0()
                .child(sub(p).w(px(16.)).child(if open { "⌄" } else { "›" }))
                .child(div().flex_1().min_w_0().truncate().child(label))
                .child(sub(p).child(grouped_count(rows.len(), locale)))
                .child(
                    sub(p)
                        .min_w(px(76.))
                        .text_right()
                        .child(amount(group.bytes(files), locale)),
                ),
            );
            if open {
                tree = tree.child(self.audit_group(details, files.clone(), group, p, cx));
            }
        }
        body.child(tree)
                .child(sub(p).child(crate::tr("При автоматической очистке остаётся до 64 версий. Резервные копии хранятся отдельно и в итог не входят.")))
    }

    fn audit_group(
        &self,
        details: &Details,
        files: Arc<Audit>,
        group: Group,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let rows = group.records(&files).len();
        let selected = details.selected;
        let receiver = cx.entity();
        let locale = self.library.language.locale().to_owned();
        let list_id = match group {
            Group::Revisions => "audit-revision-list",
            Group::Objects => "audit-object-list",
        };
        let list = uniform_list(list_id, rows, move |range, _, _| {
            let items = group.records(&files);
            range
                .filter_map(|index| {
                    let item = items.get(index)?;
                    let receiver = receiver.clone();
                    Some(
                        row()
                            .id(("audit-file", index))
                            .role(accesskit::Role::Button)
                            .accessibility_id(format!("{list_id}-{index}"))
                            .aria_label(format!("{}.json", item.id))
                            .aria_expanded(selected == Some(index))
                            .h(px(30.))
                            .w_full()
                            .px_2()
                            .cursor_pointer()
                            .rounded_md()
                            .when(selected == Some(index), |d| d.bg(rgb(p.active)))
                            .hover(move |d| d.bg(rgb(p.hover())))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .text_ellipsis_middle()
                                    .text_size(px(12.))
                                    .child(short_name(&item.id)),
                            )
                            .child(sub(p).child(amount(item.bytes, &locale)))
                            .on_click(move |_, w, cx| {
                                receiver.update(cx, |v, cx| {
                                    v.catalog_action(
                                        Command::Audit(Act::Inspect(group, index)),
                                        w,
                                        cx,
                                    )
                                })
                            }),
                    )
                })
                .collect()
        })
        .h(px(rows.min(6) as f32 * 30.))
        .w_full();
        let mut branch = div()
            .ml_3()
            .pl_1()
            .border_l_1()
            .border_color(rgb(p.line))
            .child(list);
        if let Some(file) = details.file() {
            let name = format!("{}.json", file.id);
            let mut detail = div()
                .flex()
                .flex_col()
                .rounded_md()
                .bg(rgb(p.bg))
                .px_2()
                .py_1();
            // The wire format guarantees lowercase hex IDs. Split the name
            // into two lines so the full identifier fits a narrow dialog.
            for chunk in name.as_bytes().chunks(35) {
                detail = detail.child(
                    sub(p)
                        .text_color(rgb(p.text))
                        .child(String::from_utf8_lossy(chunk).into_owned()),
                );
            }
            branch = branch.child(
                detail.child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .when_some(file.bytes, |d, n| {
                            d.child(sub(p).child(crate::tr_format(
                                "{bytes} Б",
                                &[(
                                    "bytes",
                                    &grouped_count(n as usize, self.library.language.locale()),
                                )],
                            )))
                        })
                        .child(button(
                            "audit-copy",
                            Act::CopyName,
                            if details.copied {
                                "Скопировано"
                            } else {
                                "Скопировать имя"
                            },
                            p,
                            cx,
                        )),
                ),
            );
        }
        branch
    }
}
#[cfg(test)]
mod tests {
    use super::{amount, short_name, version_count};

    #[test]
    fn history_uses_version_units_including_the_current_revision() {
        for (n, expected) in [
            (0, "0 версий"),
            (1, "1 версия"),
            (2, "2 версии"),
            (11, "11 версий"),
            (14, "14 версий"),
            (21, "21 версия"),
            (64, "64 версии"),
        ] {
            assert_eq!(version_count(n), expected);
        }
    }

    #[test]
    fn unknown_sizes_are_distinct_from_empty_files() {
        assert_eq!(amount(None, "en"), "—");
        assert_ne!(amount(None, "ru"), amount(Some(0), "ru"));
        assert!(amount(Some(1536), "en").starts_with("1.5 "));
        assert!(amount(Some(1536), "ru").starts_with("1,5 "));
        assert_eq!(short_name(&"a".repeat(64)), "aaaaaaaaaaaa…aaaaaaaa.json");
    }
}
