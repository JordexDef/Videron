//! Security settings for the current workspace, note and device.
use super::*;

impl MapView {
    pub(super) fn security_settings(
        &self,
        store: &Store,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let file = &self.io.device.file;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .when_some(self.library.current.as_ref(), |d, current| {
                d.child(
                    row().child(icon(Symbol::Layers, p.muted)).child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(current.name.clone()),
                    ),
                )
            })
            .when(!store.library(), |d| {
                d.child(sub(p).child(crate::tr(if store.encrypted() {
                    "Файл защищён паролем"
                } else {
                    "Файл без пароля"
                })))
            })
            .when(self.library.cleanup_pending, |d| {
                d.child(
                    button_for(
                        "finish-protection",
                        Command::Shield(space_protection::Action::Cleanup),
                        p,
                        cx,
                    )
                    .text_color(rgb(danger(p)))
                    .child(crate::tr("Завершить очистку старой истории")),
                )
            })
            .when(
                if store.library() {
                    self.library
                        .profile
                        .as_ref()
                        .is_some_and(|pr| pr.personal() == store.path())
                } else {
                    !store.encrypted() && (store.shared_folder() || store.can_start_history())
                },
                |d| {
                    d.when(store.library(), |d| {
                        d.child(sub(p).child(crate::tr(
                            "Только это пространство переедет в отдельную папку со своим паролем.",
                        )))
                    })
                    .child(
                        row().child(
                            button_for(
                                "protect-space",
                                Command::Shield(space_protection::Action::Open),
                                p,
                                cx,
                            )
                            .bg(rgb(p.active))
                            .child(icon(Symbol::Lock, p.text))
                            .child(crate::tr(
                                if store.library() && store.encrypted() {
                                    "Отдельный пароль пространства…"
                                } else {
                                    "Зашифровать пространство…"
                                },
                            )),
                        ),
                    )
                },
            )
            .when(store.library(), |d| {
                d.child(divider(p))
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
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(crate::tr(
                                if store.encrypted() {
                                    "Личная библиотека защищена"
                                } else {
                                    "Личная библиотека без пароля"
                                },
                            ))),
                    )
                    .child(sub(p).child(crate::tr(
                        "Общий пароль для всех пространств личной библиотеки.",
                    )))
            })
            .when(
                store.library()
                    && self
                        .library
                        .profile
                        .as_ref()
                        .is_none_or(|pr| pr.personal() == store.path()),
                |d| {
                    d.child(
                        row()
                            .flex_wrap()
                            .child(
                                file_action(
                                    "library-password",
                                    if store.encrypted() {
                                        "Сменить пароль…"
                                    } else {
                                        "Задать пароль библиотеки…"
                                    },
                                    Action::LibraryPassword(false),
                                    p,
                                    cx,
                                )
                                .bg(rgb(p.active))
                                .text_color(rgb(p.highlight)),
                            )
                            .when(store.encrypted(), |r| {
                                r.child(file_action(
                                    "library-remove-password",
                                    "Снять пароль…",
                                    Action::LibraryPassword(true),
                                    p,
                                    cx,
                                ))
                            }),
                    )
                },
            )
            .when(file.saved, |d| {
                d.child(self.forget_button(
                    "forget-file",
                    "Забыть ключ на этом устройстве",
                    file,
                    p,
                    cx,
                ))
            })
            .when_some(file.message, |d, msg| d.child(sub(p).child(crate::tr(msg))))
            .child(divider(p))
            .child(self.idle_controls(p, cx))
            .child(
                row().justify_end().child(
                    session_panel::password_control("manual-lock", p)
                        .child(icon(Symbol::Lock, p.text))
                        .child(crate::tr("Заблокировать"))
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.dismiss_session_menu(w, cx);
                            session::lock_all(cx);
                        })),
                ),
            )
    }
}
