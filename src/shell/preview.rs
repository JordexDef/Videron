//! The read-only preview is shared by history, search and file windows.
use super::*;

impl MapView {
    pub(super) fn read_only_preview(
        &self,
        i: usize,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let node = &self.scene().nodes[i];
        let rich = self.reader.active();
        let private = self.io.private.as_ref().filter(|n| n.id() == node.id);
        let locked = (node.locked
            || self
                .io
                .store
                .as_ref()
                .is_some_and(|s| s.protected(&node.id)))
            && private.is_none();
        let pane_width = if rich || self.can_return_search() {
            let available = viewport(w).x - 32.;
            if self.reader.large {
                available.min(1072.)
            } else {
                (available * 0.49).clamp(460., 660.)
            }
        } else {
            330.
        };
        let top = self.panel(w).map_or(16., |panel| {
            panel.origin.y + videron_map::floating::TITLE + 8.
        });
        div()
            .occlude()
            .absolute()
            .top(px(self.view_top() + top))
            .right_4()
            .w(px(pane_width))
            .max_h(px((self.map_size(w).y - top - 16.).max(0.)))
            .rounded_lg()
            .shadow_md()
            .border_1()
            .border_color(rgb(pal.line))
            .bg(rgb(pal.panel))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(16.))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(protected_title::label(
                                "preview-mask",
                                locked,
                                pal.text,
                                || {
                                    private
                                        .map(|n| {
                                            if n.title().is_empty() {
                                                crate::tr_owned("Без названия")
                                            } else {
                                                n.title().to_string()
                                            }
                                        })
                                        .unwrap_or_else(|| node.title.clone())
                                },
                            )),
                    )
                    .when(rich, |d| {
                        d.when(self.tasks.canvas.is_none() || !self.from_tasks(), |d| {
                            d.when(
                                self.reader.current.as_ref().is_some_and(|p| {
                                    p.document.blocks.iter().any(|b| {
                                        matches!(b, videron_map::legacy_content::Block::Drawing(_))
                                    })
                                }),
                                |d| {
                                    d.child(button(
                                        "actual-size",
                                        if self.reader.actual {
                                            "Уместить"
                                        } else {
                                            "100%"
                                        },
                                        Action::ActualSize,
                                        self.reader.actual,
                                        pal,
                                        cx,
                                    ))
                                },
                            )
                        })
                        .child(button(
                            "wider",
                            if self.reader.large {
                                "Свернуть"
                            } else {
                                "Шире"
                            },
                            Action::Wider,
                            false,
                            pal,
                            cx,
                        ))
                    })
                    .when(self.can_connect(), |d| {
                        d.child(
                            crate::session_panel::control("preview-links", pal, self.links_panel)
                                .child(crate::tr("Связи"))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.links_panel = !v.links_panel;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(button(
                        "close",
                        if self.from_tasks() {
                            "К задачам"
                        } else {
                            "Закрыть"
                        },
                        Action::Close,
                        false,
                        pal,
                        cx,
                    )),
            )
            .when(self.can_return_search(), |panel| {
                panel.child(self.reader_destination(pal, cx))
            })
            .when(self.io.store.is_some(), |panel| {
                panel.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .when(self.io.device.checking, |d| {
                            d.child(crate::tr("Открываю заметку…"))
                        })
                        .when(locked && !self.io.device.checking, |d| {
                            d.child(button(
                                "unlock-note",
                                "Открыть по паролю",
                                Action::UnlockNote,
                                true,
                                pal,
                                cx,
                            ))
                        })
                        .when(!locked, |d| {
                            d.child(self.ai_button(
                                node.id.clone(),
                                crate::ai_ui::AiButton::Short,
                                pal,
                                cx,
                            ))
                        })
                        .when(!locked, |d| {
                            d.child(button(
                                "rename-note",
                                "Переименовать",
                                Action::RenameNote,
                                false,
                                pal,
                                cx,
                            ))
                        })
                        .when(private.is_some(), |d| {
                            d.child(button(
                                "lock-note",
                                "Заблокировать",
                                Action::LockNote,
                                false,
                                pal,
                                cx,
                            ))
                        })
                        .when(!locked, |d| {
                            d.child(button(
                                "protect-note",
                                if private.is_some() {
                                    "Пароль…"
                                } else {
                                    "Задать пароль…"
                                },
                                Action::ProtectNote,
                                false,
                                pal,
                                cx,
                            ))
                        }),
                )
            })
            .when(self.io.device.note.saved, |panel| {
                panel.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(pal.muted))
                                .child(crate::tr("Автовход на устройстве")),
                        )
                        .child(self.forget_button(
                            "forget-note",
                            "Забыть ключ",
                            &self.io.device.note,
                            pal,
                            cx,
                        )),
                )
            })
            .when_some(self.io.device.note.message, |panel, msg| {
                panel.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(pal.muted))
                        .child(crate::tr(msg)),
                )
            })
            .child(
                div()
                    .id(SharedString::from(format!("preview-{}-{i}", self.idx)))
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(if self.at_data_match() {
                        div().into_any_element()
                    } else if rich {
                        self.read_blocks(pane_width - 34., pal, cx)
                    } else {
                        div()
                            .text_size(px(14.))
                            .line_height(px(22.))
                            .child(
                                private
                                    .map(|n| n.plain())
                                    .unwrap_or_else(|| node.plain.clone()),
                            )
                            .into_any_element()
                    })
                    .children(
                        self.related_notes(i, pal, cx)
                            .into_iter()
                            .map(|card| div().mt_3().child(card)),
                    ),
            )
    }
}
