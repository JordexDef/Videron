//! Keyboard focus is separate from the open map. Browsing a long tab strip
//! must not navigate, change selection or push an edit into board history.
use super::*;
use crate::ink_text::CaptionInput;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Tab {
    Folder(usize),
    Note(SharedString),
}

pub(super) fn tab_action(
    handle: &Entity<MapView>,
    tab: &Tab,
    close: bool,
) -> impl FnMut(Option<&accesskit::ActionData>, &mut Window, &mut App) + use<> {
    let owner = handle.downgrade();
    let tab = tab.clone();
    move |_, w, cx| {
        let _ = owner.update(cx, |v, cx| {
            let Some(i) = v.explorer.tabs.iter().position(|t| t == &tab) else {
                return;
            };
            if close {
                v.close_tab_click(i, w, cx);
            } else {
                v.act(Action::Browse(Browse::OpenTab(i)), w, cx);
            }
        });
    }
}

struct Entry {
    slot: usize,
    title: String,
    path: String,
    key: String,
}

pub(super) struct Picker {
    pub input: Entity<CaptionInput>,
    _subscription: Subscription,
    entries: Vec<Entry>,
    query: String,
    pub matches: Vec<usize>,
    pub cursor: usize,
    pub scroll: UniformListScrollHandle,
}
impl Picker {
    fn filter(&mut self, query: String) {
        let query = query.trim().to_lowercase();
        if self.query == query {
            return;
        }
        self.matches = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, r)| query.split_whitespace().all(|word| r.key.contains(word)))
            .map(|(i, _)| i)
            .collect();
        self.query = query;
        self.seek(0);
    }
    fn seek(&mut self, i: usize) {
        self.cursor = i.min(self.matches.len().saturating_sub(1));
        if !self.matches.is_empty() {
            self.scroll
                .scroll_to_item(self.cursor, ScrollStrategy::Nearest);
        }
    }
    fn row(&self, i: usize) -> Option<&Entry> {
        self.entries.get(*self.matches.get(i)?)
    }
}

impl Explorer {
    pub fn reorder_tab(&mut self, from: usize, to: usize) {
        let id = self.tabs.remove(from);
        self.tabs.insert(to, id);
        let label = self.tab_names.remove(from);
        self.tab_names.insert(to, label);
        self.tab_scroll.scroll_to_item(to);
    }
}

