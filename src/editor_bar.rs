use super::*;
use crate::{
    library_tools::{Icon, icon},
    session_panel::control,
};

#[path = "editor_bar/toolbar.rs"]
mod toolbar;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    Insert,
    Style,
    Color,
    Link,
    Find,
    More,
    Block(usize),
    Image(usize),
}
const STYLES: &[(&str, &str)] = &[
    ("paragraph", "Текст"),
    ("heading", "Заголовок"),
    ("subheading", "Подзаголовок"),
    ("quote", "Цитата"),
    ("bullet", "•   Список"),
    ("decimal", "1.   Нумерация"),
    ("parenthesis", "1)   Нумерация"),
    ("task", "Задача"),
    ("task-choice", "Задача с отменой"),
];
const INSERT: &[(&str, &str)] = &[
    ("image", "Изображение"),
    ("file", "Вложение"),
    ("table", "Таблица"),
    ("drawing", "Рисунок"),
    ("code", "Блок кода"),
    ("divider", "Разделитель"),
    ("credentials", "Учётные данные"),
    ("folder", "Ссылка на папку"),
    ("add-text", "Абзац"),
    ("add-task", "Задача"),
    ("add-choice", "Задача с отменой"),
];
const MORE: &[(&str, &str)] = &[
    ("outdent", "Уменьшить отступ"),
    ("indent", "Увеличить отступ"),
    ("find", "Найти и заменить"),
    ("undo", "Отменить"),
    ("redo", "Повторить"),
];
const LIGHT_COLORS: &[(&str, &str)] = &[
    ("default", "По умолчанию"),
    ("#a34340", "Красный"),
    ("#9f4f1d", "Оранжевый"),
    ("#84621a", "Жёлтый"),
    ("#227453", "Зелёный"),
    ("#295b86", "Синий"),
    ("#68498e", "Фиолетовый"),
    ("#9f3b73", "Розовый"),
];
const DARK_COLORS: &[(&str, &str)] = &[
    ("default", "По умолчанию"),
    ("#e6aaa0", "Красный"),
    ("#f0bb83", "Оранжевый"),
    ("#dbbf79", "Жёлтый"),
    ("#88ccad", "Зелёный"),
    ("#9dc9e2", "Синий"),
    ("#bba6db", "Фиолетовый"),
    ("#e99ac1", "Розовый"),
];

// Notes store literal hex values. Resolve just the paired presets at display
// time, leaving the document, custom hex field, clipboard and undo history intact.
pub(super) fn display_color(hex: &str, pal: Palette) -> &str {
    let (other, current) = if pal.bg == crate::DARK.bg {
        (LIGHT_COLORS, DARK_COLORS)
    } else {
        (DARK_COLORS, LIGHT_COLORS)
    };
    other
        .iter()
        .zip(current)
        .skip(1)
        .find(|((key, _), _)| key.eq_ignore_ascii_case(hex))
        .map_or(hex, |(_, (key, _))| *key)
}

pub(super) fn valid_url(raw: &str) -> bool {
    if raw.contains(['\\', '<', '>', '"'])
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    let Some((scheme, tail)) = raw.split_once(':') else {
        return false;
    };
    if scheme.eq_ignore_ascii_case("mailto") {
        return url::Url::parse(raw).is_ok_and(|url| !url.path().is_empty() && !url.has_host());
    }
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    tail.strip_prefix("//")
        .is_some_and(|host| !host.starts_with('/'))
        && url::Url::parse(raw).is_ok_and(|url| url.has_host())
}

fn valid_link(value: &str) -> bool {
    valid_url(value) || folder::path(Some(value)).is_ok()
}

impl Menu {
    fn panel_width(self, available: f32) -> f32 {
        let preferred: f32 = match self {
            Self::Find => 392.,
            Self::Link => 362.,
            _ => 208.,
        };
        preferred.min((available - 20.).max(0.))
    }

    fn stacked(self, width: f32) -> bool {
        // With inline actions, only width - 208 px remains for the query.
        self == Self::Find && width < 340.
    }

    fn input_width(self, width: f32) -> f32 {
        let inline = self == Self::Find && !self.stacked(width);
        (width - if inline { 208. } else { 36. }).max(0.)
    }

