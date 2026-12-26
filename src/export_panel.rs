use super::*;
use crate::export_ui::Action as Op;
use videron_map::note_export::{Format, Summary};

fn stats(p: Palette, s: Summary) -> Div {
    let mut line = row().flex_wrap().gap_3();
    for (name, count) in [
        ("Заметки", s.notes),
        ("Подпапки", s.folders),
        ("Связи", s.links),
        ("Картинки", s.images),
        ("Вложения", s.attachments),
    ] {
        if count > 0 || name == "Заметки" {
            line = line.child(
                row()
                    .gap_1()
                    .child(sub(p).child(crate::tr(name)))
                    .child(count.to_string()),
            );
        }
    }
    line
}

impl MapView {
    pub(super) fn export_panel(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut content = div().flex().flex_col().gap_3();
        let Some(panel) = self.library.exporting.as_ref() else {
            return content;
        };
        let cancel = button_for("export-close", Command::Cancel, p, cx);
        if let Some((path, format, s)) = &panel.done {
            let help = match format {
                Format::Zip => "Распакуйте ZIP и откройте полученную папку как хранилище Obsidian.",
                Format::Folder => {
                    "В Obsidian выберите «Открыть папку как хранилище» и укажите эту папку."
                }
            };
            content = content
                .child(
                    row()
                        .child(icon(Symbol::Check, p.text))
                        .child(crate::tr("Копия сохранена")),
                )
                .child(
                    div().rounded_md().bg(rgb(p.bg)).p_3().child(
                        path.display()
                            .to_string()
                            .trim_start_matches(r"\\?\")
                            .to_owned(),
                    ),
                )
                .child(stats(p, *s));
            if s.skipped_images + s.omitted_drawings > 0 {
                content = content.child(sub(p).child(crate::tr_format("Пропущено изображений — {images}. Рисунков с пропущенными фигурами — {drawings}.", &[("images", &s.skipped_images.to_string()), ("drawings", &s.omitted_drawings.to_string())])));
            }
            if s.attachments > 0 {
                content = content.child(sub(p).child(
                    crate::tr("Вложения сохранены в _attachments с расширением .bin. В ссылках остались исходные имена."),
                ));
            }
            let saved = path.clone();
            return content.child(sub(p).child(crate::tr(help))).child(
                row()
                    .justify_end()
                    .child(
                        control("export-show", p, false)
                            .child(icon(Symbol::Folder, p.muted))
                            .child(crate::tr("Показать в папке"))
                            .on_click(move |_, _, cx| cx.reveal_path(&saved)),
                    )
                    .child(
                        primary("export-done", Command::Cancel, p, cx).child(crate::tr("Готово")),
                    ),
            );
        }
        let s = panel.summary();
        let scope = |i: usize| {
            let f = &panel.source.folders()[i];
            if i == 0 {
                crate::tr_format("Всё пространство · {name}", &[("name", &f.name)])
            } else {
                f.name.clone()
            }
        };
        if panel.busy {
            return content
                .child(scope(panel.index))
                .child(stats(p, s))
                .child(divider(p))
                .child(
                    row()
                        .justify_between()
                        .child(
                            row()
                                .child(crate::activity::inline("export-progress", p))
                                .child(crate::tr("Подготовка файлов…")),
                        )
                        .child(cancel.child(crate::tr("Отмена"))),
                );
        }
        let list = panel.source.folders();
        let title = div()
            .min_w_0()
            .flex_1()
            .truncate()
            .child(scope(panel.index));
        if list.len() > 1 {
            content = content.child(
                button_for("export-scope", Command::Export(Op::Scope), p, cx)
                    .h(px(38.))
                    .bg(rgb(p.bg))
                    .border_1()
                    .border_color(rgb(p.line))
                    .child(icon(
                        if panel.index == 0 {
                            Symbol::Layers
                        } else {
                            Symbol::Folder
                        },
                        p.muted,
                    ))
                    .child(title)
                    .child(sub(p).child(crate::tr(if panel.choosing {
                        "Свернуть"
                    } else {
                        "Изменить"
                    })))
                    .child(icon(Symbol::Chevron, p.muted)),
            );
        } else {
            content = content.child(title)
        }
        if panel.choosing {
            let count = list.len();
            let entity = cx.entity();
            let cursor = panel.cursor;
            let source = panel.source.clone();
            let rows = uniform_list("export-folders", count, move |range, _, _| {
                range
                    .map(|i| {
                        let target = entity.clone();
                        let f = &source.folders()[i];
                        let label = if i == 0 {
                            crate::tr_format("Всё пространство · {name}", &[("name", &f.name)])
                        } else {
                            f.name.clone()
                        };
                        control(("export-folder", i), p, i == cursor)
                            .w_full()
                            .h(px(34.))
                            .pl(px(8. + 12. * f.depth.min(12) as f32))
                            .child(icon(
                                if i == 0 {
                                    Symbol::Layers
                                } else {
                                    Symbol::Folder
                                },
                                p.muted,
                            ))
                            .child(div().min_w_0().flex_1().truncate().child(label))
                            .child(sub(p).child(f.summary().notes.to_string()))
                            .child(
                                div()
                                    .w(px(16.))
                                    .when(i == cursor, |d| d.child(icon(Symbol::Check, p.text))),
                            )
                            .on_click(move |_, w, cx| {
                                target.update(cx, |v, cx| {
                                    v.catalog_action(Command::Export(Op::Select(i)), w, cx)
                                })
                            })
                    })
                    .collect::<Vec<_>>()
            })
            .track_scroll(&panel.scroll)
            .h(px(34. * count.min(8) as f32))
            .w_full();
            return content.child(rows);
        }
        content = content.child(stats(p, s));
        if s.skipped_protected + s.redacted_credentials > 0 {
            let mut messages = vec![];
            if s.skipped_protected > 0 {
                messages.push(crate::tr_format(
                    "Заметки под отдельным паролем — {count}",
                    &[("count", &s.skipped_protected.to_string())],
                ))
            }
            if s.redacted_credentials > 0 {
                messages.push(crate::tr_format(
                    "Блоки учётных данных — {count}",
                    &[("count", &s.redacted_credentials.to_string())],
                ))
            }
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(crate::tr("Не попадут в копию"))
                    .children(messages.into_iter().map(|message| sub(p).child(message))),
            );
        }
        if s.notes == 0 {
            return content
                .child(crate::tr("Здесь нет заметок, доступных для экспорта."))
                .child(
                    row()
                        .justify_end()
                        .child(cancel.child(crate::tr("Закрыть"))),
                );
        }
        content=content.child(sub(p).child(crate::tr("Папки и связи между выбранными заметками сохранятся. Изображения и файлы попадут в _attachments. Фигуры с холста не переносятся.")));
        if panel.source.encrypted() {
            content = content.child(
                button_for("export-consent", Command::Export(Op::Confirm), p, cx)
                    .justify_start()
                    .px_0()
                    .child(
                        div()
                            .w(px(18.))
                            .h(px(18.))
                            .rounded_sm()
                            .border_1()
                            .border_color(rgb(p.muted))
                            .when(panel.consent, |d| d.child(icon(Symbol::Check, p.text))),
                    )
                    .child(crate::tr("Создать копию без шифрования на этом компьютере")),
            );
        }
        content = content.child(divider(p));
        for (id, kind, symbol, title, description) in [
            (
                "export-folder",
                Format::Folder,
                Symbol::Folder,
                "Папка Markdown",
                "Создать хранилище для Obsidian",
            ),
            (
                "export-zip",
                Format::Zip,
                Symbol::Layers,
                "ZIP-архив",
                "Те же файлы в одном архиве без пароля",
            ),
        ] {
            let enabled = panel.enabled();
            content = content.child(
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded_md()
                    .px_2()
                    .h(px(50.))
                    .when(enabled, |d| {
                        d.cursor_pointer()
                            .hover(move |d| d.bg(rgb(p.hover())))
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.catalog_action(Command::Export(Op::Pick(kind)), w, cx)
                            }))
                    })
                    .when(!enabled, |d| d.opacity(0.52))
                    .child(icon(symbol, p.muted))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(crate::tr(title))
                            .child(sub(p).truncate().child(crate::tr(description))),
                    )
                    .child(icon(Symbol::Chevron, p.muted)),
            );
        }
        content
    }
}
