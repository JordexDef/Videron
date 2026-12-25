//! Destination search is shared by the map, the tree and the list.
//! Preserve the initiating selection when the popup is dismissed.
use super::*;
use crate::{
    library_sidebar::{Icon, icon},
    library_tools::Hint,
    session_panel::control,
};

use crate::ink_text::CaptionInput;
use std::collections::HashSet;
mod destinations;
use destinations::Destination;

const PAGE: usize = 48;

pub(super) enum FileTo {
    Existing(usize, Option<u64>),
    Create(String),
}

#[derive(Default)]
pub(super) struct FolderPicker {
    rows: Vec<Destination>,
    matches: Vec<usize>,
    shown: usize,
    cursor: Option<usize>,
    scroll: UniformListScrollHandle,
    pub(super) input: Option<Entity<CaptionInput>>,
    _watch: Option<Subscription>,
    query: String,
    naming: bool,
    create_in: Option<usize>,
    source: usize,
    revision: u64,
    selected: (Vec<String>, Vec<usize>),
    map: bool,
}

fn surface(pal: Palette) -> Div {
    div()
        .occlude()
        .flex()
        .p_1()
        .gap_1()
        .rounded_lg()
        .shadow_md()
        .bg(rgb(pal.panel))
        .border_1()
        .border_color(rgb(pal.line))
        .text_size(px(13.))
        .text_color(rgb(pal.text))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
}

impl MapView {
    pub(super) fn selected_map_ids(&self) -> Vec<String> {
        self.scene()
            .nodes
            .iter()
            .filter(|n| n.selected)
            .map(|n| n.id.clone())
            .collect()
    }

    pub(super) fn destinations(&self) -> Option<&FolderPicker> {
        let sel = &self.explorer.selection;
        sel.choosing.then_some(&sel.picker)
    }

    fn close_destinations(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.explorer.selection.choosing = false;
        self.explorer.selection.picker = Default::default();
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn toggle_batch_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.explorer.selection.choosing {
            self.close_destinations(w, cx);
            return;
        }
        if self.idx < FOLDERS
            || self.io.blocked()
            || session::pending(cx)
            || self.shielded()
            || self.archive.version.is_some()
            || self.preview.is_some()
            || self.editors.current.is_some()
        {
            return;
        }
        self.finish_board();
        self.notice = None;
        let selection = &self.explorer.selection;
        let map = selection.is_empty();
        let selected = if map {
            if self.scene().count() == 0 || !self.maps[self.idx].selected_ink.is_empty() {
                return;
            }
            (self.selected_map_ids(), vec![])
        } else {
            selection.ordered()
        };
        let input = cx.new(|cx| {
            CaptionInput::single_line(String::new(), cx)
                .limit(80)
                .list_navigation()
                .placeholder("Поиск по названию или пути")
        });
        let watch = cx.observe(&input, |v, field, cx| {
            let query = field.read(cx).as_str().trim();
            let sel = &mut v.explorer.selection;
            if sel.choosing && sel.picker.query != query {
                sel.picker.query = query.to_string();
                sel.picker.filter();
                cx.notify();
            }
        });
        let mut picker = FolderPicker {
            source: self.idx - FOLDERS,
            revision: self.board.revision(),
            input: Some(input.clone()),
            _watch: Some(watch),
            selected,
            map,
            ..Default::default()
        };
        picker.collect(self);
        picker.filter();
        self.explorer.selection.picker = picker;
        self.explorer.selection.choosing = true;
        self.clear_hover(cx);
        input.focus_handle(cx).focus(w, cx);
        cx.notify();
    }

    pub(super) fn file_map_selection(
        &mut self,
        destination: FileTo,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.io.blocked()
            || self.shielded()
            || session::pending(cx)
            || self.idx < FOLDERS
            || self.archive.version.is_some()
            || self.preview.is_some()
            || self.editors.current.is_some()
        {
            return;
        }
        let map = self.explorer.selection.is_empty();
        let target = match destination {
            FileTo::Existing(page, grid) if !map => {
                self.file_selection(page, grid, w, cx);
                return;
            }
            FileTo::Existing(page, grid) => Some((page, grid)),
            FileTo::Create(title) => {
                self.append_folder_slot(title);
                None
            }
        };
        let ids = if map {
            self.selected_map_ids()
        } else {
            self.explorer.selection.ordered().0
        };
        let page = self.idx - FOLDERS;
        let stay = self.show_tiles() && !self.explorer.selection.tree_active();
        let maps = &mut self.maps[FOLDERS..];
        let result = if map {
            self.board.move_map_notes(maps, page, &ids, target)
        } else {
            self.board.new_folder_batch(maps, page, &ids, stay)
        };
        if result.is_err() && target.is_none() {
            self.maps.pop();
            self.seen.pop();
        }
        if result.is_ok() {
            self.explorer.selection = Default::default();
        }
        self.result(result, w, true);
        if result.is_ok() {
            self.after_membership_change();
            self.notice = Some("Выделение перемещено");
            self.sync_autosave(w, cx);
        }
        cx.notify();
    }

