//! Settings share one stable frame, including the existing permission,
//! microphone, server and extension forms.
use super::*;
use crate::settings::Section;

fn setting(
    id: &'static str,
    action: Command,
    p: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    let b = button_for(id, action, p, cx);
    #[cfg(feature = "screenshots")]
    let b = crate::library_checks::watch_filter(b.relative(), id);
    b
}

fn card(p: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_3()
        .rounded(px(11.))
        .bg(rgb(p.bg))
        .border_1()
        .border_color(rgb(p.divider()))
}

fn section_link(
    id: &'static str,
    label: &'static str,
    command: Command,
    p: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    crate::accessible_button(setting(id, command, p, cx), id, crate::tr(label))
        .justify_start()
        .h(px(36.))
        .child(crate::tr(label))
        .child(div().flex_1())
        .child(icon(Symbol::Chevron, p.muted))
}

fn preview_half(p: Palette, left: bool) -> Div {
    let mut scene = div()
        .relative()
        .flex_1()
        .h_full()
        .bg(rgb(p.bg))
        .when(left, |d| d.rounded_tl(px(6.)).rounded_bl(px(6.)))
        .when(!left, |d| d.rounded_tr(px(6.)).rounded_br(px(6.)));
    if left {
        scene = scene.child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(px(23.))
                .rounded_tl(px(6.))
                .rounded_bl(px(6.))
                .bg(rgb(p.panel))
                .border_r_1()
                .border_color(rgb(p.line))
                .child(
                    div()
                        .absolute()
                        .top(px(9.))
                        .left(px(5.))
                        .size(px(7.))
                        .rounded_sm()
                        .bg(rgb(p.muted)),
                )
                .children([25., 32., 39.].map(|y| {
                    div()
                        .absolute()
                        .left(px(5.))
                        .top(px(y))
                        .w(px(12.))
                        .h(px(2.))
                        .rounded_md()
                        .bg(rgb(p.line))
                })),
        );
    }
    let dot = |x, y, d, color| {
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .size(px(d))
            .rounded_full()
            .border_1()
            .border_color(rgb(color))
            .bg(rgb(p.bg))
            .child(div().size_full().rounded_full().bg(tint(color, 0x52)))
    };
    scene
        .child(
            canvas(
                |_, _, _| (),
                move |b, _, w, _| {
                    let start = if left { (40., 46.) } else { (0., 31.) };
                    let end = if left {
                        (f32::from(b.size.width), 31.)
                    } else {
                        (34., 21.)
                    };
                    let mut path = PathBuilder::stroke(px(1.));
                    let at = |x, y| b.origin + point(px(x), px(y));
                    path.move_to(at(start.0, start.1));
                    path.line_to(at(end.0, end.1));
                    if !left {
                        path.move_to(at(10., 28.));
                        path.line_to(at(22., 50.));
                    }
                    if let Ok(path) = path.build() {
                        w.paint_path(path, rgb(p.muted));
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .when(left, |s| s.child(dot(32., 38., 16., p.outline[1])))
        .when(!left, |s| {
            s.child(dot(27., 14., 14., p.outline[2]))
                .child(dot(17., 45., 10., p.outline[0]))
                .child(dot(3., 21., 14., p.outline[1]))
        })
}

impl MapView {
    fn theme_options(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut options = row().gap_3();
        for (id, name, mode) in [
            ("theme-system", "Как в системе", None),
            ("theme-light", "Светлая", Some(false)),
            ("theme-dark", "Тёмная", Some(true)),
        ] {
            let selected = self.dark == mode;
            let button = div()
                .id(id)
                .role(accesskit::Role::RadioButton)
                .accessibility_id(id)
                .aria_label(crate::tr(name))
                .aria_toggled(selected.into())
                .relative()
                .flex()
                .flex_col()
                .gap_2()
                .flex_1()
                .min_w_0()
                .cursor_pointer()
                .on_click(cx.listener(move |v, _, _, cx| v.set_theme(mode, cx)));
            #[cfg(feature = "screenshots")]
            let button = crate::library_checks::watch_filter(button, id);
            let edge = if selected { p.outline[1] } else { p.line };
            let preview = row()
                .gap_0()
                .h(px(74.))
                .w_full()
                .rounded(px(7.))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(edge))
                .child(preview_half(
                    if mode == Some(true) { DARK } else { LIGHT },
                    true,
                ))
                .child(preview_half(
                    if mode == Some(false) { LIGHT } else { DARK },
                    false,
                ));
            options = options.child(
                button
                    .child(
                        div()
                            .border_1()
                            .p(px(2.))
                            .rounded(px(10.))
                            .border_color(if selected { rgb(edge) } else { rgba(0) })
                            .hover(move |d| {
                                d.border_color(rgb(if selected { edge } else { p.muted }))
                            })
                            .child(preview),
                    )
                    .child(
                        row()
                            .justify_center()
                            .gap_1()
                            .child(crate::tr(name))
                            .when(selected, |d| d.child(icon(Symbol::Check, edge))),
                    ),
            );
        }
        options
    }

    fn display_controls(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        use crate::display::Display;
        let prefs = Display::options(cx);
        let percent = self.display.percent();
        let mut stepper = row()
            .gap_0()
            .rounded_md()
            .border_1()
            .border_color(rgb(p.line))
            .overflow_hidden();
        for (id, delta) in [("scale-down", -10), ("scale-reset", 0), ("scale-up", 10)] {
            let action = prefs.step(delta);
            let enabled = action != prefs;
            let hint = match delta {
                0 => "Сбросить до 100%   Ctrl+0",
                10 => "Увеличить   Ctrl++",
                _ => "Уменьшить   Ctrl+−",
            };
            let label = if delta == 0 {
                format!("{}% · {}", prefs.percent, crate::tr(hint)).into()
            } else {
                crate::tr(hint)
            };
            let button = crate::accessible_button(div().id(id), id, label)
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .tooltip(move |_, cx| cx.new(move |_| crate::library_tools::Hint(hint, p)).into())
                .h(px(30.))
                .w(px(if delta == 0 { 60. } else { 33. }))
                .when(enabled, |b| {
                    b.cursor_pointer()
                        .hover(move |s| s.bg(rgb(p.hover())))
                        .on_click(cx.listener(move |v, _, w, cx| v.adjust_display(action, w, cx)))
                })
                .when(!enabled, |b| {
                    b.a11y_synthetic_children(|node| node.parent_node().set_disabled())
                        .when(delta != 0, |b| b.opacity(0.35))
                })
                .child(match delta {
                    0 => format!("{}%", prefs.percent),
                    10 => "+".into(),
                    _ => "−".into(),
                });
            #[cfg(feature = "screenshots")]
            let button = crate::library_checks::watch_filter(button, id);
            stepper = stepper.child(button);
        }
        // A system accessibility setting takes precedence. Keep the saved
        // device preference intact until the OS releases that override.
        let system = Display::system_reduced_motion(cx);
        let (id, label) = if system {
            ("system-motion", "В системе включено уменьшение движения")
        } else {
            ("reduce-motion", "Уменьшить движение")
        };
        let label = crate::tr(label);
        let motion = row()
            .id(id)
            .accessibility_id(id)
            .aria_label(label.clone())
            .relative()
            .justify_between()
            .min_h(px(40.))
            .px_2()
            .rounded_md()
            .child(div().min_w_0().child(label));
        let motion = if system {
            motion
                .role(accesskit::Role::Status)
                .child(icon(Symbol::Check, accent(p)))
        } else {
            let reduce = prefs.reduce_motion;
            motion
                .role(accesskit::Role::Switch)
                .aria_toggled(reduce.into())
                .cursor_pointer()
                .hover(move |d| d.bg(rgb(p.hover())))
                .on_click(cx.listener(move |v, _, w, cx| {
                    if Display::system_reduced_motion(cx) {
                        cx.notify();
                        return;
                    }
                    let mut next = Display::options(cx);
                    next.reduce_motion = !reduce;
                    v.adjust_display(next, w, cx)
                }))
                .child(
                    row()
                        .flex_shrink_0()
                        .w(px(32.))
                        .h(px(18.))
                        .p(px(3.))
                        .rounded_full()
                        .when(reduce, |r| r.justify_end())
                        .bg(rgb(if reduce { accent(p) } else { p.muted }))
                        .child(div().size(px(12.)).rounded_full().bg(rgb(p.bg))),
                )
        };
        #[cfg(feature = "screenshots")]
        let motion = crate::library_checks::watch_filter(motion, id);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                row()
                    .px_2()
                    .h(px(40.))
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(crate::tr("Масштаб интерфейса"))
                            .when(prefs.percent != percent, |d| {
                                d.child(sub(p).child(crate::tr_format(
                                    "В этом окне до {n}%",
                                    &[("n", &percent.to_string())],
                                )))
                            }),
                    )
                    .child(stepper),
            )
            .child(motion)
    }

    fn general_settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let general = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::tr("Тема")),
                    )
                    .when(self.dark.is_none(), |r| {
                        r.child(sub(p).child(crate::tr(if p.bg == DARK.bg {
                            "Сейчас тёмная"
                        } else {
                            "Сейчас светлая"
                        })))
                    }),
            )
            .child(self.theme_options(p, cx))
            .child(divider(p))
            .child(self.display_controls(p, cx))
            .child(
                setting(
                    "language-settings",
                    Command::Extension(extension_ui::Action::Languages),
                    p,
                    cx,
                )
                .justify_start()
                .h(px(40.))
                .role(accesskit::Role::Button)
                .accessibility_id("language-settings")
                .aria_label(crate::tr("Язык интерфейса"))
                .child(crate::tr("Язык интерфейса"))
                .child(div().flex_1())
                .child(
                    div()
                        .max_w(px(236.))
                        .truncate()
                        .text_color(rgb(p.muted))
                        .child(self.library.language.name().to_owned()),
                )
                .child(icon(Symbol::Chevron, p.muted)),
            );
        #[cfg(windows)]
        let general = general.when(self.updates.initialized, |d| {
            d.child(divider(p)).child(self.update_controls(p, cx))
        });
        general.child(
            sub(p)
                .px_2()
                .child(crate::tr("Эти настройки сохраняются на этом устройстве.")),
        )
    }

    #[cfg(windows)]
    fn update_controls(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        use crate::update_ui::{Action, Phase};
        let state = &self.updates;
        let auto = super::server_panel::switch(
            "updates-auto",
            Command::Update(Action::Toggle),
            "Проверять при запуске раз в сутки",
            state.prefs.automatic,
            p,
            cx,
        );
        #[cfg(feature = "screenshots")]
        let auto = crate::library_checks::watch_filter(auto.relative(), "updates-auto");
        let status = match state.phase {
            Phase::Idle if state.badge() => Some(crate::tr("Доступно обновление")),
            Phase::Idle => None,
            Phase::Checking => Some(crate::tr("Проверяю обновления…")),
            Phase::Current => Some(crate::tr("Установлена последняя версия")),
            Phase::Available => state.offer.as_ref().map(|offer| {
                crate::tr_format("Доступна версия {version}", &[("version", &offer.version)]).into()
            }),
            Phase::Downloading => Some(crate::tr("Скачиваю и проверяю обновление…")),
            Phase::Ready => Some(crate::tr("Обновление готово к установке")),
            Phase::Error(message) => Some(crate::tr(message)),
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                row()
                    .pl_2()
                    .flex_wrap()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("Videron {}", crate::updater::VERSION)),
                    )
                    .when(state.phase.busy(), |r| {
                        r.child(crate::activity::inline("updates-progress", p))
                    })
                    .when_some(state.phase.action(state.installed), |r, (action, label)| {
                        let id = "updates-action";
                        r.child(
                            crate::accessible_button(
                                setting(id, Command::Update(action), p, cx),
                                id,
                                crate::tr(label),
                            )
                            .child(crate::tr(label))
                            .when(matches!(action, Action::Install | Action::Open), |b| {
                                b.filled(p).text_color(rgb(p.highlight))
                            }),
                        )
                    }),
            )
            .when_some(status, |d, text| {
                d.child(
                    sub(p)
                        .px_2()
                        .id("updates-status")
                        .role(accesskit::Role::Status)
                        .accessibility_id("updates-status")
                        .aria_label(text.clone())
                        .when(matches!(state.phase, Phase::Error(_)), |d| {
                            d.text_color(rgb(danger(p)))
                        })
                        .child(text),
                )
            })
            .child(auto)
            .when_some(state.warning, |d, warn| {
                d.child(
                    sub(p)
                        .px_2()
                        .text_color(rgb(danger(p)))
                        .child(crate::tr(warn)),
                )
            })
    }

    fn space_settings(&self, store: &Store, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut info = card(p);
        if let Some(space) = &self.library.current {
            info = info
                .child(
                    row().child(icon(Symbol::Layers, p.muted)).child(
                        div()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(space.name.clone()),
                    ),
                )
                .child(sub(p).child(crate::tr_format(
                    "Заметок — {notes}  ·  Папок — {folders}",
                    &[
                        ("notes", &space.notes.to_string()),
                        ("folders", &space.folders.to_string()),
                    ],
                )));
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                info.child(
                    sub(p)
                        .truncate()
                        .text_ellipsis_middle()
                        .child(store.path().to_string_lossy().into_owned()),
                ),
            )
            .child(section_link(
                "settings-manage",
                "Пространства на этом компьютере",
                Command::Manage,
                p,
                cx,
            ))
            .child(section_link(
                "settings-protect",
                "Защита пространства",
                Command::Security,
                p,
                cx,
            ))
            .child(divider(p))
            .child(
                row()
                    .flex_wrap()
                    .child(file_action(
                        "write-now",
                        "Сохранить сейчас",
                        Action::SaveFile,
                        p,
                        cx,
                    ))
                    .child(file_action(
                        "protected-copy",
                        "Зашифровать копию…",
                        Action::CopyFile,
                        p,
                        cx,
                    ))
                    .when(self.archive.source.is_some(), |d| {
                        d.child(file_action("records", "История", Action::Versions, p, cx))
                    }),
            )
    }

    fn sync_settings(&self, store: &Store, p: Palette, cx: &mut Context<Self>) -> Div {
        let server = &self.library.server;
        let server_block = card(p)
            .child(
                row().child(icon(Symbol::Server, p.muted)).child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Videron Sync"),
                ),
            )
            .child(
                setting("settings-server", Command::Server, p, cx)
                    .role(accesskit::Role::Button)
                    .accessibility_id("settings-server")
                    .aria_label("Videron Sync")
                    .justify_start()
                    .when(server.online(), |d| {
                        d.child(div().size(px(7.)).rounded_full().bg(rgb(p.outline[2])))
                    })
                    .child(crate::tr(server.status()))
                    .child(div().flex_1())
                    .child(icon(Symbol::Chevron, p.muted)),
            )
            .when(server.online(), |d| {
                d.child(divider(p)).child(section_link(
                    "settings-audit",
                    "Ревизия сервера",
                    Command::Audit(server_ui::audit::Action::Open),
                    p,
                    cx,
                ))
            })
            .when(self.backup_link().is_some(), |d| {
                d.child(divider(p)).child(section_link(
                    "settings-backups",
                    "Резервные копии",
                    Command::Backup(backup_ui::Action::Open),
                    p,
                    cx,
                ))
            });
        div()
            .flex()
            .flex_col()
            .gap_4()
            .when_some(self.library.current.as_ref(), |d, s| {
                d.child(sub(p).truncate().child(s.name.clone()))
            })
            .child(server_block)
            .when(store.shared_folder() || store.can_start_history(), |d| {
                d.child(
                    card(p)
                        .child(
                            row().child(icon(Symbol::Folder, p.muted)).child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(crate::tr("Общая папка")),
                            ),
                        )
                        .child(section_link(
                            "sync-details",
                            if store.can_start_history() {
                                "Включить сверку…"
                            } else {
                                self.io.shared.label()
                            },
                            Command::Sync,
                            p,
                            cx,
                        )),
                )
            })
            .when(
                store.library() && !store.shared_folder() && !store.can_start_history(),
                |d| {
                    d.child(card(p)
                        .child(row().child(icon(Symbol::Folder,p.muted)).child(div().font_weight(FontWeight::SEMIBOLD).child(crate::tr("Общая папка"))))
                        .child(sub(p).child(crate::tr("Для синхронизации через общую папку откройте пространство из этой папки.")))
                        .child(row().child(crate::session_panel::filled_action("settings-attach", p).child(crate::tr("Открыть из папки…"))
                            .on_click(cx.listener(|v, _, w, cx| {
                                v.dismiss_session_menu(w, cx);
                                v.attach_folder(cx);
                            }))))
                    )
                },
            )
    }

    pub(super) fn settings_body(&self, store: &Store, p: Palette, cx: &mut Context<Self>) -> Div {
        match self.library.settings {
            Some(Section::General) => self.general_settings(p, cx),
            Some(Section::Space) => self.space_settings(store, p, cx),
            Some(Section::Sync) => self.sync_settings(store, p, cx),
            _ => self.security_settings(store, p, cx),
        }
    }

    pub(super) fn settings_window(
        &self,
        section: Section,
        title: &'static str,
        body: Div,
        t: f32,
        w: &Window,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = viewport(w);
        let width = (view.x - 32.).min(784.);
        let height = (view.y - 32.).min(536.);
        let compact = width < 620.;
        let short = height < 400.;
        let rail = div()
            .id("settings-sections")
            .role(accesskit::Role::TabList)
            .accessibility_id("settings-sections")
            .aria_label(crate::tr("Настройки"))
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(if compact { 52. } else { 201. }))
            .min_h_0()
            .overflow_y_scroll()
            .rounded_tl(px(11.))
            .rounded_bl(px(11.))
            .bg(rgb(p.navigation()))
            .border_r_1()
            .border_color(rgb(p.line))
            .p(px(if compact || short { 6. } else { 12. }))
            .gap_1()
            .when(!compact && !short, |d| {
                d.child(heading().ml_2().my_2().mb_4().child(crate::tr("Настройки")))
            })
            .children(Section::ALL.into_iter().map(|tab| {
                let active = section == tab;
                let glyph = if active { p.text } else { p.muted };
                setting(tab.id(), Command::Settings(tab), p, cx)
                    .role(accesskit::Role::Tab)
                    .accessibility_id(tab.id())
                    .aria_label(crate::tr(tab.title()))
                    .aria_selected(active)
                    .when(
                        active && self.focus.is_focused(w) && self.settings_back().is_none(),
                        |d| d.aria_active_descendant(),
                    )
                    .h(px(if short { 32. } else { 36. }))
                    .flex_shrink_0()
                    .when(!compact, |d| d.justify_start().gap(px(10.)))
                    .when(compact, |d| {
                        d.justify_center().tooltip(move |_, cx| {
                            cx.new(move |_| crate::library_tools::Hint(tab.title(), p))
                                .into()
                        })
                    })
                    .rounded_md()
                    .when(active, |d| {
                        d.bg(rgb(p.active)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(tab_icon::icon(tab.icon(), glyph, 16.))
                    .when(!compact, |d| {
                        d.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(crate::tr(tab.title())),
                        )
                    })
            }))
            .child(div().flex_1())
            .when(!compact && height > 465., |d| {
                d.child(
                    sub(p)
                        .px_2()
                        .pb_1()
                        .child(crate::shortcuts::label("Ctrl+Tab  ·  ↑  ↓").into_owned()),
                )
            });
        let back = self.settings_back();
        let label = if matches!(self.library.page, Page::Security)
            && self.library.server.backups.is_none()
            && self.library.protection.is_none()
            || matches!(self.library.page, Page::Help)
        {
            section.title()
        } else {
            title
        };
        let header = row()
            .justify_between()
            .flex_shrink_0()
            .h(px(60.))
            .px_5()
            .child(
                row()
                    .min_w_0()
                    .flex_1()
                    .when_some(back, |d, cmd| {
                        d.child(
                            crate::accessible_button(
                                setting("settings-back", cmd, p, cx),
                                "settings-back",
                                crate::tr("Назад"),
                            )
                            .child(icon(Symbol::Back, p.text)),
                        )
                    })
                    .child(heading().truncate().child(crate::tr(label))),
            )
            .child(
                crate::accessible_button(
                    session_panel::password_control("page-close", p),
                    "page-close",
                    crate::tr("Закрыть"),
                )
                .child(icon(Symbol::Close, p.muted))
                .on_click(cx.listener(|v, _, w, cx| v.dismiss_session_menu(w, cx))),
            );
        let scroll_id = if let Some(panel) = self.library.server.backups.as_ref() {
            if panel.review.is_some() {
                "backup-review"
            } else {
                "backup-list"
            }
        } else if self.library.server.audit.is_some() {
            self.library.server.audit_scroll_id()
        } else if let Some(panel) = self.library.server.devices.as_ref() {
            if panel.target.is_some() {
                "devices-confirm"
            } else {
                "devices-body"
            }
        } else if self.library.protection.is_some() {
            "protection-body"
        } else {
            label
        };
        let content = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(header)
            .child(
                div()
                    .id(scroll_id)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when_some(self.library.extensions.as_ref(), |d, panel| {
                        d.track_scroll(&panel.nav.scroll)
                    })
                    .child(div().px_5().pb_5().pt_1().child(body)),
            )
            .when_some(self.io.error, |d, msg| {
                d.child(
                    sub(p)
                        .px_5()
                        .pb_3()
                        .text_color(rgb(danger(p)))
                        .child(crate::tr(msg)),
                )
            });
        let panel = div()
            .id("catalog")
            .role(accesskit::Role::Dialog)
            .accessibility_id("settings-dialog")
            .aria_label(crate::tr(label))
            .occlude()
            .flex()
            .w(px(width))
            .h(px(height))
            .rounded(px(12.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.panel))
            .shadow_lg()
            .text_size(px(13.))
            .text_color(rgb(p.text))
            .opacity(t)
            .child(rail)
            .child(content)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000055))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| v.dismiss_session_menu(w, cx)),
            )
            .child(panel)
            .into_any_element()
    }
}