    fn items(self, embedded: bool, dark: bool) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Insert if embedded => &[("image", "Изображение"), ("code", "Блок кода")],
            Self::Insert => INSERT,
            Self::Style => STYLES,
            Self::More => MORE,
            Self::Color if dark => DARK_COLORS,
            Self::Color => LIGHT_COLORS,
            _ => &[],
        }
    }
}
impl Editor {
    fn applied_item(&self, menu: Menu) -> Option<&str> {
        match menu {
            Menu::Color => Some(
                self.doc
                    .text_color()
                    .map_or("default", |hex| display_color(hex, self.pal)),
            ),
            Menu::Style => Some(self.item_key()),
            _ => None,
        }
    }

    fn item_key(&self) -> &str {
        let b = &self.doc.body[self.doc.caret.row];
        b["listStyle"]
            .as_str()
            .or_else(|| b["type"].as_str())
            .unwrap_or("paragraph")
    }
    #[cfg(feature = "screenshots")]
    pub(crate) fn check_insert_items(&self) -> Vec<&'static str> {
        self.menu
            .filter(|m| *m == Menu::Insert)
            .map(|m| {
                m.items(self.embedded, self.pal.bg == crate::DARK.bg)
                    .iter()
                    .map(|item| item.0)
                    .collect()
            })
            .unwrap_or_default()
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_text_menu(&self) -> Vec<&'static str> {
        self.menu.map_or_else(Vec::new, |menu| {
            menu.items(self.embedded, self.pal.bg == crate::DARK.bg)
                .iter()
                .map(|pair| pair.0)
                .collect()
        })
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_hex_input(&self) -> Entity<CaptionInput> {
        assert!(self.menu == Some(Menu::Color));
        self.query.clone().unwrap()
    }

    pub(super) fn close_menu(&mut self) {
        self.menu = None;
        self.feedback.menu(false);
        self.keyboard_menu = false;
        self.grip = Default::default();
        self.menu_scroll = None;
        self.code_menu = None;
        self.query = None;
        self.link_invalid = false;
        self.replace = None;
        self.finder = Default::default();
        self.message = None;
        self.quick_scope = None;
        self.quick_status = None;
    }
    pub(super) fn open_menu(&mut self, menu: Menu, w: &mut Window, cx: &mut Context<Self>) {
        self.quick_handle = None;
        if self.doc.quick_empty() && menu != Menu::Find {
            return;
        }
        let same = self.menu == Some(menu);
        self.close_menu();
        self.focus.focus(w, cx);
        cx.notify();
        if same {
            return;
        }
        self.menu = Some(menu);
        self.feedback.menu(true);
        let items = menu.items(self.embedded, self.pal.bg == crate::DARK.bg);
        self.choice = self
            .applied_item(menu)
            .and_then(|id| {
                items
                    .iter()
                    .position(|(key, _)| id.eq_ignore_ascii_case(key))
            })
            .unwrap_or(0);
        if !items.is_empty() {
            let scroll = ScrollHandle::new();
            scroll.scroll_to_item(self.choice);
            self.menu_scroll = Some(scroll);
        }
        if menu == Menu::Color {
            let hex = self.doc.text_color().unwrap_or_default();
            self.query = Some(cx.new(|cx| {
                CaptionInput::single_line(hex.to_owned(), cx)
                    .placeholder("#RRGGBB")
                    .limit(7)
            }));
        }
        if matches!(menu, Menu::Link | Menu::Find) {
            let link = menu == Menu::Link;
            let (mut url, selected) = if link {
                self.doc.link_fields()
            } else if self.doc.anchor.row != self.doc.caret.row
                || self.doc.anchor.byte.abs_diff(self.doc.caret.byte) > 4096
            {
                ("", String::new())
            } else {
                ("", self.doc.selected())
            };
            let caption = if selected.contains('\n') {
                String::new()
            } else {
                selected
            };
            if link && url.is_empty() && valid_link(caption.trim()) {
                url = caption.trim();
            }
            let q = cx.new(|cx| {
                CaptionInput::single_line(
                    if link {
                        url.to_owned()
                    } else {
                        caption.clone()
                    },
                    cx,
                )
                .placeholder(if link {
                    "Адрес ссылки или полный путь к папке"
                } else if self.quick {
                    "Найти запись"
                } else {
                    "Найти в заметке"
                })
            });
            self.replace = Some(cx.new(|cx| {
                CaptionInput::single_line(if link { caption } else { String::new() }, cx)
                    .placeholder(if link {
                        "Подпись"
                    } else {
                        "Заменить на"
                    })
            }));
            self.query = Some(q.clone());
            q.read(cx).focus_handle(cx).focus(w, cx);
            if link {
                cx.observe(&q, |v, q, cx| {
                    if v.link_invalid
                        && v.query.as_ref() == Some(&q)
                        && valid_link(q.read(cx).as_str().trim())
                    {
                        v.link_invalid = false;
                        cx.notify();
                    }
                })
                .detach();
            } else {
                self.finder.remember_selection(&self.doc);
                self.observe_find(cx);
                self.refresh_matches(cx);
            }
        }
    }

