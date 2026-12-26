//! Entry point for the workspace menu and settings. The active Page selects
//! a body in MapView::session_menu. The surrounding window lives in chrome.
//! Shared controls stay here so pages use the same commands and focus rules.
use super::*;
use library_ui::{Command, Page};
#[path = "mcp_panel.rs"]
mod agents;
#[path = "backup_panel.rs"]
mod backups;
mod breadcrumbs;
mod catalog;
mod chrome;
mod comparison;
mod forms;
mod management;
pub(crate) mod sealed_preview;
mod security;
mod shared_folder;
mod symbols;
mod working_copy;
pub(super) use breadcrumbs::Ancestors;
#[path = "export_panel.rs"]
mod exports;
#[path = "extension_panel.rs"]
mod extensions;
#[path = "keyboard_help.rs"]
pub(super) mod help;
#[path = "import_panel.rs"]
mod imports;
#[path = "settings_panel.rs"]
mod preferences;
#[path = "space_protection_panel.rs"]
mod protection;
#[path = "server_panel.rs"]
mod server_panel;
#[path = "voice_ui.rs"]
pub(super) mod voice_ui;
use session_panel::control;
use symbols::{Symbol, icon};
use videron_map::storage::Store;

fn accent(p: Palette) -> u32 {
    p.text
}
fn danger(p: Palette) -> u32 {
    p.danger()
}
fn tint(color: u32, alpha: u32) -> Rgba {
    rgba((color << 8) | alpha)
}
fn sub(p: Palette) -> Div {
    div().text_size(px(12.)).text_color(rgb(p.muted))
}
fn heading() -> Div {
    div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD)
}
fn row() -> Div {
    div().flex().items_center().gap_2()
}
fn divider(p: Palette) -> Div {
    div().flex_shrink_0().h(px(1.)).bg(rgb(p.line))
}
fn button_for(
    id: impl Into<ElementId>,
    cmd: Command,
    p: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    let id = id.into();
    let button = control(id.clone(), p, false);
    #[cfg(feature = "screenshots")]
    let button = match id {
        ElementId::Name(name)
            if matches!(
                name.as_ref(),
                "copy-options"
                    | "copy-detach"
                    | "copy-remove"
                    | "move-workspace"
                    | "reveal-workspace"
                    | "new-server-project"
                    | "protect-space"
            ) =>
        {
            library_tools::tracked(button, name.to_string())
        }
        _ => button,
    };
    button.on_click(cx.listener(move |v, _, w, cx| v.catalog_action(cmd.clone(), w, cx)))
}
fn file_action(
    id: &'static str,
    label: &'static str,
    action: Action,
    p: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    crate::accessible_button(session_panel::password_control(id, p), id, crate::tr(label))
        .border_1()
        .border_color(rgb(p.line))
        .child(crate::tr(label))
        .on_click(cx.listener(move |v, _, w, cx| {
            v.dismiss_session_menu(w, cx);
            v.act(action.clone(), w, cx)
        }))
}

fn primary(
    id: &'static str,
    cmd: Command,
    p: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    let inner = div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .h(px(32.))
        .on_click(cx.listener(move |v, _, w, cx| v.catalog_action(cmd.clone(), w, cx)))
        .px_3()
        .bg(rgb(accent(p)))
        .text_color(rgb(if p.bg == DARK.bg { 0x171717 } else { 0xffffff }))
        .font_weight(FontWeight::SEMIBOLD);
    crate::session_panel::Control::primary(inner, p)
}
pub(super) fn phase(since: Option<Instant>, duration: f32, w: &Window) -> f32 {
    if !w.is_visible() {
        return 1.;
    }
    let t = since
        .map_or(1., |start| start.elapsed().as_secs_f32() / duration)
        .min(1.);
    if t < 1. && w.is_visible() {
        w.request_animation_frame();
    }
    1. - (1. - t).powi(3)
}

fn field_box(input: &Entity<ink_text::CaptionInput>, w: &Window, p: Palette, cx: &App) -> Div {
    let border = if input.read(cx).focus_handle(cx).is_focused(w) {
        accent(p)
    } else {
        p.line
    };
    div()
        .bg(rgb(p.bg))
        .border_1()
        .border_color(rgb(border))
        .rounded_md()
        .px_2()
        .py_1()
        .child(input.clone())
}

