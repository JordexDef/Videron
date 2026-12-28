use super::*;
use crate::space_protection::{Action as Shield, Destination, Form};

impl MapView {
    pub(super) fn protection_panel(
        &self,
        form: &Form,
        store: &Store,
        w: &Window,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let adopt = form.destination.adopt();
        let title = self
            .library
            .server
            .project_for(store.path())
            .map(|(proj, _)| proj.display_name(crate::tr_owned))
            .unwrap_or_else(|| store.current_space().name);
        let mut summary = div().flex().flex_col().gap_1().child(
            row().child(icon(Symbol::Lock, p.text)).child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            ),
        );
        summary=match &form.destination {
            Destination::Inline=>summary
                .child(sub(p).child(crate::tr("Перенесём это пространство из личной библиотеки в отдельную защищённую папку. Остальные пространства останутся в библиотеке."))),
            Destination::Folder=>summary
                .child(sub(p).child(crate::tr("Зашифруем заметки, вложения и историю в этой папке. Проверьте, что другие устройства завершили синхронизацию.")))
                .child(sub(p).truncate().text_ellipsis_middle().child(store.path().to_string_lossy().into_owned())),
            Destination::Server(_,policy,origin)=>{
                let mut d=summary.child(sub(p).truncate().child(origin.clone()));
                if adopt {
                    d=d.child(div().child(crate::tr("На другом устройстве включили шифрование.")))
                        .child(sub(p).child(crate::tr("Введите пароль пространства. Зашифруем эту рабочую копию вместе с несинхронизированными правками, затем сверим их с сервером.")));
                } else {
                    d=d.child(sub(p).child(crate::tr("Зашифруем заметки, вложения и историю на компьютере и сервере. Название проекта останется видимым.")))
                        .child(if policy.managed {crate::tr_format("Резервных копий для шифрования на сервере — {count}", &[("count", &policy.count.to_string())])} else {crate::tr_owned("Сервер не управляет резервными копиями.")})
                        .child(sub(p).child(crate::tr("На остальных устройствах потребуется ввести этот пароль.")));
                }
                d
            }
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(summary)
            .child(divider(p))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(sub(p).child(crate::tr(if adopt {
                        "Пароль пространства"
                    } else {
                        "Новый пароль · от 8 символов"
                    })))
                    .child(field_box(&form.password, w, p, cx)),
            );
        if let Some(again) = &form.again {
            body=body.child(div().flex().flex_col().gap_1()
                .child(sub(p).child(crate::tr("Повторите пароль")))
                .child(field_box(again,w,p,cx)))
                .child(sub(p).child(crate::tr("Сохраните пароль в надёжном месте. Внешние копии и файлы на других устройствах пока останутся без изменений.")));
        }
        if session::device(cx).is_some() {
            body = body.child(server_panel::switch(
                "remember-protection",
                Command::Shield(Shield::Remember),
                "Запомнить на этом устройстве",
                form.remember,
                p,
                cx,
            ));
            if form.remember
                && let Some(enabled) = form.touch_id
            {
                body = body.child(server_panel::switch(
                    "protection-touch-id",
                    Command::Shield(Shield::TouchId),
                    "Требовать Touch ID",
                    enabled,
                    p,
                    cx,
                ));
            }
        }
        if self.quick.draft_count() > 0 {
            body=body.child(sub(p).text_color(rgb(danger(p))).child(crate::tr("Черновики быстрых записей этого пространства будут очищены. Сначала сохраните нужные записи.")));
        }
        body.child(
            row()
                .justify_end()
                .child(
                    button_for("cancel-protection", Command::Shield(Shield::Back), p, cx)
                        .child(crate::tr("Назад")),
                )
                .child(
                    primary("confirm-protection", Command::Shield(Shield::Apply), p, cx).child(
                        crate::tr(if adopt {
                            "Разблокировать и сверить"
                        } else {
                            "Зашифровать"
                        }),
                    ),
                ),
        )
    }
}
