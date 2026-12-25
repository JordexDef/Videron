use super::*;
use crate::{
    acp_ui::{Form, Profile, Session},
    mcp_ui::Access,
};
use videron_map::acp::Status;

fn choice(
    id: &'static str,
    label: &'static str,
    selected: bool,
    action: Local,
    p: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    compact(id, label, Agent::Local(action), p, cx)
        .border_1()
        .border_color(rgb(p.line))
        .when(selected, |d| {
            d.bg(rgb(p.active))
                .border_color(rgb(p.outline[2]))
                .font_weight(FontWeight::SEMIBOLD)
        })
}

pub(super) fn launch(
    form: &Form,
    title: String,
    w: &Window,
    p: Palette,
    cx: &mut Context<MapView>,
) -> Div {
    let mut d = div().flex().flex_col().gap_3().child(
        row().child(sub(p).child(crate::tr("Заметка"))).child(
            div()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        ),
    );
    if form.resume {
        d = d.child(
            card(p)
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::tr("Продолжить диалог")),
                )
                .child(row().child(form.profile.name()).child("·").child(crate::tr(
                    if form.tasks {
                        "Управление задачами"
                    } else {
                        "Только чтение"
                    },
                )))
                .child(
                    sub(p).child(
                        form.cwd
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default(),
                    ),
                ),
        );
    } else {
        let profiles = Profile::ALL
            .into_iter()
            .zip([
                ("acp-opencode", "OpenCode"),
                ("acp-qwen", "Qwen Code"),
                ("acp-claude", "Claude"),
                ("acp-codex", "Codex"),
                ("acp-custom", "Своя команда"),
            ])
            .map(|(profile, (id, name))| {
                choice(
                    id,
                    name,
                    profile == form.profile,
                    Local::Profile(profile),
                    p,
                    cx,
                )
            });
        d = d.child(row().gap_1().flex_wrap().children(profiles));
        if form.profile == Profile::Custom {
            d = d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(sub(p).child(crate::tr("Программа ACP")))
                    .child(field_box(&form.command, w, p, cx))
                    .child(sub(p).child(crate::tr("Аргументы")))
                    .child(field_box(&form.args, w, p, cx)),
            );
        } else {
            let (command, args) = form.profile.command();
            d = d.child(sub(p).child(format!(
                    "{}  ·  {}",
                    form.profile.name(),
                    std::iter::once(command)
                        .chain(args.iter().copied())
                        .collect::<Vec<_>>()
                        .join(" ")
                )));
        }
        let folder = if let Some(path) = &form.cwd {
            row()
                .child(div().flex_1().min_w_0().child(path.display().to_string()))
                .child(compact(
                    "acp-folder",
                    "Изменить",
                    Agent::Local(Local::Folder),
                    p,
                    cx,
                ))
                .child(compact(
                    "acp-clear-folder",
                    "Убрать",
                    Agent::Local(Local::ClearFolder),
                    p,
                    cx,
                ))
        } else {
            row()
                .child(
                    compact(
                        "acp-folder",
                        "Выбрать папку…",
                        Agent::Local(Local::Folder),
                        p,
                        cx,
                    )
                    .border_1()
                    .border_color(rgb(p.line)),
                )
                .child(sub(p).child(crate::tr("Иначе файлы будут временными.")))
        };
        d=d.child(div().flex().flex_col().gap_1().child(sub(p).child(crate::tr("Рабочая папка"))).child(folder))
            .child(div().flex().flex_col().gap_1().child(sub(p).child(crate::tr("Доступ к заметке")))
                .child(row().gap_1()
                    .child(choice("acp-read","Только чтение",!form.tasks,Local::Rights(false),p,cx))
                    .child(choice("acp-tasks","Управление задачами",form.tasks,Local::Rights(true),p,cx)))
                .when(form.tasks,|d|d.child(sub(p).child(crate::tr("Агент сможет создавать связанные заметки и менять статус, вес и результат подзадач.")))));
    }
    d.child(div().flex().flex_col().gap_1()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(crate::tr("Поручение")))
            .child(field_box(&form.prompt,w,p,cx)))
        .child(sub(p).child(crate::tr("Запускайте только доверенные программы. Права на заметку не ограничивают доступ программы к компьютеру. Агент может отправить текст своему провайдеру.")))
        .child(row().justify_end()
            .child(compact("acp-back","Отмена",Agent::Back,p,cx))
            .child(commit("acp-start",if form.resume{"Продолжить"}else{"Запустить"},Agent::Local(Local::Start),p,cx)))
}

