//! Workspace-only search controls. The link and tag pickers have their
//! own scope and should never inherit any of these restrictions.
use super::*;
use crate::search_scope::{self, Choice, Scope};
use full_text::{Field, Options};

pub(super) const MISSING: &str = "Папка или сетка недоступна";

#[derive(Default)]
pub(super) struct Filters {
    pub(super) expanded: bool,
    pub(super) options: Options,
    pub(super) pinned: bool,
    pub(super) scope: Scope,
    label: String,
    pub(super) picker: Option<Picker>,
}

pub(super) struct Picker {
    choices: Vec<Choice>,
    cursor: usize,
    scroll: UniformListScrollHandle,
}

#[derive(Clone, Copy)]
enum Change {
    Toggle,
    Reset,
    Field(Field),
    Kind(Option<Kind>),
    Pinned,
    Case,
    Regex,
    Literal,
    Pick,
    Choose(usize),
    AllFolders,
}

fn scope_name(scope: &Scope, label: &str) -> SharedString {
    match scope {
        Scope::All => crate::tr("Всё пространство"),
        Scope::Root => crate::tr("Верхний уровень"),
        Scope::Folder(_) | Scope::Grid { .. } => SharedString::new(label),
    }
}

impl Filters {
    pub(super) fn refresh_scope(
        &mut self,
        maps: &[FolderMap],
        index: &videron_map::directory::Directory,
    ) {
        if self.picker.is_none() && matches!(self.scope, Scope::All | Scope::Root) {
            return;
        }
        let choices = search_scope::choices(maps, index);
        if let Some(choice) = choices.iter().find(|c| c.scope == self.scope) {
            self.label.clone_from(&choice.label);
        }
        if let Some(p) = &mut self.picker {
            let selected = p
                .choices
                .get(p.cursor)
                .map(|c| &c.scope)
                .unwrap_or(&self.scope);
            p.cursor = choices
                .iter()
                .position(|c| &c.scope == selected)
                .unwrap_or(0);
            p.choices = choices;
            p.scroll.scroll_to_item(p.cursor, ScrollStrategy::Nearest);
        }
    }

    pub(super) fn copy_conditions(&self) -> Self {
        Self {
            expanded: self.expanded,
            options: self.options,
            pinned: self.pinned,
            scope: self.scope.clone(),
            label: self.label.clone(),
            picker: None,
        }
    }

    pub(super) fn active(&self) -> bool {
        self.options != Options::default() || self.pinned || self.scope != Scope::All
    }

    pub(super) fn restricts_notes(&self) -> bool {
        self.pinned || self.options.kind.is_some() || self.scope != Scope::All
    }

    fn summary(&self) -> String {
        let mut parts = Vec::new();
        match self.options.field {
            Field::All => {}
            Field::Title => parts.push(crate::tr("В названиях")),
            Field::Body => parts.push(crate::tr("В тексте")),
            Field::Tags => parts.push(crate::tr("В тегах")),
        }
        if let Some(kind) = self.options.kind {
            parts.push(crate::tr(match kind {
                Kind::Text => "Текстовые",
                Kind::Canvas => "Холсты",
                Kind::Data => "Данные",
                Kind::Quick => "Быстрые",
            }));
        }
        if self.pinned {
            parts.push(crate::tr("Закреплённые"));
        }
        if self.options.case_sensitive {
            parts.push("Aa".into());
        }
        if self.options.regex {
            parts.push(crate::tr("Рег. выражение"));
        }
        if self.scope != Scope::All {
            parts.push(scope_name(&self.scope, &self.label));
        }
        parts.join(" · ")
    }
}

fn watched<T: ParentElement>(control: T, _id: impl Into<String>) -> T {
    #[cfg(feature = "screenshots")]
    return crate::library_checks::watch_filter(control, _id);
    #[cfg(not(feature = "screenshots"))]
    control
}

impl MapView {
    fn filter_change(&mut self, change: Change, w: &mut Window, cx: &mut Context<Self>) {
        if !self.search.open
            || !matches!(self.search.purpose, Purpose::Search)
            || self.shielded()
            || session::pending(cx)
        {
            return;
        }
        let Some(input) = self.search.input.clone() else {
            return;
        };
        if !matches!(change, Change::Toggle | Change::Pick) {
            self.search.resume = None;
        }
        let f = &mut self.search.filters;
        let picker = f.picker.take();
        let previous = (f.options, f.pinned, f.scope.clone());
        match change {
            Change::Toggle => f.expanded = !f.expanded,
            Change::Reset => {
                *f = Filters {
                    expanded: f.expanded,
                    ..Default::default()
                }
            }
            Change::Field(v) => f.options.field = v,
            Change::Kind(v) => f.options.kind = v,
            Change::Pinned => f.pinned = !f.pinned,
            Change::Case => f.options.case_sensitive = !f.options.case_sensitive,
            Change::Regex => f.options.regex = !f.options.regex,
            Change::Literal => f.options.regex = false,
            Change::Pick => {
                if picker.is_none() {
                    let choices =
                        search_scope::choices(&self.maps[FOLDERS..], &self.explorer.index);
                    let cursor = choices.iter().position(|c| c.scope == f.scope).unwrap_or(0);
                    let scroll = UniformListScrollHandle::default();
                    scroll.scroll_to_item(cursor, ScrollStrategy::Nearest);
                    f.picker = Some(Picker {
                        choices,
                        cursor,
                        scroll,
                    });
                }
            }
            Change::Choose(i) => {
                let Some(choice) = picker.as_ref().and_then(|p| p.choices.get(i)) else {
                    return;
                };
                f.scope = choice.scope.clone();
                f.label = choice.label.clone();
            }
            Change::AllFolders => {
                f.scope = Scope::All;
                f.label.clear();
            }
        }
        let membership_changed = previous.1 != f.pinned || previous.2 != f.scope;
        if membership_changed {
            self.search.rows = None;
        }
        let options = f.options;
        if membership_changed || previous.0 != options {
            let text = input.read(cx).as_str();
            let query = if options.regex { text } else { text.trim() };
            self.request_search(query.to_owned(), false, w, cx);
        }
        input.read(cx).focus_handle(cx).focus(w, cx);
        cx.notify();
    }

