//! Workspace switcher, recent files and commands for opening the full manager.
use super::management::file_label;
use super::*;
use crate::library_ui::CatalogItem as Item;

impl MapView {
    pub(crate) fn choose_catalog_item(
        &mut self,
        choice: Item,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.io.blocked()
            || self.shielded()
            || session::pending(cx)
            || !self.access.menu
            || !matches!(self.library.page, Page::List)
        {
            return;
        }
        let command = match choice {
            Item::Space(id) => {
                self.dismiss_session_menu(w, cx);
                if self.io.store.as_ref().and_then(Store::active) != Some(id.as_str()) {
                    self.switch_inline(id, cx);
                }
                return;
            }
            Item::File(path) => {
                self.dismiss_session_menu(w, cx);
                self.switch_file(path, None, cx);
                return;
            }
            Item::Attach => {
                self.dismiss_session_menu(w, cx);
                self.attach_folder(cx);
                return;
            }
            Item::Open => {
                self.dismiss_session_menu(w, cx);
                self.choose_workspace(cx);
                return;
            }
            Item::Demo => Command::Demo,
            Item::Create => Command::Create,
            Item::Import => Command::Import(import_ui::Action::Open),
            Item::Export => Command::Export(export_ui::Action::Open),
            Item::Server => Command::Server,
            Item::Security => Command::Security,
            Item::Manage => Command::Manage,
        };
        self.catalog_action(command, w, cx);
    }

    pub(super) fn catalog_menu(&self, store: &Store, p: Palette, cx: &mut Context<Self>) -> Div {
        let nav = &self.library.menu;
        nav.begin_frame();
        let entry = |button: session_panel::Control, choice: Item, cx: &mut Context<Self>| {
            let inner = matches!(choice, Item::Space(_) | Item::File(_) | Item::Demo)
                .then_some(&self.library.spaces_scroll);
            nav.row_in(button, &choice, p, inner).on_click(
                cx.listener(move |v, _, w, cx| v.choose_catalog_item(choice.clone(), w, cx)),
            )
        };
        let item = |id: &'static str,
                    choice: Item,
                    glyph: Symbol,
                    label: &'static str,
                    cx: &mut Context<Self>| {
            entry(
                crate::accessible_button(
                    library_tools::tracked(control(id, p, false), id),
                    id,
                    crate::tr(label),
                ),
                choice,
                cx,
            )
            .justify_start()
            .h(px(34.))
            .child(icon(glyph, p.muted))
            .child(crate::tr(label))
        };
        let mut choices = div()
            .id("catalog-list")
            .max_h(px(184.))
            .overflow_y_scroll()
            .track_scroll(&self.library.spaces_scroll);
        for (i, s) in self.library.entries.iter().enumerate() {
            let id = s.id.clone();
            let active = Some(id.as_str()) == store.active();
            choices = choices.child(
                entry(
                    control(("choose-space", i), p, false),
                    Item::Space(id.clone()),
                    cx,
                )
                .role(accesskit::Role::Button)
                .accessibility_id(format!("choose-space-{i}"))
                .aria_label(format!("{} {}", crate::tr("Пространство"), i + 1))
                .h(px(34.))
                .justify_start()
                .child(icon(
                    if store.encrypted() {
                        Symbol::Lock
                    } else if id == "demo" {
                        Symbol::Map
                    } else {
                        Symbol::Layers
                    },
                    p.muted,
                ))
                .child(div().min_w_0().flex_1().truncate().child(s.name.clone()))
                .when(active, |d| d.child(icon(Symbol::Check, p.text))),
            );
        }
        if store.demo_available() {
            choices = choices.child(item(
                "open-demo",
                Item::Demo,
                Symbol::Map,
                "Пример карты",
                cx,
            ));
        }
        if let Some(profile) = &self.library.profile {
            let home = profile.personal();
            if store.path() != home {
                let path = home.to_owned();
                choices = choices.child(
                    entry(control("return-home", p, false), Item::File(path), cx)
                        .h(px(34.))
                        .justify_start()
                        .child(icon(Symbol::Layers, p.muted))
                        .child(crate::tr("Личная библиотека")),
                );
            }
            for (i, path) in profile.external().iter().enumerate() {
                let active = store.path() == path;
                if active && store.library() {
                    continue;
                }
                let name = if active {
                    self.library
                        .server
                        .project_for(path)
                        .map(|(p, _)| p.display_name(crate::tr_owned))
                        .unwrap_or_else(|| self.library.current.as_ref().unwrap().name.clone())
                } else {
                    self.library
                        .server
                        .project_for(path)
                        .map(|(p, _)| p.display_name(crate::tr_owned))
                        .or_else(|| {
                            self.access
                                .restored_names
                                .get(path)
                                .map(|name| name.to_string())
                        })
                        .unwrap_or_else(|| file_label(path))
                };
                let locked = profile.was_encrypted(path);
                let path = path.clone();
                choices = choices.child(
                    entry(
                        control(("open-external", i), p, false),
                        Item::File(path),
                        cx,
                    )
                    .h(px(34.))
                    .justify_start()
                    .child(icon(
                        if locked { Symbol::Lock } else { Symbol::Folder },
                        p.muted,
                    ))
                    .child(div().min_w_0().flex_1().truncate().child(name))
                    .when(active, |d| d.child(icon(Symbol::Check, p.text))),
                );
            }
        } else {
            for (i, (path, _)) in self.access.recent.iter().enumerate() {
                choices = choices.child(
                    entry(
                        control(("recent", i), p, false),
                        Item::File(path.clone()),
                        cx,
                    )
                    .justify_start()
                    .child(icon(Symbol::Folder, p.muted))
                    .child(div().truncate().child(file_label(path))),
                );
            }
        }
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(choices)
            .child(divider(p))
            .child(item(
                "space-new",
                Item::Create,
                Symbol::Plus,
                "Создать пространство…",
                cx,
            ))
            .child(item(
                "attach-folder",
                Item::Attach,
                Symbol::Folder,
                "Открыть из папки…",
                cx,
            ))
            .child(item(
                "session-open",
                Item::Open,
                Symbol::List,
                "Открыть файл…",
                cx,
            ))
            .child(item(
                "space-import",
                Item::Import,
                Symbol::Folder,
                "Импорт заметок…",
                cx,
            ))
            .child(item(
                "space-export",
                Item::Export,
                Symbol::Layers,
                "Экспорт в Markdown и ZIP…",
                cx,
            ))
            .child(item(
                "space-server",
                Item::Server,
                Symbol::Server,
                self.library.server.status(),
                cx,
            ))
            .child(item(
                "security",
                Item::Security,
                Symbol::Lock,
                "Защита пространства…",
                cx,
            ))
            .child(divider(p))
            .child(item(
                "manage",
                Item::Manage,
                Symbol::Tune,
                "Пространства на этом компьютере…",
                cx,
            ))
    }
}