pub(super) fn session(
    a: &Access,
    s: &Session,
    title: String,
    p: Palette,
    cx: &mut Context<MapView>,
) -> Div {
    let color = match s.status() {
        Status::Failed => danger(p),
        Status::Permission => {
            if p.bg == DARK.bg {
                0xffcd74
            } else {
                0x9c5d00
            }
        }
        Status::Stopped => p.muted,
        _ => p.outline[2],
    };
    let mut d = div().flex().flex_col().gap_3().child(
        card(p)
            .child(
                row()
                    .child(div().size(px(8.)).rounded_full().bg(rgb(color)))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::tr(s.label())),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(a.client.name.clone()),
                    )
                    .when(!s.finished() && !s.stopping(), |d| {
                        d.child(
                            compact("acp-stop", "Остановить", Agent::Local(Local::Stop), p, cx)
                                .text_color(rgb(danger(p))),
                        )
                    }),
            )
            .child(
                row()
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .child(sub(p).child(crate::tr(if s.finished() || s.stopping() {
                        "Доступ завершён"
                    } else if a.tasks {
                        "Управление задачами"
                    } else {
                        "Только чтение"
                    }))),
            )
            .when_some(s.cwd.as_ref(), |d, path| {
                d.child(sub(p).child(path.display().to_string()))
            }),
    );
    if let Some(state) = &s.state {
        if let Some(request) = &state.permission {
            // The adapter provides the option text. Mark the effect ourselves
            // so that a misleading option name cannot disguise an approval.
            let choices = request
                .options
                .iter()
                .enumerate()
                .map(|(i, option)| {
                    let allow = option.kind == "allow_once";
                    let label = if allow {
                        "Разрешить один раз"
                    } else {
                        "Отклонить"
                    };
                    let desc = option.name.trim();
                    let button = command(
                        "acp-option",
                        i,
                        label,
                        Agent::Local(Local::Answer(request.id.clone(), Some(option.id.clone()))),
                        p,
                        cx,
                    )
                    .border_1()
                    .border_color(rgb(if allow {
                        p.outline[2]
                    } else {
                        p.line
                    }));
                    row()
                        .child(button)
                        .when(!desc.is_empty() && desc != crate::tr_owned(label), |d| {
                            d.child(sub(p).flex_1().min_w_0().child(desc.to_string()))
                        })
                })
                .collect::<Vec<_>>();
            d = d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::tr("Запрос агента")),
                    )
                    .child(request.title.clone())
                    .when(
                        !request.options.iter().any(|o| o.kind == "reject_once"),
                        |d| {
                            d.child(
                                row().child(
                                    compact(
                                        "acp-decline",
                                        "Отклонить запрос",
                                        Agent::Local(Local::Answer(request.id.clone(), None)),
                                        p,
                                        cx,
                                    )
                                    .text_color(rgb(danger(p))),
                                ),
                            )
                        },
                    )
                    .children(choices)
                    .child(sub(p).child(crate::tr("Если закрыть окно, запрос будет отклонён."))),
            );
        } else if !s.finished() && !state.activity.is_empty() {
            d = d.child(sub(p).child(state.activity.clone()));
        }
        if !state.text.is_empty() {
            d = d.child(divider(p)).child(
                div()
                    .id("acp-output")
                    .max_h(px(216.))
                    .overflow_y_scroll()
                    .child(state.text.clone()),
            );
        }
    }
    if let Some(error) = s.error_message() {
        d = d.child(div().text_color(rgb(danger(p))).child(crate::tr(error)));
    }
    if s.finished() {
        d = d.child(
            row()
                .justify_end()
                .flex_wrap()
                .child(compact(
                    "acp-dismiss",
                    "Готово",
                    Agent::Local(Local::Dismiss),
                    p,
                    cx,
                ))
                .child(
                    compact(
                        "acp-new",
                        "Новый запуск",
                        Agent::Local(Local::Open(false)),
                        p,
                        cx,
                    )
                    .border_1()
                    .border_color(rgb(p.line)),
                )
                .when(s.status() == Status::Failed && s.draft.is_some(), |d| {
                    d.child(commit(
                        "acp-edit",
                        "Исправить",
                        Agent::Local(Local::Edit),
                        p,
                        cx,
                    ))
                })
                .when(s.resume_id().is_some(), |d| {
                    d.child(commit(
                        "acp-continue",
                        "Продолжить диалог",
                        Agent::Local(Local::Open(true)),
                        p,
                        cx,
                    ))
                }),
        );
    } else if s.state.as_ref().is_none_or(|s| s.permission.is_none()) {
        d = d.child(sub(p).child(crate::tr(
            "Можно закрыть окно. К сеансу можно вернуться через индикатор в шапке.",
        )));
    }
    d
}