    fn choose_destination(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = self.destinations() else {
            return;
        };
        if !picker.enabled(i) {
            return;
        }
        let sel = &self.explorer.selection;
        let valid = self.idx == FOLDERS + picker.source
            && self.board.revision() == picker.revision
            && if picker.map {
                sel.is_empty()
                    && picker.selected.0 == self.selected_map_ids()
                    && self.maps[self.idx].selected_ink.is_empty()
            } else {
                picker.selected == sel.ordered()
            };
        if !valid {
            self.close_destinations(w, cx);
            self.notice = Some("Расположение изменилось. Повторите выбор");
            return;
        }
        if picker.more() && i == picker.shown {
            let picker = &mut self.explorer.selection.picker;
            picker.shown = (picker.shown + PAGE).min(picker.matches.len());
            picker.cursor = (i..picker.len()).find(|&j| picker.enabled(j));
            picker
                .scroll
                .scroll_to_item(picker.cursor.unwrap_or(i), ScrollStrategy::Nearest);
            if picker.cursor.is_some() {
                self.focus.focus(w, cx);
            }
            cx.notify();
            return;
        }
        let destination = if i < picker.shown {
            let row = &picker.rows[picker.matches[i]];
            FileTo::Existing(row.page, row.grid)
        } else {
            if picker.query.is_empty() {
                let picker = &mut self.explorer.selection.picker;
                picker.naming = true;
                picker.filter();
                picker.input.as_ref().unwrap().focus_handle(cx).focus(w, cx);
                cx.notify();
                return;
            }
            let Ok(title) = board::folder_name(&picker.query) else {
                return;
            };
            FileTo::Create(title)
        };
        self.close_destinations(w, cx);
        self.file_map_selection(destination, w, cx);
    }

    pub(super) fn batch_picker_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(picker) = self.destinations() else {
            return false;
        };
        let input = picker.input.as_ref().unwrap();
        if input.read(cx).composing() {
            return false;
        }
        let field = input.focus_handle(cx);
        let cursor = if field.is_focused(w) {
            None
        } else {
            picker.cursor
        };
        match shortcuts::physical(key) {
            "escape" => self.close_destinations(w, cx),
            "m" if shortcuts::command(key) => self.close_destinations(w, cx),
            "enter" => {
                if let Some(i) = cursor.or_else(|| picker.default_action()) {
                    self.choose_destination(i, w, cx);
                }
            }
            "up" | "down" | "home" | "end" | "tab" => {
                let next = picker.navigate(cursor, &key.key, key.modifiers.shift);
                if let Some(i) = next {
                    self.focus.focus(w, cx);
                    picker.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
                } else {
                    field.focus(w, cx);
                }
                self.explorer.selection.picker.cursor = next;
                cx.notify();
            }
            _ => return false,
        }
        w.prevent_default();
        cx.stop_propagation();
        true
    }

    pub(super) fn batch_bar(&self, w: &Window, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let selection = &self.explorer.selection;
        let count = selection.notes.len() + selection.folders.len();
        let size = self.map_size(w);
        let bottom = if self.library.profile.is_none() {
            FOOTER + 16.
        } else if !self.listing() && size.x < 820. {
            72.
        } else {
            20.
        };
        let mut bar = surface(pal)
            .items_center()
            .max_w(px(size.x - 24.))
            .child(
                div()
                    .px_2()
                    .text_color(rgb(pal.muted))
                    .child(crate::tr_format(
                        "Выбрано  {count}",
                        &[("count", &count.to_string())],
                    )),
            )
            .child(div().w(px(1.)).h(px(16.)).bg(rgb(pal.line)));
        if let Some(page) = self.explorer.destination() {
            bar = bar.child(
                div()
                    .px_2()
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap_2()
                    .child("→")
                    .child(icon(Icon::Folder, 16., pal.muted))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_ellipsis_middle()
                            .child(explorer::page_title(&self.maps, page)),
                    ),
            );
        } else {
            bar = bar
                .child(
                    control("batch-move", pal, selection.choosing)
                        .child(icon(Icon::Folder, 16., pal.text))
                        .child(crate::tr("Переместить…"))
                        .on_click(cx.listener(|v, _, w, cx| v.toggle_batch_picker(w, cx))),
                )
                .when(self.io.store.is_some(), |d| {
                    d.child(
                        control("batch-delete", pal, false)
                            .child(crate::tr(if selection.notes.is_empty() {
                                if count == 1 {
                                    "Убрать папку"
                                } else {
                                    "Убрать папки"
                                }
                            } else {
                                "Удалить…"
                            }))
                            .on_click(cx.listener(|v, _, w, cx| {
                                v.explorer.selection.choosing = false;
                                v.act(Action::DeleteNotes, w, cx)
                            })),
                    )
                })
                .child(
                    control("batch-clear", pal, false)
                        .w(px(28.))
                        .text_size(px(16.))
                        .text_color(rgb(pal.muted))
                        .child("×")
                        .tooltip(move |_, cx| {
                            cx.new(move |_| Hint("Снять выделение · Esc", pal)).into()
                        })
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.clear_selection();
                            v.focus.focus(w, cx);
                            cx.notify();
                        })),
                );
        }
        div()
            .absolute()
            .left(px(self.sidebar(w)))
            .right_0()
            .bottom(px(bottom))
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(bar)
            .into_any_element()
    }
}