    pub(super) fn scope_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(picker) = &mut self.search.filters.picker else {
            return false;
        };
        let i = picker.cursor;
        let last = picker.choices.len().saturating_sub(1);
        match k.key.as_str() {
            "escape" => self.filter_change(Change::Pick, w, cx),
            "enter" => self.filter_change(Change::Choose(i), w, cx),
            "up" | "down" | "pageup" | "pagedown" | "home" | "end" => {
                picker.cursor = match k.key.as_str() {
                    "home" => 0,
                    "end" => last,
                    "up" => i.saturating_sub(1),
                    "down" => (i + 1).min(last),
                    "pageup" => i.saturating_sub(5),
                    _ => (i + 5).min(last),
                };
                picker
                    .scroll
                    .scroll_to_item(picker.cursor, ScrollStrategy::Nearest);
            }
            _ => return false,
        }
        true
    }
}

fn row() -> Div {
    div().flex().items_center().gap(px(4.)).h(px(27.)).w_full()
}

fn label(name: &'static str, pal: Palette) -> Div {
    div()
        .w(px(84.))
        .flex_shrink_0()
        .text_color(rgb(pal.muted))
        .child(crate::tr(name))
}

fn button(
    id: &'static str,
    active: bool,
    change: Change,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> Stateful<Div> {
    let tint = pal.outline[1];
    let d = div()
        .id(id)
        .relative()
        .cursor_pointer()
        .h(px(26.))
        .px(px(8.))
        .gap(px(5.))
        .rounded(px(5.))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.))
        .whitespace_nowrap()
        .text_color(rgb(if active { tint } else { pal.text }))
        .when(active, |d| {
            d.bg(rgba(tint << 8 | 0x23))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .hover(move |d| {
            if active {
                d.bg(rgba(tint << 8 | 0x34))
            } else {
                d.bg(rgb(pal.active))
            }
        })
        .on_click(cx.listener(move |v, _, w, cx| v.filter_change(change, w, cx)));
    watched(d, id)
}

impl MapView {
    pub(super) fn search_filters(
        &self,
        pal: Palette,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let f = &self.search.filters;
        let active = f.active();
        let short = width < 490.;
        let pending = self.search.running.is_some() && !self.search.matches.is_empty();
        let toggle = button("toggle", active || f.expanded, Change::Toggle, pal, cx)
            .child(crate::tr("Фильтры"))
            .child(if f.expanded { "⌃" } else { "⌄" });
        let header = row()
            .child(toggle)
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .px_1()
                    .truncate()
                    .text_color(rgb(pal.muted))
                    .child(if pending {
                        crate::tr_owned("Ищу… Пока видны прежние результаты")
                    } else if !f.expanded && active {
                        f.summary()
                    } else if self.search.query.is_empty() {
                        crate::tr_owned("Недавние")
                    } else {
                        String::new()
                    }),
            )
            .when(active, |d| {
                d.child(
                    button("reset", false, Change::Reset, pal, cx)
                        .text_color(rgb(pal.outline[1]))
                        .child(crate::tr("Сбросить")),
                )
            })
            .when(!active && !pending, |d| {
                d.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(pal.muted))
                        .truncate()
                        .child(crate::tr("Без защищённых заметок и учётных данных")),
                )
            });
        // Namespace child IDs separately from the map's zoom reset and toolbar.
        let panel = div()
            .id("workspace-search-filters")
            .flex()
            .flex_col()
            .gap_1()
            .text_size(px(12.))
            .child(header);
        if !f.expanded {
            return panel.into_any_element();
        }
        let mut fields = row().child(label("Где искать", pal));
        for (id, name, key) in [
            ("field-all", "Везде", Field::All),
            ("field-title", "Название", Field::Title),
            ("field-body", "Текст", Field::Body),
            ("field-tags", "Теги", Field::Tags),
        ] {
            fields = fields.child(
                button(id, f.options.field == key, Change::Field(key), pal, cx)
                    .child(crate::tr(name)),
            );
        }
        let mut types = row().child(label("Тип", pal));
        for (id, name, key) in [
            ("type-all", "Все", None),
            (
                "type-text",
                if short {
                    "Текст"
                } else {
                    "Текстовые"
                },
                Some(Kind::Text),
            ),
            ("type-canvas", "Холсты", Some(Kind::Canvas)),
            ("type-data", "Данные", Some(Kind::Data)),
            ("type-quick", "Быстрые", Some(Kind::Quick)),
        ] {
            types = types.child(
                button(id, f.options.kind == key, Change::Kind(key), pal, cx)
                    .px(px(if short { 5. } else { 8. }))
                    .child(crate::tr(name)),
            );
        }
        let folders = row().child(label("Папка / сетка", pal)).child(
            button(
                "scope",
                f.picker.is_some() || f.scope != Scope::All,
                Change::Pick,
                pal,
                cx,
            )
            .min_w_0()
            .flex_1()
            .border_1()
            .border_color(rgb(pal.line))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .child(scope_name(&f.scope, &f.label)),
            )
            .child(if f.picker.is_some() { "⌃" } else { "⌄" }),
        );
        let flags = row()
            .justify_between()
            .child(
                button("pinned", f.pinned, Change::Pinned, pal, cx)
                    .child(crate::tab_icon::pin(if f.pinned {
                        pal.outline[1]
                    } else {
                        pal.muted
                    }))
                    .child(crate::tr("Закреплённые")),
            )
            .child(
                button("case", f.options.case_sensitive, Change::Case, pal, cx).child(crate::tr(
                    if short {
                        "Aa  Регистр"
                    } else {
                        "Aa  Учитывать регистр"
                    },
                )),
            )
            .child(
                button("regex", f.options.regex, Change::Regex, pal, cx).child(crate::tr(
                    if short {
                        ".*  Рег. выражение"
                    } else {
                        ".*  Регулярное выражение"
                    },
                )),
            );
        panel
            .child(
                div()
                    .flex()
                    .flex_col()
                    .py_1()
                    .gap_1()
                    .border_y_1()
                    .border_color(rgb(pal.line))
                    .child(fields)
                    .child(types)
                    .child(folders)
                    .child(flags),
            )
            .into_any_element()
    }

    pub(super) fn scope_list(
        &self,
        pal: Palette,
        max_height: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let picker = self.search.filters.picker.as_ref()?;
        let count = picker.choices.len();
        let entity = cx.entity();
        let list = uniform_list("search-scopes", count, move |range, _, cx| {
            let v = entity.read(cx);
            let Some(picker) = &v.search.filters.picker else {
                return Vec::new();
            };
            range
                .filter_map(|i| {
                    let item = picker.choices.get(i)?;
                    let checked = item.scope == v.search.filters.scope;
                    let target = entity.clone();
                    let control =
                        div()
                            .id(("search-scope", i))
                            .relative()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .rounded_md()
                            .h(px(30.))
                            .w_full()
                            .text_size(px(12.))
                            .cursor_pointer()
                            .when(i == picker.cursor, |d| d.bg(rgb(pal.active)))
                            .when(i != picker.cursor, |d| {
                                d.hover(move |d| d.bg(rgb(pal.hover())))
                            })
                            .child(div().w(px(15.)).text_color(rgb(pal.muted)).child(
                                if item.grid {
                                    "▦"
                                } else if i > 1 {
                                    "↳"
                                } else {
                                    ""
                                },
                            ))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .child(scope_name(&item.scope, &item.label)),
                            )
                            .when(checked, |d| {
                                d.child(div().text_color(rgb(pal.outline[1])).child("✓"))
                            })
                            .on_click(move |_, w, cx| {
                                target.update(cx, |v, cx| v.filter_change(Change::Choose(i), w, cx))
                            });
                    #[cfg(feature = "screenshots")]
                    let control = watched(control, format!("scope-{i}"));
                    Some(control)
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&picker.scroll)
        .w_full()
        .h(px((count as f32 * 30.).min(240.).min(max_height)));
        Some(list.into_any_element())
    }

    pub(super) fn search_empty(
        &self,
        message: &'static str,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let f = &self.search.filters;
        let missing = self.search.error == Some(MISSING);
        let invalid = self.search.error.is_some() && !missing && f.options.regex;
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .w_full()
            .text_size(px(12.))
            .text_color(rgb(if self.search.error.is_some() {
                pal.outline[3]
            } else {
                pal.muted
            }))
            .child(crate::tr(message))
            .when(invalid, |d| {
                d.child(
                    button("literal", false, Change::Literal, pal, cx)
                        .text_color(rgb(pal.outline[1]))
                        .child(crate::tr("Искать буквально")),
                )
            })
            .when(missing, |d| {
                d.child(
                    button("all-folders", false, Change::AllFolders, pal, cx)
                        .text_color(rgb(pal.outline[1]))
                        .child(crate::tr("Искать во всём пространстве")),
                )
            })
            .into_any_element()
    }
}
