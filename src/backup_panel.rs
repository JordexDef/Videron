use super::*;
use crate::backup_ui::{Action as Act, PAGE_SIZE, Panel, Review, date};
use videron_map::sync_server::project::Backup;

pub(super) fn size(bytes: u64, locale: &str) -> String {
    let (shift, unit) = match bytes {
        0..=1023 => return crate::tr_format("{bytes} Б", &[("bytes", &bytes.to_string())]),
        1024..=1_048_575 => (10, "КБ"),
        1_048_576..=1_073_741_823 => (20, "МБ"),
        _ => (30, "ГБ"),
    };
    let number = format!("{:.1}", bytes as f64 / (1u64 << shift) as f64);
    let number = if locale.starts_with("en") {
        number
    } else {
        number.replace('.', ",")
    };
    format!("{number} {}", crate::tr(unit))
}

fn details(item: &Backup, p: Palette, locale: &str) -> Div {
    let kind = match item.kind.as_str() {
        "auto" => "Автоматическая",
        "manual" => "Вручную",
        _ => "Архив сервера",
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .child(date(item.created)),
        )
        .child(sub(p).child(format!("{}  ·  {}", crate::tr(kind), size(item.size, locale))))
}

fn card(p: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .rounded_md()
        .border_1()
        .border_color(rgb(p.line))
        .p_3()
}