impl MapView {
    pub(super) fn session_menu(
        &self,
        w: &Window,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(store) = &self.io.store else {
            return div().into_any_element();
        };
        let menu = matches!(self.library.page, Page::List);
        let side = self.library.profile.is_some() && self.sidebar(w) > 0.;
        let top = if side {
            110. + self.tab_height()
        } else {
            52. + self.tab_height()
        };
        let height = f32::from(w.viewport_size().height);
        let title = match self.library.page {
            _ if self.library.server.backups.is_some() => "Резервные копии",
            Page::Import => "Импорт заметок",
            Page::Export => "Экспорт в Markdown и ZIP",
            Page::Extensions
                if self
                    .library
                    .extensions
                    .as_ref()
                    .is_some_and(|p| p.languages()) =>
            {
                "Языки"
            }
            Page::Extensions => "Расширения",
            Page::Agents
                if self
                    .library
                    .agents
                    .as_ref()
                    .is_some_and(|p| p.launch.is_some()) =>
            {
                "Запуск агента · ACP"
            }
            Page::Agents
                if self
                    .library
                    .shared_note
                    .as_ref()
                    .is_some_and(|a| a.acp.is_some()) =>
            {
                "Сеанс агента · ACP"
            }
            Page::Agents => "ИИ-агенты",
            Page::Note => "Новая заметка",
            Page::Create => "Новое пространство",
            Page::Rename(_) => "Переименовать пространство",
            Page::Delete(_) => "Удалить пространство?",
            Page::Forget(..) => "Убрать файл из списка?",
            Page::Copy(ref r) => r.title(),
            Page::Manage => "Пространства на этом компьютере",
            Page::Relocate(_) if store.library() => "Перенос пространства в папку",
            Page::Relocate(_) => "Перенос рабочей копии",
            Page::Security if self.library.protection.is_some() => "Защита пространства",
            Page::Security => "Настройки",
            Page::Sync if self.io.shared.conflict.is_some() => "Сравнение версий",
            Page::Sync => "Общая папка",
            Page::Server if self.library.server.devices.is_some() => "Устройства сервера",
            Page::Server if self.library.server.audit.is_some() => "Ревизия сервера",
            Page::Server => "Videron Sync",
            Page::Voice => "Голосовой ввод",
            Page::Help => "Управление",
            Page::List => "",
        };
        let body = match &self.library.page {
            Page::Security | Page::Server if self.library.server.backups.is_some() => {
                self.backup_panel(self.library.server.backups.as_ref().unwrap(), w, p, cx)
            }
            Page::Import => self.import_panel(p, cx),
            Page::Export => self.export_panel(p, cx),
            Page::Extensions => self.extension_panel(w, p, cx),
            Page::Agents => self.agent_panel(w, p, cx),
            Page::List => self.catalog_menu(store, p, cx),
            Page::Manage => self.manage(store, p, cx),
            Page::Copy(r) => self.working_copy_panel(r, store, p, cx),
            Page::Security => match &self.library.protection {
                Some(form) => self.protection_panel(form, store, w, p, cx),
                None => self.settings_body(store, p, cx),
            },
            Page::Sync => self
                .preview_panel(w, p, cx)
                .unwrap_or_else(|| self.sync_details(store, p, cx)),
            Page::Server => self.server_panel(w, p, cx),
            Page::Voice => self.voice_panel(p, cx),
            Page::Help => self.help_body(w, p, cx),
            _ => self.catalog_form(store, w, p, cx),
        };
        let t = phase(self.library.opened, 0.12, w);
        if let Some(section) = self.library.settings {
            return self.settings_window(section, title, body, t, w, p, cx);
        }
        let width: f32 = if menu {
            304.
        } else if matches!(self.library.page, Page::Sync) && self.io.shared.conflict.is_some() {
            736.
        } else if self.library.server.backups.is_some()
            || matches!(
                self.library.page,
                Page::Import | Page::Export | Page::Extensions | Page::Agents
            )
        {
            534.
        } else if matches!(
            self.library.page,
            Page::Manage | Page::Copy(_) | Page::Security | Page::Voice | Page::Sync | Page::Server
        ) {
            490.
        } else {
            440.
        };
        let panel = crate::surfaces::popup(p)
            .id("catalog")
            .role(accesskit::Role::Dialog)
            .accessibility_id("library-dialog")
            .aria_label(crate::tr(if menu {
                "Переключить пространство"
            } else {
                title
            }))
            .occlude()
            .flex()
            .flex_col()
            .w(px(width.min(viewport(w).x - 24.)))
            .max_h(px((height - if menu { top + 10. } else { 36. }).max(112.)))
            .text_size(px(13.))
            .text_color(rgb(p.text))
            .opacity(t)
            .when(menu, |d| {
                d.absolute()
                    .left(px(12.))
                    .top(px(top - 3. * (1. - t)))
                    .p(px(6.))
            })
            .when(!menu, |d| {
                d.p(px(20.)).gap_4().child(
                    row()
                        .justify_between()
                        .child(
                            row()
                                .when(
                                    matches!(self.library.page, Page::Server)
                                        && self.library.server.devices.is_some(),
                                    |d| {
                                        d.child(
                                            button_for(
                                                "devices-back",
                                                Command::Device(server_ui::DeviceAction::Back),
                                                p,
                                                cx,
                                            )
                                            .child(icon(Symbol::Back, p.text)),
                                        )
                                    },
                                )
                                .when(
                                    self.library.server.audit.is_some()
                                        && self.library.server.backups.is_none()
                                        && !self.library.server.form.active(),
                                    |d| {
                                        d.child(crate::accessible_button(
                                            button_for(
                                                "audit-back",
                                                Command::Audit(server_ui::audit::Action::Back),
                                                p,
                                                cx,
                                            ),
                                            "audit-back",
                                            crate::tr("Назад"),
                                        ).child(icon(Symbol::Back, p.text)))
                                    },
                                )
                                .when(self.library.server.backups.is_some(), |d| {
                                    d.child(
                                        button_for(
                                            "backup-back",
                                            Command::Backup(backup_ui::Action::Back),
                                            p,
                                            cx,
                                        )
                                        .child(icon(Symbol::Back, p.text)),
                                    )
                                })
                                .when(
                                    matches!(self.library.page, Page::Extensions | Page::Agents),
                                    |d| {
                                        d.child(
                                            button_for("extension-back", Command::Cancel, p, cx)
                                                .child(icon(Symbol::Back, p.text)),
                                        )
                                    },
                                )
                                .when(matches!(self.library.page, Page::Voice), |d| {
                                    d.child(
                                        button_for("voice-back", Command::Cancel, p, cx)
                                            .child(icon(Symbol::Back, p.text)),
                                    )
                                })
                                .child(heading().child(crate::tr(title))),
                        )
                        .child(
                            crate::accessible_button(
                                control("page-close", p, false),
                                "page-close",
                                crate::tr("Закрыть"),
                            )
                            .child(icon(Symbol::Close, p.muted))
                            .on_click(cx.listener(|v, _, w, cx| v.dismiss_session_menu(w, cx))),
                        ),
                )
            })
            .child(
                div()
                    .id(if matches!(self.library.page, Page::Voice) {
                        "voice-body"
                    } else if self.library.protection.is_some() {
                        "protection-body"
                    } else if let Some(panel) = &self.library.server.backups {
                        if panel.review.is_some() {
                            "backup-review"
                        } else {
                            "backup-list"
                        }
                    } else if self.library.server.audit.is_some() {
                        self.library.server.audit_scroll_id()
                    } else if let Some(panel) = &self.library.server.devices {
                        if panel.target.is_some() {
                            "devices-confirm"
                        } else {
                            "devices-body"
                        }
                    } else {
                        "catalog-body"
                    })
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(menu, |d| d.track_scroll(&self.library.menu.scroll))
                    .when_some(self.library.extensions.as_ref(), |d, panel| {
                        d.track_scroll(&panel.nav.scroll)
                    })
                    .child(body),
            )
            .when_some(self.io.error, |d, msg| {
                d.child(sub(p).text_color(rgb(danger(p))).child(crate::tr(msg)))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .when(!menu, |d| {
                d.items_center().justify_center().bg(rgba(0x00000055))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| {
                    if v.pending_note(cx).is_none() {
                        v.dismiss_session_menu(w, cx)
                    }
                }),
            )
            .child(panel)
            .into_any_element()
    }
}