impl MapView {
    pub(super) fn leave_tabs(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let previous = self.tab_return.take();
        self.restore_focus(previous, w, cx);
        cx.notify();
    }
    pub(super) fn focus_tab(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.explorer.tabs.get(i) {
            if !self.tab_focus.is_focused(w) {
                self.tab_return = w.focused(cx).map(|f| f.downgrade());
            }
            self.explorer.focused_tab = Some(tab.clone());
            self.explorer.tab_scroll.scroll_to_item(i);
            self.tab_focus.focus(w, cx);
        } else {
            self.focus.focus(w, cx);
        }
        cx.notify();
    }
    pub(super) fn open_tab_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let nav = &self.explorer;
        if nav.tabs.is_empty() {
            return;
        }
        let dark = self.dark(w);
        let input = cx.new(|cx| {
            let mut field = CaptionInput::single_line(String::new(), cx);
            field.dark = dark;
            field
        });
        let entries = nav
            .tabs
            .iter()
            .enumerate()
            .map(|(i, tab)| {
                let page = nav.page_of(tab).unwrap_or_default();
                let title = if self.tab_hidden(tab) {
                    crate::tr_owned("Зашифрованная заметка")
                } else {
                    nav.tab_names[i].clone()
                };
                let path = nav
                    .index
                    .path(page)
                    .into_iter()
                    .take_while(|&p| p != page || matches!(tab, Tab::Note(_)))
                    .map(|p| explorer::page_title(&self.maps, p))
                    .collect::<Vec<_>>()
                    .join(" / ");
                let key = format!("{title} {path}").to_lowercase();
                let path = if path.chars().count() > 47 {
                    let parent = path.rsplit(" / ").next().unwrap_or(&path);
                    format!("… / {parent}")
                } else {
                    path
                };
                Entry {
                    slot: i,
                    title,
                    path,
                    key,
                }
            })
            .collect();
        let scroll = UniformListScrollHandle::default();
        let cursor = nav
            .tabs
            .iter()
            .position(|p| self.tab_active(p))
            .unwrap_or(0);
        scroll.scroll_to_item(cursor, ScrollStrategy::Nearest);
        let subscription = cx.observe(&input, |v, _, cx| {
            if v.explorer.picker.is_some() {
                cx.notify();
            }
        });
        w.prevent_default();
        input.read(cx).focus_handle(cx).focus(w, cx);
        self.explorer.picker = Some(Picker {
            input,
            _subscription: subscription,
            entries,
            query: String::new(),
            matches: (0..nav.tabs.len()).collect(),
            cursor,
            scroll,
        });
    }

    fn dismiss_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.explorer.picker = None;
        self.focus.focus(w, cx);
        cx.notify();
    }
    // Key dispatch can follow text input before the observer is flushed.
    pub(super) fn sync_picker(&mut self, cx: &App) {
        if let Some(menu) = &mut self.explorer.picker {
            menu.filter(menu.input.read(cx).value());
        }
    }
    pub(super) fn tabs_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = k.key.as_str();
        let mods = k.modifiers;
        self.sync_picker(cx);
        if let Some(menu) = &mut self.explorer.picker {
            match key {
                "up" => menu.seek(menu.cursor.saturating_sub(1)),
                "down" => menu.seek(menu.cursor + 1),
                "pageup" => menu.seek(menu.cursor.saturating_sub(6)),
                "pagedown" => menu.seek(menu.cursor + 6),
                "escape" | "tab" => self.dismiss_picker(w, cx),
                "enter" => {
                    if let Some(page) = menu.row(menu.cursor).map(|row| row.slot) {
                        self.act(Action::Browse(Browse::OpenTab(page)), w, cx);
                    }
                }
                _ => return false,
            }
            cx.notify();
            return true;
        }
        let nav = &self.explorer;
        if mods.control
            || mods.platform
            || nav.tabs.is_empty()
            || nav.press.is_some()
            || nav.resizing.is_some()
            || self.scene().active()
            || self.draft.is_some()
            || self.drawing.active()
        {
            return false;
        }
        let focused = self.tab_focus.is_focused(w);
        if key == "tab" && !mods.alt {
            if focused {
                self.leave_tabs(w, cx);
            } else {
                let id =
                    self.active_index()
                        .unwrap_or(if mods.shift { nav.tabs.len() - 1 } else { 0 });
                self.focus_tab(id, w, cx);
            }
            return true;
        }
        if !focused || mods.shift {
            return false;
        }
        let Some(i) = nav
            .tabs
            .iter()
            .position(|id| Some(id) == nav.focused_tab.as_ref())
        else {
            return false;
        };
        let last = nav.tabs.len() - 1;
        if mods.alt && !matches!(key, "left" | "right") {
            return false;
        }
        match key {
            "left" | "right" | "home" | "end" => {
                let to = match key {
                    "left" => i.saturating_sub(1),
                    "right" => (i + 1).min(last),
                    "home" => 0,
                    _ => last,
                };
                if mods.alt {
                    self.explorer.reorder_tab(i, to);
                    cx.notify();
                } else {
                    self.focus_tab(to, w, cx);
                }
            }
            "delete" => {
                let closing_current = self.tab_active(&nav.tabs[i]);
                self.act(Action::Browse(Browse::CloseTab(i)), w, cx);
                let ids = &self.explorer.tabs;
                if !ids.is_empty() {
                    let next = if closing_current {
                        self.active_index().unwrap_or(0)
                    } else {
                        i.min(ids.len() - 1)
                    };
                    self.focus_tab(next, w, cx);
                }
            }
            "enter" | "space" => self.act(Action::Browse(Browse::OpenTab(i)), w, cx),
            "down" => self.act(Action::Browse(Browse::TabPicker), w, cx),
            "escape" => {
                self.leave_tabs(w, cx);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn tab_picker(
        &self,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let menu = self.explorer.picker.as_ref().unwrap();
        let count = menu.matches.len();
        let left = (f32::from(self.explorer.tab_scroll.bounds().right()) + 50. - 360.)
            .clamp(8., (viewport(w).x - 368.).max(8.));
        let height = (count as f32 * 46.)
            .clamp(46., 322.)
            .min((viewport(w).y - 65.).max(46.));
        let entity = cx.entity();
        let list = uniform_list("tab-list", count, move |range, _, cx| {
            let view = entity.read(cx);
            let Some(menu) = &view.explorer.picker else {
                return Vec::new();
            };
            range
                .filter_map(|i| {
                    let row = menu.row(i)?;
                    let id = row.slot;
                    let tab = view.explorer.tabs.get(id)?;
                    let current = view.tab_active(tab);
                    let selected = i == menu.cursor;
                    let hidden = view.tab_hidden(tab);
                    let name = if hidden {
                        crate::tr("Зашифрованная заметка")
                    } else {
                        SharedString::from(row.title.clone())
                    };
                    let target = entity.clone();
                    Some(
                        div()
                            .id(("tab-menu-item", id))
                            .role(accesskit::Role::ListBoxOption)
                            .aria_label(name.clone())
                            .aria_selected(selected)
                            .when(selected, |d| d.aria_active_descendant())
                            .on_a11y_action(
                                accesskit::Action::Click,
                                tab_action(&entity, tab, false),
                            )
                            .w_full()
                            .h(px(46.))
                            .px_2()
                            .rounded_md()
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .when(selected, |d| d.bg(rgb(pal.active)))
                            .when(!selected, |d| d.hover(move |d| d.bg(rgb(pal.hover()))))
                            .child(view.tab_icon(tab, current, pal))
                            .child(
                                div()
                                    .min_w_0()
                                    .max_w(px(280.))
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .truncate()
                                            .text_ellipsis_middle()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(crate::protected_title::decorative_label(
                                                ("tab-picker-mask", id),
                                                hidden,
                                                pal.text,
                                                || name,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_ellipsis_middle()
                                            .text_color(rgb(pal.muted))
                                            .text_size(px(11.))
                                            .child(row.path.clone()),
                                    ),
                            )
                            .when(current, |d| {
                                d.child(div().text_color(rgb(pal.highlight)).child("✓"))
                            })
                            .on_click(move |_, w, cx| {
                                target.update(cx, |v, cx| {
                                    v.act(Action::Browse(Browse::OpenTab(id)), w, cx)
                                })
                            }),
                    )
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&menu.scroll)
        .size_full();
        let popup = div()
            .absolute()
            .left(px(left))
            .top(px(HEADER - 4.))
            .w(px(360.))
            .flex()
            .flex_col()
            .p_2()
            .gap_1()
            .rounded_lg()
            .shadow_lg()
            .border_1()
            .border_color(rgb(pal.line))
            .bg(rgb(pal.panel))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .justify_between()
                    .px_1()
                    .py_1()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::tr("Открытые вкладки")),
                    )
                    .child(div().text_color(rgb(pal.muted)).child(crate::tr_format(
                        "{count} из {total}",
                        &[
                            ("count", &count.to_string()),
                            ("total", &menu.entries.len().to_string()),
                        ],
                    ))),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .rounded_md()
                    .bg(rgb(pal.bg))
                    .border_1()
                    .border_color(rgb(pal.highlight))
                    .px_2()
                    .py_1()
                    .child(div().text_color(rgb(pal.muted)).child("⌕"))
                    .child(div().relative().child(menu.input.clone()).when(
                        menu.input.read(cx).value().is_empty(),
                        |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .top(px(5.))
                                    .left_1()
                                    .text_color(rgb(pal.muted))
                                    .child(crate::tr("Поиск по названию или пути")),
                            )
                        },
                    )),
            )
            .child(
                div()
                    .id("picker-options")
                    .role(accesskit::Role::ListBox)
                    .aria_label(crate::tr("Открытые вкладки"))
                    .h(px(height))
                    .when(count > 0, |d| d.child(list))
                    .when(count == 0, |d| {
                        d.flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(pal.muted))
                            .child(crate::tr("Вкладок не найдено"))
                    }),
            );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| v.dismiss_picker(w, cx)),
            )
            .child(popup)
            .into_any_element()
    }
}
