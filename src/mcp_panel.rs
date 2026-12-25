use super::*;
use crate::acp_ui::Action as Local;
use crate::mcp_ui::Action as Agent;
#[path = "acp_panel.rs"]
mod adapter;

fn compact(
    id: &'static str,
    label: &'static str,
    action: Agent,
    p: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    session_panel::password_control(id, p)
        .on_click(
            cx.listener(move |v, _, w, cx| v.catalog_action(Command::Agent(action.clone()), w, cx)),
        )
        .child(crate::tr(label))
}

fn command(
    id: &'static str,
    n: usize,
    label: &'static str,
    action: Agent,
    p: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    let b = button_for((id, n), Command::Agent(action), p, cx).child(crate::tr(label));
    #[cfg(feature = "screenshots")]
    let b = crate::library_checks::watch_filter(b.relative(), format!("{id}-{n}"));
    b
}
fn commit(
    id: &'static str,
    label: &'static str,
    action: Agent,
    p: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    let b = primary(id, Command::Agent(action), p, cx).child(crate::tr(label));
    #[cfg(feature = "screenshots")]
    let b = crate::library_checks::watch_filter(b.relative(), id);
    b
}
fn card(p: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .rounded_md()
        .border_1()
        .border_color(rgb(p.line))
        .bg(rgb(p.bg))
        .p_3()
}

