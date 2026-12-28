use super::*;
use server_ui::{DeviceAction as Act, Devices};
use videron_map::sync_server::Device;

fn activity(time: i64) -> String {
    if time > 0
        && let Ok(timestamp) = jiff::Timestamp::from_millisecond(time)
    {
        let local = jiff::tz::TimeZone::system().to_datetime(timestamp);
        let date = crate::backup_ui::calendar_day(local, !crate::language_ui::russian());
        let time = format!("{:02}:{:02}", local.hour(), local.minute());
        return crate::tr_format("{date} в {time}", &[("date", &date), ("time", &time)]);
    }
    crate::tr_owned("Нет данных об активности")
}

fn label(d: &Device) -> String {
    if d.legacy {
        crate::tr_owned("Старые подключения и коды")
    } else {
        d.name.clone()
    }
}

fn details(d: &Device, p: Palette) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(label(d)),
        )
        .child(
            sub(p)
                .truncate()
                .child(format!("{}   ·   {}", &d.id[..8], activity(d.last_seen))),
        )
}

impl MapView {
    pub(super) fn device_panel(
        &self,
        panel: &Devices,
        w: &Window,
        p: Palette,
        good: u32,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut body = div().flex().flex_col().gap_3();
        let server = &self.library.server;
        let origin = server
            .access
            .as_ref()
            .map_or("", |a| a.origin())
            .trim_start_matches("https://")
            .to_owned();
        if let Some(target) = &panel.target {
            return body.child(heading().child(crate::tr(if target.legacy {
                "Отключить все старые подключения?"
            } else {
                "Отозвать доступ устройства?"
            }))).child(row().child(icon(Symbol::Computer, p.muted)).child(details(target, p)))
            .child(divider(p))
            .child(div().truncate().child(origin))
            .child(sub(p).child(crate::tr(if target.legacy {
                "Старые коды и общий ключ перестанут работать для всех проектов этого сервера. Устройства с личными ключами останутся подключёнными."
            } else {
                "Устройство потеряет доступ ко всем проектам этого сервера. Если оно сейчас без сети, сервер отклонит следующий запрос."
            })))
            .child(sub(p).child(crate::tr("Файлы на устройстве останутся. Зная пароль сервера, можно войти снова.")))
            .when(panel.busy(), |d| d.child(row().child(crate::activity::inline("revoke-progress",p)).child(sub(p).child(crate::tr("Отзываю доступ…")))))
            .when(!panel.busy(), |d| d.child(row().justify_between()
                .child(button_for("device-cancel", Command::Device(Act::Back), p, cx).child(crate::tr("Отмена")))
                .child(button_for("device-revoke", Command::Device(Act::Revoke(target.id.clone())), p, cx)
                    .text_color(rgb(danger(p))).bg(tint(danger(p), 0x18)).child(crate::tr("Отозвать доступ")))));
        }
        let busy = panel.busy() || server.busy;
        body = body.child(
            row()
                .justify_between()
                .child(div().flex_1().min_w_0().truncate().child(origin))
                .when(!busy && panel.password.is_none(), |r| {
                    r.child(
                        button_for("device-refresh", Command::Device(Act::Open), p, cx)
                            .child(crate::tr("Обновить")),
                    )
                }),
        );
        if let Some(input) = &panel.password {
            body = body.child(sub(p).child(crate::tr("Вы вошли по общему ключу. Подтвердите пароль сервера, чтобы выдать этому компьютеру отдельный ключ и управлять устройствами.")))
                .child(crate::tr("Пароль сервера"))
                .child(field_box(input, w, p, cx))
                .when(!busy, |d| d.child(row().justify_end().child(
                    primary("device-verify", Command::Device(Act::Verify), p, cx).child(crate::tr("Подтвердить пароль")))));
        } else if !panel.rows.is_empty() {
            body = body.child(sub(p).child(crate::tr("Доступ ко всем проектам сервера. Под именем указаны ID и время последнего обращения.")))
                .child(divider(p));
            let mut list = div().id("device-list").max_h(px(338.)).overflow_y_scroll();
            for (i, d) in panel.rows.iter().enumerate() {
                list = list.child(
                    row()
                        .py_2()
                        .gap_3()
                        .child(icon(
                            if d.legacy {
                                Symbol::Lock
                            } else {
                                Symbol::Computer
                            },
                            p.muted,
                        ))
                        .child(details(d, p))
                        .when(d.current, |r| {
                            r.child(
                                sub(p)
                                    .flex_shrink_0()
                                    .rounded_md()
                                    .py_1()
                                    .px_2()
                                    .text_color(rgb(good))
                                    .bg(tint(good, 0x18))
                                    .child(crate::tr("Это устройство")),
                            )
                        })
                        .when(!d.current && !busy, |r| {
                            r.child(
                                button_for(
                                    ("device-ask", i),
                                    Command::Device(Act::Ask(d.id.clone())),
                                    p,
                                    cx,
                                )
                                .flex_shrink_0()
                                .text_color(rgb(danger(p)))
                                .child(crate::tr("Отозвать…")),
                            )
                        }),
                );
            }
            body = body.child(list).child(divider(p));
            if panel.revoked {
                body = body.child(
                    row()
                        .text_color(rgb(good))
                        .child(icon(Symbol::Check, good))
                        .child(crate::tr("Доступ отозван. Локальные файлы сохранены.")),
                );
            }
            body = body.child(sub(p).child(crate::tr(
                "Чтобы отключить этот компьютер, вернитесь назад и выберите «Выйти с сервера».",
            )));
        }
        if busy {
            body = body.child(
                row()
                    .child(crate::activity::inline("devices-progress", p))
                    .child(sub(p).child(crate::tr(if panel.password.is_some() {
                        "Проверяю пароль…"
                    } else {
                        "Обновляю список…"
                    }))),
            );
        }
        if let Some(error) = panel.error.or(server.error) {
            body = body.child(
                sub(p)
                    .text_color(rgb(danger(p)))
                    .child(crate::tr(error.message())),
            );
        }
        body
    }
}
