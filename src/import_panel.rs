use super::*;
use crate::import_ui::Action as Op;
use videron_map::note_import::Mode;
impl MapView {
    pub(super) fn import_panel(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut content = div().flex().flex_col().gap_3();
        let Some(panel) = self.library.importing.as_ref() else {
            return content;
        };
        let cancel = button_for("import-cancel", Command::Cancel, p, cx).child(crate::tr("Отмена"));
        if panel.busy {
            return content
                .child(
                    row()
                        .child(crate::activity::inline("import-progress", p))
                        .child(crate::tr("Читаю файлы и проверяю ссылки…")),
                )
                .child(row().justify_end().child(cancel));
        }
        if let Some(batch) = &panel.batch {
            let b = batch.preview();
            let name = if b.name.is_empty() {
                crate::tr_format("В папку «{name}»", &[("name", &panel.target)])
            } else {
                crate::tr_format("Новая папка «{name}»", &[("name", &b.name)])
            };
            content = content.child(div().font_weight(FontWeight::SEMIBOLD).child(name));
            let mut stats = div().flex().flex_wrap().gap_3();
            for (name, count) in [
                ("Заметки", b.notes),
                ("Подпапки", b.folders),
                ("Связи", b.links),
                ("Картинки", b.images),
                ("Вложения", b.attachments),
            ] {
                if count > 0 {
                    stats = stats.child(
                        row()
                            .gap_1()
                            .child(sub(p).child(crate::tr(name)))
                            .child(count.to_string()),
                    );
                }
            }
            let mut list = div()
                .flex()
                .flex_col()
                .gap_1()
                .rounded_md()
                .bg(rgb(p.bg))
                .p_3();
            for path in &b.sample {
                list = list.child(div().truncate().child(path.clone()));
            }
            if b.notes > b.sample.len() {
                list = list.child(sub(p).child(crate::tr_format(
                    "Ещё {count}",
                    &[("count", &(b.notes - b.sample.len()).to_string())],
                )));
            }
            content = content.child(stats).child(list);
            if b.unresolved > 0 {
                content = content.child(div().child(crate::tr_format(
                    "Ссылок без точной цели — {count}. Проверьте, все ли файлы выбраны.",
                    &[("count", &b.unresolved.to_string())],
                )));
            }
            if b.skipped > 0 {
                content = content.child(sub(p).child(crate::tr_format(
                    "Пропущено при чтении — {count}",
                    &[("count", &b.skipped.to_string())],
                )));
            }
            return content.child(
                row().justify_end().child(cancel).child(
                    primary("import-confirm", Command::Import(Op::Submit), p, cx)
                        .child(crate::tr("Импортировать")),
                ),
            );
        }
        content = content.child(sub(p).child(crate::tr(
            "На карте появится новая папка. Исходные файлы останутся на месте.",
        )));
        for (id, symbol, label, description, mode) in [
            (
                "import-vault",
                Symbol::Folder,
                "Папка Obsidian",
                "Хранилище или папка с Markdown и картинками",
                Some(Mode::Folder),
            ),
            (
                "import-zip",
                Symbol::Layers,
                "ZIP-архив",
                "Экспорт Obsidian или Notion в Markdown и CSV",
                Some(Mode::Zip),
            ),
            (
                "import-files",
                Symbol::List,
                "Выбрать документы",
                "Markdown, Excalidraw, CSV и TSV",
                Some(Mode::Files),
            ),
            (
                "add-files",
                Symbol::Plus,
                "Добавить на текущую карту",
                "Файлы, картинки и скрипты без новой папки",
                None,
            ),
        ] {
            if mode.is_none() {
                content = content.child(divider(p));
            }
            content = content.child(
                button_for(id, Command::Import(Op::Pick(mode)), p, cx)
                    .h(px(50.))
                    .justify_start()
                    .gap_3()
                    .child(icon(symbol, p.muted))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(crate::tr(label))
                            .child(sub(p).truncate().child(crate::tr(description))),
                    )
                    .child(icon(Symbol::Chevron, p.muted)),
            );
        }
        content
    }
}