    pub(crate) fn focus_find(&mut self, replace: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.menu != Some(Menu::Find) {
            self.open_menu(Menu::Find, w, cx);
        }
        if replace {
            self.finder.collapsed = false;
        }
        let field = if replace
            && self
                .query
                .as_ref()
                .is_some_and(|q| !q.read(cx).as_str().is_empty())
        {
            &self.replace
        } else {
            &self.query
        };
        if let Some(field) = field {
            field.update(cx, |f, cx| f.focus_and_select(w, cx));
        }
    }

    fn apply_color(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let value = self.query.as_ref().unwrap().read(cx).value();
        let hex = value.trim_start_matches('#');
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            self.message = Some("Введите шесть цифр цвета, например #478AD2");
            cx.notify();
            return;
        }
        self.doc.mark("color", Value::String(format!("#{hex}")));
        self.resume(w, cx);
        self.changed(cx);
    }
    fn apply_link(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let url = self.query.as_ref().unwrap().read(cx).value();
        let url = url.trim();
        let label = self.replace.as_ref().unwrap().read(cx).value();
        // Preserve selected whitespace and run boundaries when the supplied
        // caption already matches the original formatted text.
        let label = if label.trim().is_empty() {
            ""
        } else {
            label.as_str()
        };
        if valid_url(url) {
            self.doc.link(url, label);
        } else if let Ok(path) = folder::path(Some(url)) {
            self.doc.folder_link(&path.to_string_lossy(), label);
        } else {
            self.link_invalid = true;
            self.query
                .as_ref()
                .unwrap()
                .read(cx)
                .focus_handle(cx)
                .focus(w, cx);
            cx.notify();
            return;
        }
        self.resume(w, cx);
        self.changed(cx);
    }
    pub(super) fn menu_key(
        &mut self,
        key: &str,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(menu) = self.menu else { return false };
        if self
            .query
            .iter()
            .chain(&self.replace)
            .any(|field| field.read(cx).composing())
        {
            return false;
        }
        if let Menu::Block(row) | Menu::Image(row) = menu {
            return self.block_menu_key(row, key, e, w, cx);
        }
        let items = menu.items(self.embedded, self.pal.bg == crate::DARK.bg);
        let mut focus_hex = false;
        let m = e.keystroke.modifiers;
        if menu == Menu::Find
            && let Some(option) = find::Toggle::from_key(&e.keystroke)
        {
            if !e.is_held {
                self.toggle_find(option, cx);
            }
            return true;
        }
        match key {
            "escape" if self.keyboard_menu => {
                self.close_menu();
                self.toolbar_focus.focus(w, cx);
            }
            "escape" => self.resume(w, cx),
            "tab" if menu == Menu::Color => {
                let field = self.query.as_ref().unwrap();
                if field.read(cx).focus_handle(cx).is_focused(w) {
                    self.focus.focus(w, cx);
                } else {
                    field.update(cx, |f, cx| f.focus_and_select(w, cx));
                    focus_hex = true;
                }
            }
            "tab" if menu == Menu::Find && self.finder.collapsed => {
                self.finder.collapsed = false;
                self.replace
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .focus_handle(cx)
                    .focus(w, cx);
            }
            "tab" if menu == Menu::Link && self.doc.anchor.row != self.doc.caret.row => {
                self.query
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .focus_handle(cx)
                    .focus(w, cx);
            }
            "tab" if items.is_empty() => {
                let a = self.query.as_ref().unwrap().read(cx).focus_handle(cx);
                let b = self.replace.as_ref().unwrap().read(cx).focus_handle(cx);
                if a.is_focused(w) {
                    b.focus(w, cx)
                } else {
                    a.focus(w, cx)
                }
            }
            "enter"
                if menu == Menu::Color
                    && self
                        .query
                        .as_ref()
                        .is_some_and(|q| q.read(cx).focus_handle(cx).is_focused(w)) =>
            {
                self.apply_color(w, cx)
            }
            _ if menu == Menu::Find && crate::shortcuts::find_mode(&e.keystroke).is_some() => self
                .focus_find(
                    crate::shortcuts::find_mode(&e.keystroke) == Some(true),
                    w,
                    cx,
                ),
            "enter"
                if menu == Menu::Find
                    && !self.finder.collapsed
                    && crate::shortcuts::replace_all(&e.keystroke) =>
            {
                if !e.is_held {
                    self.replace_matches(true, cx);
                }
            }
            "enter"
                if menu == Menu::Find
                    && m == Modifiers::default()
                    && self
                        .replace
                        .as_ref()
                        .is_some_and(|f| f.read(cx).focus_handle(cx).is_focused(w)) =>
            {
                if !e.is_held {
                    self.replace_matches(false, cx);
                }
            }
            "enter" | "f3" if menu == Menu::Find => self.find(m.shift, cx),
            "enter" if menu == Menu::Link => {
                if !e.is_held {
                    self.apply_link(w, cx)
                }
            }
            _ if items.is_empty() => return false,
            "up" => self.choice = (self.choice + items.len() - 1) % items.len(),
            "down" => self.choice = (self.choice + 1) % items.len(),
            "home" => self.choice = 0,
            "end" => self.choice = items.len() - 1,
            "enter" => self.command(items[self.choice].0, w, cx),
            _ => return false,
        }
        if let Some(scroll) = &self.menu_scroll {
            // The custom HEX field follows all swatches.
            scroll.scroll_to_item(if focus_hex { items.len() } else { self.choice });
        }
        cx.notify();
        true
    }
    fn folder_link(&mut self, cx: &mut Context<Self>) {
        let ticket = crate::session::epoch(cx);
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        let rev = self.doc.revision();
        let generation = self.widgets.generation;
        let selected = (self.doc.anchor, self.doc.caret);
        cx.spawn(async move |weak, cx| {
            let path = match prompt.await {
                Ok(Ok(Some(paths))) => {
                    let Some(path) = paths.first() else { return };
                    folder::path(path.to_str())
                }
                Ok(Ok(None)) => return,
                _ => Err("Не удалось открыть окно выбора папки"),
            };
            let _ = weak.update(cx, |v, cx| {
                if !crate::session::valid(ticket, cx)
                    || generation != v.widgets.generation
                    || rev != v.doc.revision()
                    || selected != (v.doc.anchor, v.doc.caret)
                {
                    return;
                }
                let path = match path {
                    Ok(p) => p,
                    Err(error) => {
                        v.message = Some(error);
                        cx.notify();
                        return;
                    }
                };
                // Doc already preserves a selection or derives the folder name.
                v.doc.folder_link(&path.to_string_lossy(), "");
                v.changed(cx);
            });
        })
        .detach();
    }
    fn command(&mut self, id: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        // An unavailable history action must not dismiss a dialog or steal focus.
        if matches!(id, "undo" | "redo") && !self.doc.can_replay(id == "redo") {
            return;
        }
        self.quick_handle = None;
        if matches!(
            (self.menu, id),
            (Some(Menu::Insert), "insert")
                | (Some(Menu::Style), "styles")
                | (Some(Menu::Color), "color")
                | (Some(Menu::Link), "link")
                | (Some(Menu::Find), "find")
                | (Some(Menu::More), "more")
        ) {
            self.resume(w, cx);
            return;
        }
        let choosing_style = self.menu == Some(Menu::Style);
        self.close_menu();
        self.focus.focus(w, cx);
        self.marked = None;
        match id {
            "insert" => self.open_menu(Menu::Insert, w, cx),
            "styles" => self.open_menu(Menu::Style, w, cx),
            "color" => self.open_menu(Menu::Color, w, cx),
            "link" => self.open_menu(Menu::Link, w, cx),
            "more" => self.open_menu(Menu::More, w, cx),
            "find" => self.open_menu(Menu::Find, w, cx),
            "folder" => self.folder_link(cx),
            "add-text" | "add-task" | "add-choice" => {
                let mut block = json!({"type":"paragraph","runs":[]});
                if id != "add-text" {
                    block["listStyle"] = if id == "add-task" {
                        "task".into()
                    } else {
                        "task-choice".into()
                    };
                }
                self.doc.insert(block);
            }
            "bold" | "italic" | "underline" => self.doc.toggle(id),
            "indent" | "outdent" => self.doc.indent(id == "outdent"),
            "undo" | "redo" => self.undo_editor(id == "redo", cx),
            "task" if !choosing_style => self.doc.toggle_checklist(),
            "default" => self.doc.mark("color", Value::Null),
            c if c.starts_with('#') => self.doc.mark("color", c.into()),
            c if STYLES.iter().any(|s| s.0 == c) => {
                self.doc
                    .style(if c == self.item_key() { "paragraph" } else { c })
            }
            _ if !self.embedded || matches!(id, "image" | "code") => {
                self.insert_widget(id, w, cx);
            }
            _ => return,
        }
        self.changed(cx);
    }
}
impl Editor {
    pub(super) fn menu_ui(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu?;
        let p = self.pal;
        let h = self.width;
        let dialog = matches!(menu, Menu::Link | Menu::Find);
        let width = menu.panel_width(h);
        let stacked = menu.stacked(width);
        let dx = match menu {
            Menu::Insert => -291.,
            Menu::Style => -182.,
            Menu::Color => 41.,
            Menu::More => 135.,
            Menu::Link => -65.,
            Menu::Find => h * 0.5 - width - 18.,
            Menu::Block(row) | Menu::Image(row) => {
                return Some(self.block_menu(row, w, cx));
            }
        };
        let left = (h * 0.5 + dx).clamp(6., (h - width - 6.).max(6.));
        let mut panel = div()
            .id("edit-menu")
            .opacity(self.feedback.menu_opacity)
            .when_some(self.menu_scroll.as_ref(), |d, scroll| {
                d.track_scroll(scroll)
            })
            .max_h(px(if self.embedded {
                (f32::from(self.viewport.size.height) - 10.).max(118.)
            } else {
                (f32::from(w.viewport_size().height) - 160.).max(90.)
            }))
            .overflow_y_scroll()
            .absolute()
            .top(px(self.chrome.top() + 40.))
            .left(px(left))
            .w(px(width))
            .flex()
            .flex_col()
            .p_1()
            .gap(px(2.))
            .rounded_lg()
            .shadow_md()
            .occlude()
            .bg(rgb(p.panel))
            .border_1()
            .border_color(rgb(p.divider()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if dialog {
            let link = menu == Menu::Link;
            let fields = [
                self.query.as_ref().unwrap().clone(),
                self.replace.as_ref().unwrap().clone(),
            ];
            let count = self.finder.hits.len();
            let position = self.finder.current(&self.doc);
            let error = self.finder.error.or(self.finder.replacement_error);
            if !link {
                panel = panel.capture_key_down(cx.listener(Self::capture_find_history));
            }
            for (i, f) in fields.into_iter().enumerate() {
                if i == 1
                    && if link {
                        self.doc.anchor.row != self.doc.caret.row
                    } else {
                        self.finder.collapsed
                    }
                {
                    continue;
                }
                f.update(cx, |v, cx| {
                    v.resize(menu.input_width(width), p.bg == crate::DARK.bg, cx)
                });
                let invalid = match (link, i) {
                    (true, 0) => self.link_invalid,
                    (true, _) => false,
                    (false, 0) => self.finder.error.is_some(),
                    (false, _) => self.finder.replacement_error.is_some(),
                };
                let focused = f.read(cx).focus_handle(cx).is_focused(w);
                let field = div()
                    .flex()
                    .flex_shrink_0()
                    .gap_1()
                    .items_center()
                    .when(stacked, |d| d.flex_col().items_end())
                    .child(
                        div()
                            .when(stacked, |d| d.w_full())
                            .when(!stacked, |d| d.flex_1())
                            .min_w_0()
                            .px_2()
                            .rounded(px(7.))
                            .border_1()
                            .border_color(rgb(if invalid {
                                p.danger()
                            } else if focused {
                                p.accent()
                            } else {
                                p.inset()
                            }))
                            .bg(rgb(p.inset()))
                            .child(f),
                    );
                panel = panel.child(if link {
                    field
                } else {
                    field.child(
                        self.find_actions(i, count, position, cx)
                            .when(stacked, |d| d.w_full()),
                    )
                });
                if link && i == 0 && self.link_invalid {
                    panel = panel.child(
                        div()
                            .px_2()
                            .py_1()
                            .text_size(px(12.))
                            .text_color(rgb(p.danger()))
                            .child(crate::tr(
                                "Введите http://, https://, mailto: или полный путь к папке",
                            )),
                    );
                }
            }
            if !link {
                if let Some(msg) = error {
                    panel = panel.child(
                        div()
                            .px_2()
                            .py_1()
                            .text_size(px(12.))
                            .text_color(rgb(p.danger()))
                            .child(crate::tr(msg)),
                    );
                } else if self.finder.empty_only {
                    panel = panel.child(
                        div()
                            .px_2()
                            .py_1()
                            .text_size(px(12.))
                            .text_color(rgb(p.muted))
                            .child(crate::tr("Текст будет вставлен в найденные позиции")),
                    );
                } else if self.finder.options.regex && !self.finder.collapsed {
                    panel = panel.child(
                        div()
                            .px_2()
                            .py_1()
                            .text_size(px(12.))
                            .text_color(rgb(p.muted))
                            .child(crate::tr("Группы  $1, $2    ·    Всё совпадение  $0")),
                    );
                }
                if stacked || self.quick || self.finder.has_selection() {
                    panel = panel.child(self.find_modes(cx));
                }
            }
            panel = panel.child(
                div()
                    .flex()
                    .flex_wrap()
                    .flex_shrink_0()
                    .justify_end()
                    .items_center()
                    .gap_1()
                    .when(
                        link && self
                            .doc
                            .run_at(self.doc.anchor.min(self.doc.caret))
                            .is_some_and(|run| {
                                run["href"].is_string() || run["folderPath"].is_string()
                            }),
                        |d| {
                            let remove = crate::accessible_button(
                                control("remove-link", p, false),
                                "remove-link",
                                crate::tr("Убрать ссылку"),
                            )
                            .flex_shrink_0()
                            .relative()
                            .child(crate::tr("Убрать ссылку"))
                            .on_click(cx.listener(|v, _, w, cx| {
                                v.doc.link("", "");
                                v.resume(w, cx);
                                v.changed(cx);
                            }));
                            #[cfg(feature = "screenshots")]
                            let remove = crate::library_checks::watch_filter(remove, "remove-link");
                            d.child(remove).child(div().flex_1())
                        },
                    )
                    .when(
                        !link && !stacked && !self.quick && !self.finder.has_selection(),
                        |d| d.child(self.find_modes(cx)).child(div().flex_1()),
                    )
                    .when(!link && self.finder.has_selection(), |d| {
                        d.child(self.find_scope_button(cx)).child(div().flex_1())
                    })
                    .when(self.quick && !link && !self.doc.quick_empty(), |d| {
                        let label = self.quick_scope.map_or(
                            crate::tr_owned("В текущей записи"),
                            |row| {
                                crate::tr_format(
                                    "Только № {index}",
                                    &[("index", &(row + 1).to_string())],
                                )
                            },
                        );
                        let b = crate::accessible_button(
                            control("find-in-entry", p, self.quick_scope.is_some()),
                            "find-in-entry",
                            label.clone().into(),
                        )
                        .aria_toggled(self.quick_scope.is_some().into())
                        .flex_shrink_0()
                        .relative()
                        .child(label)
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.quick_scope = v.quick_scope.is_none().then_some(v.doc.caret.row);
                            v.refresh_matches(cx);
                            if let Some(q) = &v.query {
                                q.read(cx).focus_handle(cx).focus(w, cx);
                            }
                            cx.notify();
                        }));
                        #[cfg(feature = "screenshots")]
                        let b = crate::library_checks::watch_filter(b, "find-in-entry");
                        d.child(b).child(div().flex_1())
                    })
                    .child(
                        crate::accessible_button(
                            control("close-find", p, false),
                            "close-find",
                            crate::tr("Закрыть"),
                        )
                        .flex_shrink_0()
                        .child(crate::tr("Закрыть"))
                        .on_click(cx.listener(|v, _, w, cx| v.resume(w, cx))),
                    )
                    .when(link, |d| {
                        d.child(
                            crate::accessible_button(
                                crate::session_panel::filled_action("apply-link", p),
                                "apply-link",
                                crate::tr("Применить"),
                            )
                            .flex_shrink_0()
                            .child(crate::tr("Применить"))
                            .on_click(cx.listener(|v, _, w, cx| v.apply_link(w, cx))),
                        )
                    }),
            );
        } else {
            // The highlighted row follows the keyboard. A check stays on the
            // applied style or colour while the user explores other options.
            let applied = self.applied_item(menu);
            for (i, &(key, label)) in menu
                .items(self.embedded, self.pal.bg == crate::DARK.bg)
                .iter()
                .enumerate()
            {
                let color = key
                    .strip_prefix('#')
                    .and_then(|s| u32::from_str_radix(s, 16).ok());
                let current = i == self.choice;
                let unavailable =
                    matches!(key, "undo" | "redo") && !self.doc.can_replay(key == "redo");
                panel = panel.child(
                    control(("edit-item", i), p, current)
                        .role(accesskit::Role::MenuItem)
                        .accessibility_id(format!("edit-item-{key}"))
                        .aria_label(crate::tr(label))
                        .aria_selected(current)
                        .rounded(px(7.))
                        .when(current, |d| {
                            d.bg(rgb(p.selection())).text_color(rgb(p.accent()))
                        })
                        .when(unavailable, |d| {
                            d.opacity(0.5)
                                .cursor_default()
                                .a11y_synthetic_children(|node| node.parent_node().set_disabled())
                        })
                        .when(menu == Menu::More, |d| {
                            let ink = if current { p.accent() } else { p.muted };
                            d.children(toolbar::overflow_icon(key, ink))
                        })
                        .flex_shrink_0()
                        .justify_start()
                        .text_size(px(13.))
                        .when_some(color, |d, c| {
                            d.child(div().size(px(12.)).rounded_full().bg(rgb(c)))
                        })
                        .child(div().truncate().child(crate::tr(label)))
                        .when(
                            applied.is_some_and(|id| id.eq_ignore_ascii_case(key)),
                            |d| d.child(div().flex_1()).child(icon(Icon::Check, p.accent())),
                        )
                        .when(!unavailable, |d| {
                            d.on_click(cx.listener(move |v, _, w, cx| v.command(key, w, cx)))
                        }),
                );
            }
        }
        if menu == Menu::Color {
            let f = self.query.as_ref().unwrap();
            f.update(cx, |v, cx| {
                v.resize((width - 95.).max(0.), p.bg == crate::DARK.bg, cx)
            });
            panel = panel.child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .gap_1()
                    .px_1()
                    .items_center()
                    .child(
                        div()
                            .bg(rgb(p.inset()))
                            .rounded(px(7.))
                            .border_1()
                            .border_color(rgb(if f.read(cx).focus_handle(cx).is_focused(w) {
                                p.accent()
                            } else {
                                p.inset()
                            }))
                            .px(px(7.))
                            .child(f.clone()),
                    )
                    .child(
                        crate::accessible_button(
                            control("custom-color", p, false),
                            "custom-color",
                            "OK".into(),
                        )
                        .flex_shrink_0()
                        .child("OK")
                        .on_click(cx.listener(|v, _, w, cx| v.apply_color(w, cx))),
                    ),
            );
        }
        let mut layer = div().absolute().inset_0();
        if menu != Menu::Find {
            layer = layer.child(
                div()
                    .id("close-edit-menu")
                    .absolute()
                    .inset_0()
                    .top(px(self.chrome.top() + 44.))
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _, w, cx| {
                            cx.stop_propagation();
                            v.resume(w, cx)
                        }),
                    ),
            );
        }
        Some(layer.child(panel).into_any_element())
    }
}
#[cfg(test)]
mod color_tests {
    use super::{DARK_COLORS, LIGHT_COLORS, display_color};
    use crate::draw::{DARK, LIGHT, Palette};
    use crate::editor::paint::rich_run;
    use gpui::{Hsla, rgb};
    use serde_json::json;
    use videron_map::ink_color::parse_hex;