impl MapView {
    pub(super) fn backup_panel(
        &self,
        panel: &Panel,
        w: &Window,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let button = |id: &'static str, action: Act, cx: &mut Context<Self>| {
            button_for(id, Command::Backup(action), p, cx)
        };
        let mut body = div().flex().flex_col().gap_3().child(
            row()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(panel.title.clone()),
                        )
                        .child(sub(p).truncate().child(panel.origin.clone())),
                )
                .when(panel.progress.is_none() && panel.review.is_none(), |d| {
                    d.child(
                        button("refresh-backups", Act::Refresh, cx)
                            .flex_shrink_0()
                            .child(crate::tr("Обновить")),
                    )
                }),
        );
        if let Some(message) = panel.progress {
            return body.child(divider(p)).child(
                row()
                    .child(crate::activity::inline("backup-progress", p))
                    .child(crate::tr(message)),
            );
        }
        if let Some(error) = panel.error {
            body = body.child(sub(p).text_color(rgb(danger(p))).child(crate::tr(error)));
        }
        if let Some(review) = &panel.review {
            let cancel = button("cancel-backup", Act::Back, cx).child(crate::tr("Отмена"));
            let (description, confirm) = match review {
                Review::Restore(item, input) => {
                    let info = if item.encrypted {
                        "Копия останется зашифрованной. Подойдёт тот же пароль пространства."
                    } else {
                        "Копия сохранится без шифрования пространства."
                    };
                    (div().flex().flex_col().gap_3()
                        .child(card(p).child(details(item,p,self.library.language.locale())).child(sub(p).child(crate::tr(info))))
                        .child(crate::tr("Название нового пространства"))
                        .child(field_box(input,w,p,cx))
                        .child(sub(p).child(crate::tr("Откроется отдельное пространство на этом компьютере без связи с сервером. Исходный проект останется на месте."))),
                    "Восстановить отдельно")
                }
                Review::Create(count) | Review::Reduce(count) => {
                    let reduce = matches!(review, Review::Reduce(_));
                    let title = if reduce {
                        crate::tr_format(
                            "Сократить лимит до {count}?",
                            &[("count", &panel.limit.to_string())],
                        )
                    } else {
                        crate::tr_owned("Создать копию вместо самой старой?")
                    };
                    (card(p).child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(div().text_color(rgb(danger(p))).child(crate::tr_format("Сервер безвозвратно удалит самые старые копии ({count}). В их числе могут быть и созданные вручную.", &[("count", &count.to_string())]))),
                    if reduce{"Сократить лимит"}else{"Заменить старую копию"})
                }
            };
            return body.child(description).child(
                row().justify_end().child(cancel).child(
                    primary("confirm-backup", Command::Backup(Act::Confirm), p, cx)
                        .child(crate::tr(confirm)),
                ),
            );
        }
        let Some(list) = &panel.list else { return body };
        let dirty = panel.limit != list.limit;
        let mut stepper = row()
            .gap_1()
            .border_1()
            .rounded_md()
            .border_color(rgb(p.line));
        for (index, (delta, label)) in [(-1, "−"), (1, "+")].into_iter().enumerate() {
            if index == 1 {
                stepper = stepper.child(
                    div()
                        .w(px(25.))
                        .text_center()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(panel.limit.to_string()),
                )
            }
            stepper = if (delta < 0 && panel.limit > 1) || (delta > 0 && panel.limit < 30) {
                stepper.child(
                    button_for(
                        ("backup-step", index),
                        Command::Backup(Act::Step(delta)),
                        p,
                        cx,
                    )
                    .w(px(30.))
                    .child(label),
                )
            } else {
                stepper.child(
                    div()
                        .w(px(30.))
                        .text_center()
                        .text_color(rgb(p.muted))
                        .opacity(0.55)
                        .child(label),
                )
            };
        }
        let action = if dirty {
            primary("save-limit", Command::Backup(Act::Save), p, cx)
                .child(crate::tr("Применить лимит"))
        } else {
            primary("create-backup", Command::Backup(Act::Create), p, cx)
                .child(crate::tr("Создать копию"))
        };
        body=body.child(card(p)
            .child(row().justify_between()
                .child(row().child(crate::tr("Хранить копий")).child(stepper))
                .child(action))
            .child(sub(p).child(crate::tr("От 1 до 30. Сервер копирует изменения раз в сутки. При заполнении лимита новые копии заменяют старые, в том числе ручные."))));
        if let Some(message) = panel.success {
            body = body.child(
                row()
                    .child(icon(Symbol::Check, p.text))
                    .child(crate::tr(message)),
            )
        }
        let encrypted = self.io.store.as_ref().is_some_and(Store::encrypted);
        body = body.child(
            row()
                .justify_between()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::tr_format(
                            "Сохранено {count} из {total}",
                            &[
                                ("count", &panel.rolling.to_string()),
                                ("total", &list.limit.to_string()),
                            ],
                        )),
                )
                .child(
                    row()
                        .gap_1()
                        .when(encrypted, |d| d.child(icon(Symbol::Lock, p.muted)))
                        .child(sub(p).child(crate::tr(if encrypted {
                            "Копии зашифрованы"
                        } else {
                            "Без шифрования пространства"
                        }))),
                ),
        );
        if list.items.is_empty() {
            return body.child(sub(p).child(crate::tr(
                "Пока нет копий. Создайте первую вручную или дождитесь автоматической.",
            )));
        }

        let mut rows = div().flex().flex_col();
        for (i, item) in list
            .items
            .iter()
            .enumerate()
            .skip(panel.page * PAGE_SIZE)
            .take(PAGE_SIZE)
        {
            if i == panel.rolling.max(panel.page * PAGE_SIZE) && i >= panel.rolling {
                rows = rows.child(
                    row()
                        .py_2()
                        .justify_between()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(crate::tr_format(
                                    "Архивы сервера ({count})",
                                    &[("count", &(list.items.len() - panel.rolling).to_string())],
                                )),
                        )
                        .child(sub(p).child(crate::tr("Хранятся отдельно, вне лимита"))),
                );
            }
            rows = rows.child(divider(p)).child(
                row()
                    .py_2()
                    .justify_between()
                    .child(
                        row()
                            .child(details(item, p, self.library.language.locale()))
                            .when(i == 0 && panel.rolling > 0, |d| {
                                d.child(
                                    sub(p)
                                        .rounded_md()
                                        .bg(rgb(p.active))
                                        .px_2()
                                        .py_1()
                                        .child(crate::tr("Последняя")),
                                )
                            }),
                    )
                    .child(
                        button_for(
                            ("open-backup", i),
                            Command::Backup(Act::Restore(item.id.clone())),
                            p,
                            cx,
                        )
                        .child(crate::tr("Восстановить…")),
                    ),
            );
        }
        body = body.child(rows);
        let pages = list.items.len().div_ceil(PAGE_SIZE);
        if pages > 1 {
            body = body.child(
                row()
                    .justify_end()
                    .when(panel.page > 0, |d| {
                        d.child(
                            button("backup-prev", Act::Page(panel.page - 1), cx)
                                .child(crate::tr("Назад")),
                        )
                    })
                    .child(sub(p).child(format!("{} / {}", panel.page + 1, pages)))
                    .when(panel.page + 1 < pages, |d| {
                        d.child(
                            button("backup-next", Act::Page(panel.page + 1), cx)
                                .child(crate::tr("Далее")),
                        )
                    }),
            )
        }
        body
    }
}
