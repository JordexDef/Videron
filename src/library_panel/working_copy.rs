use super::*;
use library_ui::working_copy::{Action, Review};

impl MapView {
    pub(super) fn working_copy_panel(
        &self,
        review: &Review,
        store: &Store,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let linked = review.link.is_some();
        let delivered = self.copy_delivered(review);
        let location = review.path.to_string_lossy().into_owned();
        let mut body = div().flex().flex_col().gap_3().child(
            div()
                .rounded_md()
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.bg))
                .p_3()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    row()
                        .child(icon(
                            if store.encrypted() {
                                Symbol::Lock
                            } else {
                                Symbol::Folder
                            },
                            p.muted,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(self.display_space_name()),
                        )
                        .child(
                            button_for("copy-reveal", Command::Reveal, p, cx)
                                .child(sub(p).child(crate::tr("Показать в папке"))),
                        ),
                )
                .child(sub(p).truncate().text_ellipsis_middle().child(location))
                .child(sub(p).child(crate::tr(if delivered {
                    "Текущая версия сохранена на сервере"
                } else if linked {
                    "Сервер не подтвердил получение текущей версии"
                } else {
                    "Синхронизация с Videron Sync отключена"
                }))),
        );
        let cancel = |cx: &mut Context<Self>| {
            button_for("copy-back", Command::Cancel, p, cx).child(crate::tr(
                if review.action == Action::Options {
                    "Назад"
                } else {
                    "Отмена"
                },
            ))
        };
        match review.action {
            Action::Options => {
                if linked {
                    body = body.child(div().flex().flex_col().gap_1()
                        .child(button_for("copy-detach",Command::Copy(Action::Detach),p,cx)
                            .justify_start().child(icon(Symbol::Server,p.muted))
                            .child(crate::tr("Отключить синхронизацию…")))
                        .child(sub(p).px_2().child(crate::tr("Продолжить работу с файлами на этом компьютере."))))
                        .child(divider(p));
                }
                body.child(div().flex().flex_col().gap_1()
                    .child(button_for("copy-remove",Command::Copy(Action::Remove),p,cx)
                        .justify_start().text_color(rgb(danger(p))).child(icon(Symbol::Trash,danger(p)))
                        .child(crate::tr("Удалить копию с диска…")))
                    .child(sub(p).px_2().child(crate::tr(if linked {
                        "Удалить файл и историю из этой папки. Проект на сервере сохранится."
                    } else {
                        "Удалить файл и историю из этой папки."
                    }))))
                    .child(row().child(cancel(cx)))
            }
            Action::Detach => body
                .child(div().child(crate::tr("Файлы останутся на этом компьютере. Другие устройства продолжат обмен с сервером.")))
                .child(sub(p).child(crate::tr("Чтобы возобновить обмен, откройте настройки проекта на сервере и подключите эту папку снова.")))
                .child(row().justify_end().child(cancel(cx)).child(primary("copy-confirm", Command::Copy(Action::Confirm), p, cx)
                    .child(crate::tr("Отключить синхронизацию")))),
            Action::Remove => {
                let enabled = delivered || review.acknowledged;
                body.child(div().child(crate::tr(if linked {
                    "Файл Videron.space и его история будут удалены безвозвратно. Проект на сервере и посторонние файлы сохранятся."
                } else {
                    "Файл Videron.space и его история будут удалены безвозвратно. Остальные файлы в папке сохранятся."
                })))
                    .child(sub(p).child(crate::tr("Если папку синхронизирует облачный диск, он может удалить файлы и на других устройствах.")))
                    .when(!delivered, |d| d.child(
                        div().id("copy-ack").flex().items_center().gap_2().p_2().rounded_md()
                            .cursor_pointer().bg(tint(danger(p), 16))
                            .hover(move |d| d.bg(tint(danger(p), 27)))
                            .on_click(cx.listener(|v, _, w, cx| v.catalog_action(Command::Copy(Action::Acknowledge), w, cx)))
                            .child(div().flex_shrink_0().size(px(17.)).rounded_sm().border_1().border_color(rgb(danger(p)))
                                .when(review.acknowledged, |d| d.child(icon(Symbol::Check, danger(p)))))
                            .child(div().flex_1().text_color(rgb(danger(p))).child(crate::tr(if linked {
                                "Понимаю, что неотправленные правки будут потеряны"
                            } else {
                                "Понимаю, что это может быть единственная копия"
                            })))
                    ))
                    .child(row().justify_end().child(cancel(cx)).child(
                        primary("copy-confirm", Command::Copy(Action::Confirm), p, cx)
                            .bg(rgb(0xb22f33)).text_color(rgb(0xffffff))
                            .when(!enabled, |b| b.opacity(0.42).cursor_default())
                            .child(crate::tr("Удалить с диска"))
                    ))
            }
            _ => body,
        }
    }
}