    #[test]
    fn text_and_menu_share_readable_presets_after_a_theme_change() {
        assert_eq!(LIGHT_COLORS.len(), DARK_COLORS.len());
        for (&(light, name), &(dark, other)) in LIGHT_COLORS.iter().zip(DARK_COLORS).skip(1) {
            assert_eq!(name, other);
            for (p, expected) in [(LIGHT, light), (DARK, dark)] {
                let ink = parse_hex(expected).unwrap();
                assert!(Palette::contrast_ratio(p.bg, ink) >= 4.5, "{name}");
                for stored in [light, dark] {
                    let hex = stored.to_ascii_uppercase();
                    let run = json!({"text":"x","color":hex});
                    assert!(display_color(&hex, p).eq_ignore_ascii_case(expected));
                    let drawn = rich_run(&run, 1, "paragraph", false, p);
                    assert_eq!(drawn.color, Hsla::from(rgb(ink)));
                    assert_eq!(run["color"], hex);
                }
            }
        }
    }

    #[test]
    fn custom_text_colours_and_completed_task_style_survive_theme_changes() {
        let run = json!({"text":"x","color":"#9dC9e3","href":"https://example.org"});
        for p in [LIGHT, DARK] {
            assert_eq!(display_color("#9dC9e3", p), "#9dC9e3");
            let link = rich_run(&run, 1, "paragraph", false, p);
            assert_eq!(link.color, Hsla::from(rgb(0x9dc9e3)));
            assert!(link.underline.is_some());
            let done = rich_run(&run, 1, "paragraph", true, p);
            assert_eq!(done.color, Hsla::from(rgb(p.muted)));
            assert!(done.strikethrough.is_some());
        }
    }
}

