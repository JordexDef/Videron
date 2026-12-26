use super::*;
use crate::extension_ui::{Action as Ext, PAGE, Panel, Screen};
use videron_map::extensions::{Grant, Manifest};

impl Panel {
    fn button(
        &self,
        id: &'static str,
        label: &'static str,
        action: Ext,
        p: Palette,
        cx: &mut Context<MapView>,
    ) -> crate::session_panel::Control {
        self.nav
            .row(
                crate::accessible_button(
                    session_panel::password_control(id, p),
                    id,
                    crate::tr(label),
                ),
                &action,
                p,
            )
            .on_click(cx.listener(move |v, _, w, cx| {
                v.catalog_action(Command::Extension(action.clone()), w, cx)
            }))
            .child(crate::tr(label))
    }
    fn confirm(
        &self,
        label: &'static str,
        p: Palette,
        cx: &mut Context<MapView>,
    ) -> crate::session_panel::Control {
        let b = crate::accessible_button(
            primary("ext-confirm", Command::Extension(Ext::Confirm), p, cx),
            "ext-confirm",
            crate::tr(label),
        )
        .child(crate::tr(label));
        #[cfg(feature = "screenshots")]
        let b = crate::library_checks::watch_filter(b.relative(), "ext-confirm");
        self.nav.row(b, &Ext::Confirm, p)
    }
    fn action_row(
        &self,
        id: (&'static str, usize),
        action: Ext,
        p: Palette,
        cx: &mut Context<MapView>,
    ) -> Stateful<Div> {
        let item = self
            .nav
            .row(
                row()
                    .id(id)
                    .role(accesskit::Role::Button)
                    .px_2()
                    .py_2()
                    .cursor_pointer()
                    .rounded_md()
                    .hover(move |d| d.bg(rgb(p.active)))
                    .justify_between(),
                &action,
                p,
            )
            .on_click(cx.listener(move |v, _, w, cx| {
                v.catalog_action(Command::Extension(action.clone()), w, cx)
            }));
        #[cfg(feature = "screenshots")]
        let item =
            crate::library_checks::watch_filter(item.relative(), format!("{}-{}", id.0, id.1));
        item
    }
}
fn block(p: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .bg(rgb(p.bg))
        .rounded_md()
        .border_1()
        .border_color(rgb(p.line))
}
fn label(value: &str, limit: usize) -> String {
    value
        .chars()
        .take(limit)
        .map(|c| match c {
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect()
}
fn name(value: &str) -> Div {
    div()
        .min_w_0()
        .flex_1()
        .truncate()
        .font_weight(FontWeight::MEDIUM)
        .child(label(value, 180))
}
fn section(label: &'static str, p: Palette) -> Div {
    sub(p)
        .font_weight(FontWeight::SEMIBOLD)
        .child(crate::tr(label))
}
fn indicator(selected: bool, p: Palette) -> Div {
    div()
        .w(px(18.))
        .when(selected, |d| d.text_color(rgb(p.highlight)).child("✓"))
}
fn pack_summary(pack: &videron_map::extensions::LanguagePack, p: Palette) -> Div {
    block(p)
        .child(
            row()
                .child(name(&pack.name))
                .child(sub(p).truncate().child(pack.locale.clone())),
        )
        .child(sub(p).truncate().child(pack.id.clone()))
        .when(!pack.description.is_empty(), |d| {
            d.child(sub(p).child(label(&pack.description, 320)))
        })
        .child(sub(p).child(crate::tr_format(
            "Переведено · {count}",
            &[("count", &pack.messages.len().to_string())],
        )))
}

fn title(view: &Manifest, p: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            row()
                .child(name(&view.name))
                .child(sub(p).flex_shrink_0().child(view.id.clone())),
        )
        .when(!view.description.is_empty(), |d| {
            d.child(sub(p).child(label(&view.description, 360)))
        })
}
fn requested(view: &Manifest, grant: Option<&Grant>, p: Palette) -> Div {
    let has = |key| view.permissions.iter().any(|v| v == key);
    let read = grant.map_or_else(|| has("notes.read"), |g| g.read);
    let append = grant.map_or_else(|| has("notes.append"), |g| g.append);
    let create = grant.map_or_else(|| has("notes.create"), |g| g.create);
    block(p)
        .child(section(
            if grant.is_some() {
                "Доступ на один запуск"
            } else {
                "Запрашиваемые разрешения"
            },
            p,
        ))
        .child(crate::tr(
            "Список папок, названия, теги, связи и расположение заметок",
        ))
        .when(read, |d| {
            d.child(crate::tr("Прочитать текст выбранной заметки"))
        })
        .when(append, |d| {
            d.child(crate::tr("Добавлять абзацы в выбранную заметку"))
        })
        .when(create, |d| {
            d.child(crate::tr("Создавать заметки в этом пространстве"))
        })
        .child(sub(p).child(crate::tr(
            "Заметки с отдельным паролем или блоком учётных данных исключены.",
        )))
}
fn paging(row: Div, panel: &Panel, count: usize, p: Palette, cx: &mut Context<MapView>) -> Div {
    let pages = count.div_ceil(PAGE);
    row.when(pages > 1, |d| {
        d.child(
            super::row()
                .justify_center()
                .when(panel.page > 0, |r| {
                    r.child(panel.button("ext-prev", "Назад", Ext::Previous, p, cx))
                })
                .child(sub(p).child(format!("{} / {}", panel.page + 1, pages)))
                .when(panel.page + 1 < pages, |r| {
                    r.child(panel.button("ext-next", "Ещё", Ext::Next, p, cx))
                }),
        )
    })
}
fn scope(c: &videron_map::extensions::Command) -> String {
    if c.scope == "workspace" {
        return crate::tr_owned("Пространство");
    }
    if c.note_types.is_empty() {
        return crate::tr_owned("Заметка");
    }
    c.note_types
        .iter()
        .map(|t| match t.as_str() {
            "text" => "Текст",
            "canvas" => "Холст",
            _ => "Данные",
        })
        .map(crate::tr_owned)
        .collect::<Vec<_>>()
        .join(", ")
}

impl MapView {
    pub(super) fn extension_panel(&self, w: &Window, p: Palette, cx: &mut Context<Self>) -> Div {
        let Some(panel) = self.library.extensions.as_ref() else {
            return div();
        };
        let Some(store) = &self.io.store else {
            return div();
        };
        panel.nav.begin_frame();
        let mut d = div()
            .flex()
            .flex_col()
            .gap_3()
            .when_some(panel.status, |d, t| d.child(sub(p).child(crate::tr(t))));
        let untitled = crate::tr("Без названия");
        let target = panel.target_title(store).map(|name| {
            if name.trim().is_empty() {
                untitled.as_str()
            } else {
                name
            }
        });
        let kind = panel.target_kind(store);
        let offset = panel.page * PAGE;
        match &panel.screen {
            Screen::Languages => {
                let current = self.library.language.locale();
                let mut rows = div().flex().flex_col();
                for (i, (locale, title)) in [("ru", "Русский"), ("en", "English")]
                    .into_iter()
                    .enumerate()
                {
                    rows = rows.child(
                        panel
                            .action_row(("lang-builtin", i), Ext::Use(locale.into()), p, cx)
                            .aria_label(title)
                            .aria_toggled((current == locale).into())
                            .child(name(title))
                            .child(sub(p).child(crate::tr("Встроено")))
                            .child(indicator(current == locale, p)),
                    )
                }
                for (i, pack) in panel.packs.iter().enumerate().skip(offset).take(PAGE) {
                    rows = rows.child(
                        panel
                            .action_row(("lang-pack", i), Ext::Language(i), p, cx)
                            .aria_label(label(&pack.name, 80))
                            .aria_toggled((current == pack.locale).into())
                            .child(name(&pack.name))
                            .child(sub(p).truncate().child(pack.locale.clone()))
                            .child(indicator(current == pack.locale, p))
                            .child("›"),
                    )
                }
                d = paging(d.child(rows), panel, panel.packs.len(), p, cx).child(divider(p));
                if panel.loading {
                    return d.child(
                        row()
                            .child(crate::activity::inline("extensions-progress", p).after(150))
                            .child(sub(p).child(crate::tr("Читаю расширения…"))),
                    );
                }
                if let Some(reason) = panel.unavailable {
                    d = d.child(sub(p).child(crate::tr(reason)))
                } else {
                    d = d.child(
                        row().child(
                            panel
                                .button("lang-import", "Импортировать перевод…", Ext::Pick, p, cx)
                                .border_1()
                                .border_color(rgb(p.line)),
                        ),
                    )
                }
                d.child(sub(p).child(crate::tr("Отсутствующие строки будут на английском.")))
                    .child(divider(p))
                    .child(
                        row().child(
                            panel
                                .button(
                                    "lang-export",
                                    "Сохранить шаблон языка…",
                                    Ext::Template,
                                    p,
                                    cx,
                                )
                                .border_1()
                                .border_color(rgb(p.line)),
                        ),
                    )
                    .child(sub(p).child(crate::tr("Файл JSON с английскими ключами для перевода.")))
            }
            Screen::Language(i) => {
                let pack = &panel.packs[*i];
                d.child(pack_summary(pack, p)).child(
                    row()
                        .child(panel.button("lang-update", "Обновить…", Ext::Update, p, cx))
                        .child(
                            panel
                                .button("lang-remove", "Удалить…", Ext::Remove, p, cx)
                                .text_color(rgb(danger(p))),
                        )
                        .child(div().flex_1())
                        .map(|r| {
                            if pack.locale == self.library.language.locale() {
                                r.child(sub(p).child(crate::tr("Текущий язык")))
                            } else {
                                r.child(
                                    panel
                                        .button(
                                            "lang-use",
                                            "Включить язык",
                                            Ext::Use(pack.locale.clone()),
                                            p,
                                            cx,
                                        )
                                        .border_1()
                                        .border_color(rgb(p.line)),
                                )
                            }
                        }),
                )
            }
            Screen::Review(pack, update) => d
                .child(pack_summary(pack, p))
                .child(sub(p).child(crate::tr(
                    "Только перевод интерфейса. Без запуска кода и доступа к заметкам.",
                )))
                .child(
                    row()
                        .justify_end()
                        .child(panel.button("ext-cancel", "Отмена", Ext::Back, p, cx))
                        .child(panel.confirm(
                            if update.is_none() {
                                "Установить"
                            } else {
                                "Обновить пакет"
                            },
                            p,
                            cx,
                        )),
                ),
            Screen::ForgetLanguage(i) => {
                let pack = &panel.packs[*i];
                d.child(heading().child(crate::tr("Удалить языковой пакет?")))
                    .child(pack_summary(pack, p))
                    .when(pack.locale == self.library.language.locale(), |d| {
                        d.child(sub(p).child(crate::tr(
                            "После удаления интерфейс переключится на английский.",
                        )))
                    })
                    .child(
                        row()
                            .justify_end()
                            .child(panel.button("ext-cancel", "Отмена", Ext::Back, p, cx))
                            .child(panel.confirm("Удалить пакет", p, cx)),
                    )
            }
            Screen::List => {
                if let Some(title) = target {
                    d = d.child(
                        row()
                            .child(sub(p).child(crate::tr("Выбрано")))
                            .child(name(title)),
                    );
                }
                d = d
                    .child(
                        panel
                            .action_row(("ext-spectrum", 0), Ext::Spectrum, p, cx)
                            .aria_label(crate::tr("Спектр тегов"))
                            .child(tab_icon::icon(
                                "lucide/chart-no-axes-combined",
                                p.highlight,
                                16.,
                            ))
                            .child(name(&crate::tr("Спектр тегов")))
                            .child(sub(p).child(crate::tr("Встроено")))
                            .child("›"),
                    )
                    .child(
                        panel
                            .action_row(("ext-languages", 0), Ext::Languages, p, cx)
                            .aria_label(crate::tr("Языковые пакеты"))
                            .child(tab_icon::icon("lucide/languages", p.highlight, 16.))
                            .child(name(&crate::tr("Языковые пакеты")))
                            .child(
                                sub(p)
                                    .truncate()
                                    .child(label(self.library.language.name(), 40)),
                            )
                            .child("›"),
                    )
                    .child(divider(p))
                    .child(
                        row()
                            .justify_between()
                            .child(section("Установленные", p))
                            .when(!panel.loading && panel.unavailable.is_none(), |r| {
                                r.child(
                                    panel
                                        .button(
                                            "ext-pick",
                                            "+  Установить из JSON…",
                                            Ext::Pick,
                                            p,
                                            cx,
                                        )
                                        .border_1()
                                        .border_color(rgb(p.line)),
                                )
                            }),
                    );
                if panel.loading {
                    return d.child(
                        row()
                            .child(crate::activity::inline("extensions-progress", p).after(150))
                            .child(sub(p).child(crate::tr("Читаю расширения…"))),
                    );
                }
                if let Some(reason) = panel.unavailable {
                    return d.child(sub(p).child(crate::tr_owned(reason)));
                }
                if panel.views.is_empty() {
                    return d.child(sub(p).child(crate::tr("Здесь появятся расширения и их команды. Доступ к заметкам можно дать при запуске.")));
                }
                let mut views = div().flex().flex_col();
                for (i, m) in panel.views.iter().enumerate().skip(offset).take(PAGE) {
                    let status = if m.unavailable_reason.is_some() {
                        crate::tr_owned("Недоступно")
                    } else if !m.enabled {
                        crate::tr_owned("Отключено")
                    } else {
                        crate::tr_format(
                            "Команд · {count}",
                            &[("count", &m.commands.len().to_string())],
                        )
                    };
                    views = views.child(
                        panel
                            .action_row(("ext-view", i), Ext::Details(i), p, cx)
                            .aria_label(format!("{} · {status}", label(&m.name, 80)))
                            .child(name(&m.name))
                            .child(sub(p).child(status))
                            .child("›"),
                    );
                    if let Some(kind) = kind
                        && m.enabled
                    {
                        for (j, cmd) in m
                            .commands
                            .iter()
                            .enumerate()
                            .filter(|(_, c)| c.supports(kind))
                        {
                            views = views.child(
                                panel
                                    .action_row(
                                        ("ext-direct", i * 32 + j),
                                        Ext::Direct(i, j),
                                        p,
                                        cx,
                                    )
                                    .aria_label(cmd.title.clone())
                                    .ml_3()
                                    .child(sub(p).child("↳"))
                                    .child(name(&cmd.title))
                                    .child("›"),
                            )
                        }
                    }
                }
                paging(d.child(views), panel, panel.views.len(), p, cx)
            }
            Screen::Install(m) => {
                d = d.child(title(m, p)).child(requested(m, None, p));
                for cmd in &m.commands {
                    d = d.child(
                        row()
                            .child(name(&cmd.title))
                            .child(sub(p).child(scope(cmd))),
                    );
                }
                d.child(sub(p).child(crate::tr("Устанавливайте расширения из доверенных источников. Установка не запускает код.")))
                    .child(row().justify_end().child(panel.button("ext-cancel","Отмена",Ext::Back,p,cx)).child(panel.confirm("Установить",p,cx)))
            }
            Screen::Details(i) => {
                let view = &panel.views[*i];
                d = d.child(title(view, p));
                // Keep management controls in reach even with a long list of
                // commands. Register them in the same order used for Tab.
                let actions = row()
                    .flex_wrap()
                    .when(view.unavailable_reason.is_none() && view.enabled, |r| {
                        r.child(
                            panel
                                .action_row(("ext-launch", 0), Ext::View(None), p, cx)
                                .aria_label(crate::tr("Открыть расширение"))
                                .child(crate::tr("Открыть расширение"))
                                .child("›"),
                        )
                    })
                    .when(view.unavailable_reason.is_none(), |r| {
                        r.child(
                            panel
                                .button(
                                    "ext-toggle",
                                    if view.enabled {
                                        "Отключить"
                                    } else {
                                        "Включить"
                                    },
                                    Ext::Toggle,
                                    p,
                                    cx,
                                )
                                .border_1()
                                .border_color(rgb(p.line)),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        panel
                            .button("ext-remove", "Удалить…", Ext::Remove, p, cx)
                            .text_color(rgb(danger(p))),
                    );
                d = d.child(actions).child(divider(p));
                if let Some(reason) = view.unavailable_reason {
                    d.child(sub(p).child(crate::tr_owned(reason)))
                } else {
                    if view.enabled && !view.commands.is_empty() {
                        let mut commands = div().flex().flex_col().gap_1();
                        let mut unavailable = false;
                        for (j, cmd) in view.commands.iter().enumerate() {
                            let allowed =
                                cmd.scope == "workspace" || kind.is_some_and(|k| cmd.supports(k));
                            let label = scope(cmd);
                            if allowed {
                                commands = commands.child(
                                    panel
                                        .action_row(("ext-command", j), Ext::View(Some(j)), p, cx)
                                        .aria_label(cmd.title.clone())
                                        .child(name(&cmd.title))
                                        .child(sub(p).child(label))
                                        .child("›"),
                                )
                            } else {
                                unavailable = true;
                                commands = commands.child(
                                    row()
                                        .px_2()
                                        .py_1()
                                        .text_color(rgb(p.muted))
                                        .child(name(&cmd.title))
                                        .child(sub(p).child(label)),
                                )
                            }
                        }
                        d = d.child(commands);
                        if unavailable {
                            d = d.child(sub(p).child(crate::tr(
                                "Для команд заметки выберите её на карте и нажмите «Расширения».",
                            )))
                        }
                    }
                    d.child(requested(view, None, p))
                }
            }
            Screen::Remove(i) => d
                .child(title(&panel.views[*i], p))
                .child(crate::tr(
                    "Удалить расширение из библиотеки? Созданные им заметки останутся.",
                ))
                .child(
                    row()
                        .justify_end()
                        .child(panel.button("ext-cancel", "Отмена", Ext::Back, p, cx))
                        .child(panel.confirm("Удалить", p, cx)),
                ),
            Screen::Ask(i, grant) => {
                let view = &panel.views[*i];
                d = d.child(title(view, p));
                if let Some(cmd) = view
                    .commands
                    .iter()
                    .find(|c| Some(&c.id) == grant.command.as_ref())
                {
                    d = d.child(
                        row()
                            .child(sub(p).child(crate::tr("Команда")))
                            .child(name(&cmd.title)),
                    );
                }
                if grant.target().is_some()
                    && let Some(title) = target
                {
                    d = d.child(
                        row()
                            .child(sub(p).child(crate::tr("Заметка")))
                            .child(name(title)),
                    );
                }
                d = d.child(requested(view, Some(grant), p));
                #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
                return d.child(crate::tr(
                    "Не удалось запустить изолированное окно расширения",
                ));
                #[cfg(target_os = "linux")]
                {
                    d = d.child(
                        sub(p).child(crate::tr("Для расширений нужны GTK 3 и WebKitGTK 4.1")),
                    );
                }
                #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
                d.child(
                    row()
                        .justify_end()
                        .child(panel.button("ext-cancel", "Отмена", Ext::Back, p, cx))
                        .child(panel.confirm("Разрешить на этот раз", p, cx)),
                )
            }
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            Screen::Running(run) => d
                .child(title(&panel.views[run.index], p))
                .child(crate::tr(panel.run_status(self.dark(w))))
                .child(sub(p).child(crate::tr(
                    "При закрытии окна доступ к заметкам прекратится.",
                )))
                .child(
                    row().justify_end().child(
                        panel
                            .button("ext-stop", "Закрыть расширение", Ext::Back, p, cx)
                            .bg(rgb(p.active)),
                    ),
                ),
            Screen::Spectrum(tags, chosen) => {
                if tags.is_empty() {
                    return d.child(crate::tr(
                        "Добавьте #тег в заметку, чтобы увидеть его здесь.",
                    ));
                }
                let mut rows = div().flex().flex_col();
                if let Some(index) = chosen {
                    let (tag, notes) = &tags[*index];
                    d = d.child(row().child(name(&format!("#{tag}"))).child(sub(p).child(
                        crate::tr_format(
                            "Заметок · {count}",
                            &[("count", &notes.len().to_string())],
                        ),
                    )));
                    for (i, (id, page)) in notes.iter().enumerate().skip(offset).take(PAGE) {
                        let Some(title) = store.public_title(id) else {
                            continue;
                        };
                        let folder = if *page == FOLDERS {
                            "На карте"
                        } else {
                            self.maps.get(*page).map_or("", |m| &m.title)
                        };
                        rows = rows.child(
                            panel
                                .action_row(("ext-visit", i), Ext::Visit(id.clone()), p, cx)
                                .aria_label(if title.trim().is_empty() {
                                    untitled.to_string()
                                } else {
                                    title.to_string()
                                })
                                .child(name(if title.trim().is_empty() {
                                    &untitled
                                } else {
                                    title
                                }))
                                .child(sub(p).max_w(px(144.)).truncate().child(folder.to_owned()))
                                .child("›"),
                        )
                    }
                    paging(d.child(rows), panel, notes.len(), p, cx)
                } else {
                    d = d.child(
                        row()
                            .child(name(&crate::tr("Спектр тегов")))
                            .child(sub(p).child(crate::tr("Заметок"))),
                    );
                    for (i, (tag, notes)) in tags.iter().enumerate().skip(offset).take(PAGE) {
                        let ratio = notes.len() as f32 / tags[0].1.len() as f32;
                        let color = if p.bg == DARK.bg { 0x9ab8e2 } else { 0x496ba0 };
                        rows = rows.child(
                            panel
                                .action_row(("ext-tag", i), Ext::Tag(i), p, cx)
                                .aria_label(format!("#{tag} · {}", notes.len()))
                                .child(name(&format!("#{tag}")))
                                .child(
                                    div()
                                        .w(px(150.))
                                        .h(px(6.))
                                        .rounded_md()
                                        .bg(rgb(p.line))
                                        .child(
                                            div()
                                                .w(relative(ratio))
                                                .h_full()
                                                .rounded_md()
                                                .bg(rgb(color)),
                                        ),
                                )
                                .child(
                                    sub(p)
                                        .w(px(35.))
                                        .text_right()
                                        .child(notes.len().to_string()),
                                ),
                        )
                    }
                    paging(d.child(rows), panel, tags.len(), p, cx)
                }
            }
        }
    }
}