impl MapView {
    pub(super) fn agent_panel(&self, w: &Window, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut d = div().flex().flex_col().gap_3();
        let (Some(panel), Some(store)) = (&self.library.agents, &self.io.store) else {
            return d;
        };
        let title = |id: &str| {
            store
                .public_title(id)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| crate::tr_owned("Без названия"))
        };
        let target = panel.target.as_deref().filter(|id| store.mcp_allowed(id));
        if let Some(form) = &panel.launch
            && let Some(id) = target
        {
            return adapter::launch(form, title(id), w, p, cx);
        }
        if let Some(a) = &self.library.shared_note
            && let Some(run) = &a.acp
        {
            return adapter::session(a, run, title(&a.root), p, cx);
        }
        if let Some((client, remove)) = &panel.confirm {
            d = d.child(heading().truncate().child(client.name.clone()));
            if *remove {
                d=d.child(crate::tr("Забыть агента на этом компьютере? Старая конфигурация больше не откроет заметки."));
            } else if let Some(id) = target {
                d=d.child(card(p).child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(title(id)))
                    .child(row().gap_1().children([(false,"agent-read","Только чтение"),(true,"agent-tasks","Управление задачами")].map(|(tasks,id,label)|{
                        compact(id,label,Agent::Mode(tasks),p,cx).border_1().border_color(rgb(p.line))
                            .when(tasks==panel.tasks,|b|b.bg(rgb(p.active)).border_color(rgb(p.outline[2])).child("✓"))
                    }))))
                    .child(crate::tr("Агент сможет читать текст, таблицы, рисунки и связанные подзадачи. Он может отправлять полученные данные своему провайдеру."))
                    .when(panel.tasks,|d| d.child(crate::tr("Агент сможет создавать связанные заметки и менять статус, вес и результат подзадач. Текст основной заметки останется без изменений.")))
                    .child(sub(p).child(crate::tr("Блокировка, смена пространства и выход завершают доступ. Уже полученные данные останутся у агента.")))
                    .when(self.library.shared_note.is_some(),|d|d.child(sub(p).child(crate::tr("Предыдущий доступ будет завершён."))));
            } else {
                return d.child(crate::tr("Эту заметку нельзя открыть для агента."));
            }
            return d.child(
                row()
                    .justify_end()
                    .child(compact("agent-cancel", "Отмена", Agent::Back, p, cx))
                    .child(commit(
                        "agent-confirm",
                        if *remove {
                            "Забыть агента"
                        } else if panel.tasks {
                            "Разрешить управление"
                        } else {
                            "Разрешить чтение"
                        },
                        Agent::Confirm,
                        p,
                        cx,
                    )),
            );
        }
        if let Some(input) = &self.library.name {
            return d.child(sub(p).child(crate::tr("Имя агента на этом компьютере")))
                .child(field_box(input,w,p,cx))
                .child(crate::tr("Вставьте скопированный JSON в настройки MCP вашего клиента. Заметки останутся закрыты, пока вы не разрешите чтение."))
                .child(sub(p).child(crate::tr("Настройки содержат секретный ключ. Не отправляйте их в чат.")))
                .child(row().justify_end().child(compact("agent-cancel","Отмена",Agent::Back,p,cx))
                    .child(commit("agent-register",if panel.busy{"Сохраняем…"}else{"Добавить и скопировать настройки"},Agent::Register,p,cx)));
        }
        if let Some(access) = &self.library.shared_note {
            d = d.child(
                card(p)
                    .child(
                        row()
                            .child(div().size(px(8.)).rounded_full().bg(rgb(p.outline[2])))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(access.client.name.clone()),
                            )
                            .child(
                                compact("agent-stop", "Отозвать доступ", Agent::Stop, p, cx)
                                    .text_color(rgb(danger(p))),
                            ),
                    )
                    .child(div().truncate().child(title(&access.root)))
                    .child(
                        row()
                            .child(sub(p).child(crate::tr(if access.tasks {
                                "Управление задачами"
                            } else {
                                "Только чтение"
                            })))
                            .child(sub(p).child("·"))
                            .child(sub(p).child(crate::tr(access.status))),
                    ),
            );
        }
        if let Some(status) = panel.status {
            d = d.child(sub(p).child(crate::tr(status)));
        }
        if let Some(id) = target {
            if !self
                .library
                .shared_note
                .as_ref()
                .is_some_and(|a| a.root == id)
            {
                d = d.child(
                    card(p).child(
                        row()
                            .justify_between()
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(sub(p).child(crate::tr("Выбранная заметка")))
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(title(id)),
                                    ),
                            )
                            .when(self.library.shared_note.is_none(), |d| {
                                d.child(commit(
                                    "acp-open",
                                    "Запустить агента…",
                                    Agent::Local(Local::Open(false)),
                                    p,
                                    cx,
                                ))
                            }),
                    ),
                );
            }
        } else if panel.target.is_some() {
            d=d.child(sub(p).child(crate::tr("Заметки с отдельным паролем или учётными данными недоступны через MCP. Для ручной передачи проверьте текст перед отправкой.")));
        } else if self.library.shared_note.is_none() {
            d = d.child(crate::tr(
                "Выберите заметку на карте или в редакторе и нажмите «ИИ-агент», чтобы дать доступ или запустить агента.",
            ));
        }
        d = d.child(
            row()
                .justify_between()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::tr("Внешние клиенты MCP")),
                )
                .child(
                    compact("agent-add", "+ Добавить агента", Agent::Add, p, cx)
                        .border_1()
                        .border_color(rgb(p.line)),
                ),
        );
        if panel.busy {
            return d.child(
                row()
                    .child(crate::activity::inline("mcp-progress", p).after(150))
                    .child(sub(p).child(crate::tr("Загрузка…"))),
            );
        }
        if panel.clients.is_empty() {
            return d.child(sub(p).child(crate::tr("Добавьте агенту Videron как сервер MCP. Настроить подключение достаточно один раз.")));
        }
        for (i, c) in panel.clients.iter().enumerate() {
            let shared = self
                .library
                .shared_note
                .as_ref()
                .is_some_and(|a| a.client.id == c.id && Some(a.root.as_str()) == target);
            d = d.child(divider(p)).child(
                row()
                    .gap_1()
                    .child(div().min_w_0().flex_1().truncate().child(c.name.clone()))
                    .when(target.is_some(), |d| {
                        d.child(
                            command(
                                "agent-share",
                                i,
                                if shared {
                                    "Изменить права"
                                } else {
                                    "Дать доступ"
                                },
                                Agent::Ask(c.clone(), false),
                                p,
                                cx,
                            )
                            .bg(rgb(p.active)),
                        )
                    })
                    .child(command(
                        "agent-copy",
                        i,
                        "Скопировать JSON",
                        Agent::Copy(c.id.clone()),
                        p,
                        cx,
                    ))
                    .child(
                        command(
                            "agent-forget",
                            i,
                            "Забыть",
                            Agent::Ask(c.clone(), true),
                            p,
                            cx,
                        )
                        .text_color(rgb(p.muted)),
                    ),
            );
        }
        d.child(sub(p).child(crate::tr("JSON содержит ключ для клиента MCP. Если переместили Videron, скопируйте настройки заново.")))
    }
}