#[cfg(test)]
mod layout_tests {
    use super::Menu;

    #[test]
    fn search_keeps_room_for_typing_in_narrow_editors() {
        for available in [240., 280., 320., 359., 360., 407., 800.] {
            let width = Menu::Find.panel_width(available);
            assert!(width + 20. <= available);
            assert_eq!(Menu::Find.stacked(width), available < 360.);
            let input = Menu::Find.input_width(width);
            assert!(input >= 132.);
            let actions = if Menu::Find.stacked(width) { 0. } else { 174. };
            assert!(input + actions + 28. <= width);
        }
        assert_eq!(Menu::Find.panel_width(900.), 392.);
        assert_eq!(Menu::Link.input_width(362.), 326.);
        assert!(!Menu::Link.stacked(280.));
        assert_eq!(Menu::Insert.panel_width(210.), 190.);
        assert_eq!(Menu::Find.panel_width(10.), 0.);
    }
}

#[cfg(test)]
mod link_tests {
    use super::{valid_link, valid_url};

    #[test]
    fn link_address_schemes_native_paths_and_unsupported_targets() {
        for address in [
            "https://example.test/папки",
            "HTTP://example.test:8090/",
            "mailto:review@example.test?subject=Go%20to",
        ] {
            assert!(valid_url(address), "{address}");
            assert!(valid_link(address), "{address}");
        }
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("Мои заметки");
        let raw = dest.to_str().unwrap();
        assert!(valid_link(raw));
        assert!(!valid_url(raw));
        assert!(!dest.exists(), "no filesystem side effects from validation");
        for bad in [
            "",
            "relative/note",
            "../other",
            "mailto:",
            "mailto:?subject=empty",
            "https://",
            "http:///",
            "http://host:99999/",
            "file:///C:/",
            "ftp://example.test/",
            "javascript:alert(1)",
            "https://example.test/\n",
            "https://example.test/with spaces",
            "https:\\example.test",
            r"C:relative",
            "/safe/../other",
            "/control\tchar",
        ] {
            assert!(!valid_link(bad), "{bad}");
        }
    }
}
