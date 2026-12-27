use super::*;
use crate::{
    library_tools::{Icon, icon},
    row_selection::selectable,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cmd {
    Open,
    Create,
    Grid,
    Template(usize),
    Look,
    Rename,
    Style,
    Link,
    Stage,
    Pin(bool),
    Release,
    Move,
    Root,
    Protect,
    Lock,
    Metric,
    Copy,
    #[cfg(windows)]
    CopyUri,
    Paste,
    CopyForAi,
    Extensions,
    Quick,
    Group,
    Separate,
    Delete,
}

const ROW_HEIGHT: f32 = 31.;
pub(crate) struct Menu {
    row: Row,
    tree: bool,
    at: Pos,
    choices: Vec<(Cmd, &'static str)>,
    cursor: Option<usize>,
    scroll: ScrollHandle,
    count: usize,
    destination: Option<creation::Destination>,
    map_notes: Option<(u64, Vec<String>)>,
}

impl Menu {
    pub(crate) fn slot(&self, grid: u64) -> Option<usize> {
        self.destination.as_ref()?.slot(grid)
    }

    pub(crate) fn creation(page: usize, destination: creation::Destination, at: Pos) -> Self {
        Self {
            row: videron_map::directory::Row {
                page,
                depth: 0,
                note: None,
            }
            .into(),
            tree: false,
            at,
            choices: library_tools::NOTE_TYPES
                .iter()
                .enumerate()
                .map(|(i, (_, title, ..))| (Cmd::Template(i), *title))
                .collect(),
            cursor: None,
            scroll: ScrollHandle::new(),
            count: 1,
            destination: Some(destination),
            map_notes: None,
        }
    }

    pub(crate) fn allow_paste(&mut self) {
        if self.destination.as_ref().is_some_and(|d| !d.is_slot()) {
            self.choices.push((Cmd::Paste, "Вставить заметки"));
        }
    }

    // Keep the quick single-click seat picker and its keyboard order unchanged.
    pub(crate) fn grid_command(&mut self) {
        if let Some(dest) = &self.destination {
            if dest.is_map_point() {
                self.choices.push((Cmd::Grid, "Создать сетку…"));
            } else if dest.is_slot() {
                self.choices.push((Cmd::Grid, "Изменить размер сетки…"));
            }
        }
    }

    pub(crate) fn panel(&self, w: &Window, pal: Palette, cx: &mut Context<MapView>) -> AnyElement {
        let size = viewport(w);
        let width = (size.x - 16.).min(236.);
        let header = if self.count > 1 || self.destination.is_some() {
            28.
        } else {
            0.
        };
        let height =
            (ROW_HEIGHT * self.choices.len() as f32).min((size.y - header - 30.).max(ROW_HEIGHT));
        let x = if self.destination.is_none() {
            self.at.x - 8.
        } else if self.at.x + width + 24. <= size.x {
            self.at.x + 16.
        } else {
            self.at.x - width - 16.
        };
        let left = x.clamp(8., (size.x - width - 8.).max(8.));
        let top = (self.at.y + if self.destination.is_some() { -18. } else { 4. })
            .min(size.y - header - height - 18.)
            .max(8.);
        let rows = self
            .choices
            .iter()
            .enumerate()
            .map(|(i, &(command, title))| {
                let danger = command == Cmd::Delete;
                let color = if danger {
                    if pal.bg == DARK.bg {
                        0xffaca4
                    } else {
                        0xac2d24
                    }
                } else {
                    pal.text
                };
                let glyph = match command {
                    Cmd::Pin(_) => tab_icon::pin(pal.muted),
                    Cmd::Lock | Cmd::Protect => {
                        tab_icon::icon("lucide/shield-check", pal.muted, 16.).into_any_element()
                    }
                    Cmd::Metric => tab_icon::icon("lucide/chart-no-axes-combined", pal.muted, 16.),
                    Cmd::CopyForAi => tab_icon::icon("lucide/sparkles", pal.muted, 16.),
                    Cmd::Move | Cmd::Root => {
                        library_sidebar::icon(library_sidebar::Icon::Folder, 16., pal.muted)
                            .into_any_element()
                    }
                    _ => icon(
                        match command {
                            Cmd::Copy | Cmd::Paste => Icon::Copy,
                            #[cfg(windows)]
                            Cmd::CopyUri => Icon::Link,
                            Cmd::Open => Icon::Run,
                            Cmd::Create | Cmd::Quick => Icon::Plus,
                            Cmd::Grid | Cmd::Extensions => Icon::Grid,
                            Cmd::Template(index) => library_tools::NOTE_TYPES[index].2,
                            Cmd::Look | Cmd::Group | Cmd::Separate => Icon::Fit,
                            Cmd::Link => Icon::Link,
                            Cmd::Rename => Icon::Pen,
                            Cmd::Style => Icon::Sliders,
                            Cmd::Stage => Icon::Stages,
                            Cmd::Release => Icon::Grid,
                            _ => Icon::Trash,
                        },
                        if danger { color } else { pal.muted },
                    )
                    .into_any_element(),
                };
                let button = div()
                    .id(("row-cmd", i))
                    .relative()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .h(px(ROW_HEIGHT))
                    .px_2()
                    .gap_2()
                    .text_size(px(13.))
                    .text_color(rgb(color))
                    .rounded_md()
                    .cursor_pointer()
                    .when(self.cursor == Some(i), |d| d.bg(rgb(pal.active)))
                    .hover(move |d| d.bg(rgb(pal.active)))
                    .child(
                        div()
                            .w(px(17.))
                            .flex_shrink_0()
                            .flex()
                            .justify_center()
                            .child(glyph),
                    )
                    .child(div().min_w_0().truncate().child(tr(title)))
                    .on_click(cx.listener(move |v, _, w, cx| v.run_row_command(i, w, cx)));
                #[cfg(feature = "screenshots")]
                let button = library_checks::watch_filter(button, title);
                button
            });
        let panel = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .bg(rgb(pal.panel))
            .border_1()
            .border_color(rgb(pal.line))
            .rounded_lg()
            .shadow_md()
            .p(px(4.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .when(header > 0., |d| {
                d.child(
                    div()
                        .px_2()
                        .h(px(header))
                        .flex()
                        .items_center()
                        .text_color(rgb(pal.muted))
                        .text_size(px(12.))
                        .child(
                            div().min_w_0().truncate().child(
                                self.destination
                                    .as_ref()
                                    .map(|dest| dest.label.clone())
                                    .unwrap_or_else(|| {
                                        tr_format(
                                            "Выбрано · {count}",
                                            &[("count", &self.count.to_string())],
                                        )
                                    }),
                            ),
                        ),
                )
            })
            .child(
                div()
                    .id("row-menu-body")
                    .h(px(height))
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, e: &MouseDownEvent, w, cx| {
                    if e.click_count == 2
                        && v.explorer.row_menu.as_ref().is_some_and(|m| {
                            m.destination.as_ref().is_some_and(|d| d.is_slot())
                                && (pos(e.position) - m.at).norm2() <= 16.
                        })
                    {
                        v.select_first_note_type(w, cx);
                    } else {
                        v.explorer.row_menu = None;
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|v, _, _, cx| {
                    v.explorer.row_menu = None;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(panel)
            .into_any_element()
    }
}

impl MapView {
    pub(crate) fn open_row_menu(
        &mut self,
        row: Row,
        tree: bool,
        at: Pos,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.idx < FOLDERS
            || !selectable(row)
            || !self.explorer.index.contains(row.page)
            || self.io.blocked()
            || self.shielded()
            || session::pending(cx)
            || self.access.menu
            || self.archive.open
            || self.archive.version.is_some()
            || self.explorer.naming.is_some()
            || self.explorer.routes.open()
            || self.drawing.editing()
            || self.explorer.transfer.active()
            || self.explorer.look.open()
        {
            return;
        }
        self.cancel_drag();
        self.finish_board();
        self.tools = None;
        self.assignment = None;
        self.explorer.selection.choosing = false;
        self.space = false;
        let editing = self.preview.is_some() || self.editors.current.is_some();
        let on_map = !tree
            && !editing
            && !self.listing()
            && !self.show_tiles()
            && row.page + FOLDERS == self.idx
            && row.note.is_some();
        if on_map && let Some(i) = row.note {
            self.selected_grid = None;
            self.connect = None;
            if !self.scene().nodes.get(i).is_some_and(|node| node.selected) {
                self.clear_selection();
                let map = &mut self.maps[self.idx];
                map.scene.select_all(false);
                map.selected_ink.clear();
                let Some(node) = map.scene.nodes.get_mut(i) else {
                    return;
                };
                node.selected = true;
                board::expand_selection(map);
            }
        }
        let maps = &self.maps[FOLDERS..];
        let selected = &self.explorer.selection;
        let map_notes = (on_map && selected.is_empty())
            .then(|| (self.board.revision(), self.selected_map_ids()));
        let count = if let Some((_, ids)) = &map_notes {
            ids.len() + maps[row.page].selected_ink.len()
        } else if !editing && selected.contains(row, maps) {
            selected.notes.len() + selected.folders.len()
        } else {
            1
        };
        let batch = count > 1;
        let mut choices = Vec::new();
        let map = &maps[row.page];
        if !batch {
            choices.push((Cmd::Open, "Открыть"));
            if let Some(i) = row.note {
                if !editing && self.can_connect() {
                    choices.push((Cmd::Look, "Быстрый просмотр"));
                }
                choices.push((Cmd::Style, "Внешний вид"));
                if !editing && self.can_connect() {
                    choices.push((Cmd::Link, "Связать"));
                }
                #[cfg(windows)]
                if self.can_connect()
                    && let Some(store) = &self.io.store
                    && let Some(node) = map.scene.nodes.get(i)
                    && crate::client_launch::note_uri::valid(&node.id)
                    && store.public_note(&node.id).is_some()
                {
                    choices.push((Cmd::CopyUri, "Копировать ссылку на заметку"));
                }
                if on_map && let Some(store) = &self.io.store {
                    let id = &map.scene.nodes[i].id;
                    if !store.protected(id) {
                        choices.push((Cmd::Protect, "Защитить заметку"));
                        if self.can_connect() {
                            choices.push((Cmd::Metric, "График"));
                            choices.push((Cmd::CopyForAi, "Копировать для ИИ"));
                            if let Some(record) = store.public_note(id) {
                                if record["type"] == "quick" {
                                    choices.push((Cmd::Quick, "Добавить запись"));
                                } else {
                                    choices.push((Cmd::Extensions, "Расширения"));
                                }
                            }
                        }
                    } else if self.access.leases.contains_key(id)
                        || self.io.private.as_ref().is_some_and(|n| n.id() == id)
                    {
                        choices.push((Cmd::Lock, "Заблокировать"));
                    }
                }
            } else {
                if self.can_offer_note() {
                    choices.push((Cmd::Create, "Создать в папке"));
                    if !editing && self.access.copied_notes.is_some() {
                        choices.push((Cmd::Paste, "Вставить заметки"));
                    }
                }
                if !editing {
                    choices.push((Cmd::Rename, "Переименовать"));
                }
            }
        }
        if map_notes.is_some() && !map.selected_ink.is_empty() {
            if map
                .frames
                .iter()
                .any(|f| f.ink.iter().any(|id| map.selected_ink.contains(id)))
            {
                choices.push((Cmd::Separate, "Разгруппировать"));
            } else {
                choices.push((Cmd::Group, "Сгруппировать"));
            }
        } else if !editing {
            let folders = if batch {
                selected.folders.len()
            } else {
                usize::from(row.is_folder())
            };
            if folders == 0 {
                if self.can_offer_note() {
                    choices.push((
                        Cmd::Copy,
                        if batch {
                            "Копировать заметки"
                        } else {
                            "Копировать заметку"
                        },
                    ));
                }
                let mut free = false;
                let mut pinned = false;
                let mut seated = false;
                let mut inspect = |map: &FolderMap, n: &videron_map::Node| {
                    if map.scene.seated(n) {
                        seated = true;
                    } else if n.pinned {
                        pinned = true;
                    } else {
                        free = true;
                    }
                };
                if map_notes.is_some() {
                    for node in map.scene.nodes.iter().filter(|n| n.selected) {
                        inspect(map, node);
                    }
                } else if batch {
                    for (_, map) in maps
                        .iter()
                        .enumerate()
                        .filter(|(p, _)| self.explorer.index.contains(*p))
                    {
                        for n in &map.scene.nodes {
                            if selected.notes.contains(&n.id) {
                                inspect(map, n);
                            }
                        }
                    }
                } else if let Some(i) = row.note {
                    inspect(map, &map.scene.nodes[i]);
                }
                if free {
                    choices.push((Cmd::Pin(true), "Закрепить"));
                }
                if pinned {
                    choices.push((Cmd::Pin(false), "Открепить"));
                }
                if seated {
                    choices.push((Cmd::Release, "Извлечь из сетки"));
                }
                if (!batch || map_notes.is_some() || selected.stage_source == Some(row.page))
                    && map.grids.iter().any(|g| g.is_track())
                    && map_notes
                        .as_ref()
                        .is_none_or(|(_, ids)| !self.grouped_notes(row.page, ids))
                {
                    choices.push((Cmd::Stage, "Выбрать этап"));
                }
            }
            if on_map || !maps[0].markers.is_empty() {
                choices.push((
                    Cmd::Move,
                    if on_map {
                        "В папку…"
                    } else {
                        "Переместить…"
                    },
                ));
                if row.note.is_some()
                    && ((!batch && row.page > 0)
                        || on_map
                            && folders == 0
                            && (row.page > 0 || !selected.is_empty() && self.valid_batch_target(0)))
                {
                    choices.push((Cmd::Root, "На основную карту"));
                }
            }
            if self.io.store.is_some() {
                choices.push((
                    Cmd::Delete,
                    if map_notes.is_some() {
                        if batch {
                            "Удалить заметки…"
                        } else {
                            "Удалить заметку…"
                        }
                    } else if folders == count {
                        if folders == 1 {
                            "Убрать папку…"
                        } else {
                            "Убрать папки…"
                        }
                    } else {
                        "Удалить…"
                    },
                ));
            }
        }
        self.explorer.row_menu = Some(Menu {
            row,
            tree,
            at,
            choices,
            count,
            destination: None,
            map_notes,
            cursor: None,
            scroll: ScrollHandle::new(),
        });
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(crate) fn select_first_note_type(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .explorer
            .row_menu
            .as_ref()
            .is_some_and(|m| m.destination.is_some())
        {
            self.run_row_command(0, w, cx);
        }
    }

    fn run_row_command(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.explorer.row_menu.take() else {
            return;
        };
        let Some(&(cmd, _)) = menu.choices.get(i) else {
            return;
        };
        if self.io.blocked()
            || self.shielded()
            || session::pending(cx)
            || self.archive.version.is_some()
        {
            return;
        }
        let row = menu.row;
        let tree = menu.tree;
        let page = row.page;
        let note = row.note.unwrap_or_default();
        let selection = &self.explorer.selection;
        if let Some((revision, ids)) = &menu.map_notes {
            if page + FOLDERS != self.idx
                || *revision != self.board.revision()
                || !selection.is_empty()
                || &self.selected_map_ids() != ids
                || self.maps[self.idx].selected_ink.len() + ids.len() != menu.count
                || !self
                    .scene()
                    .nodes
                    .get(note)
                    .is_some_and(|node| node.selected)
            {
                cx.notify();
                return;
            }
        } else if menu.count > 1
            && (selection.notes.len() + selection.folders.len() != menu.count
                || !selection.contains(row, &self.maps[FOLDERS..]))
        {
            return;
        }
        if matches!(
            cmd,
            Cmd::Move | Cmd::Root | Cmd::Pin(_) | Cmd::Release | Cmd::Delete | Cmd::Stage
        ) {
            if self.preview.is_some() || self.editors.current.is_some() {
                return;
            }
            if menu.count == 1 && menu.map_notes.is_none() {
                self.choose_row(row, tree, false, false);
            }
        }
        match cmd {
            Cmd::Copy => {
                self.copy_command("c", menu.map_notes.is_none().then_some(row), None, w, cx)
            }
            Cmd::Paste => self.copy_command(
                "v",
                Some(row),
                menu.destination.and_then(|d| d.point),
                w,
                cx,
            ),
            Cmd::Open => self.open_directory_row(row, tree, w, cx),
            #[cfg(windows)]
            Cmd::CopyUri => {
                let id = self.maps[FOLDERS + page].scene.nodes[note].id.clone();
                self.copy_note_uri(&id, cx);
            }
            Cmd::Create => self.folder_creation(page, menu.at, w, cx),
            Cmd::Grid => {
                if let Some(dest) = menu.destination {
                    let edit = if dest.is_slot() {
                        Edit::ResizeGrid
                    } else {
                        Edit::NewGrid
                    };
                    self.add_at_destination(page, dest, Action::Edit(edit), w, cx);
                }
            }
            Cmd::Template(index) => {
                if let Some(dest) = menu.destination {
                    self.add_at_destination(page, dest, library_tools::NOTE_TYPES[index].3, w, cx);
                }
            }
            Cmd::Look if menu.map_notes.is_some() => self.look_map_note(note, cx),
            Cmd::Look => self.look_row(row, tree, cx),
            Cmd::Group => self.act(Action::Edit(Edit::Group), w, cx),
            Cmd::Separate => self.act(Action::Edit(Edit::Separate), w, cx),
            Cmd::Metric => self.open_metric(map_metrics_ui::Target::Note(self.idx, note), w, cx),
            Cmd::CopyForAi | Cmd::Quick | Cmd::Extensions => {
                let id = self.maps[FOLDERS + page].scene.nodes[note].id.clone();
                match cmd {
                    Cmd::CopyForAi => self.copy_for_ai(&id, false, cx),
                    Cmd::Quick => self.start_quick(id, w, cx),
                    _ => self.catalog_action(
                        library_ui::Command::Extension(extension_ui::Action::Open(Some(id))),
                        w,
                        cx,
                    ),
                }
            }
            Cmd::Protect => {
                self.act(Action::Browse(Browse::Note(page, note)), w, cx);
                if self.idx == FOLDERS + page && self.preview == Some(note) {
                    self.act(Action::ProtectNote, w, cx);
                }
            }
            Cmd::Lock => {
                let id = self.maps[FOLDERS + page].scene.nodes[note].id.clone();
                self.lock_map_note(&id, cx);
            }
            Cmd::Style => self.open_style(page, note, w, cx),
            Cmd::Link => self.link_picker(
                self.maps[FOLDERS + page].scene.nodes[note].id.clone(),
                w,
                cx,
            ),
            Cmd::Rename => self.begin_name(Some(page), w, cx),
            Cmd::Stage => self.open_assignment(page, note, menu.at, w, cx),
            Cmd::Move => self.toggle_batch_picker(w, cx),
            Cmd::Root if menu.map_notes.is_some() => {
                self.file_map_selection(batch_bar::FileTo::Existing(0, None), w, cx)
            }
            Cmd::Root => self.move_selection(0, w, cx),
            Cmd::Delete => self.act(Action::DeleteNotes, w, cx),
            Cmd::Pin(_) | Cmd::Release => {
                let ids = menu
                    .map_notes
                    .map_or_else(|| self.explorer.selection.ordered().0, |(_, ids)| ids);
                self.apply_pins(
                    &ids,
                    if let Cmd::Pin(value) = cmd {
                        Some(value)
                    } else {
                        None
                    },
                    w,
                    cx,
                );
            }
        }
        cx.notify();
    }

    pub(crate) fn pin_selected_rows(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let selection = &self.explorer.selection;
        if !selection.folders.is_empty()
            || selection.notes.is_empty()
            || self.preview.is_some()
            || self.shielded()
            || self.io.blocked()
            || session::pending(cx)
            || self.archive.version.is_some()
        {
            return;
        }
        let mut ids = Vec::with_capacity(selection.notes.len());
        let mut pin = false;
        for map in &self.maps[FOLDERS..] {
            for n in &map.scene.nodes {
                if selection.notes.contains(&n.id) && !map.scene.seated(n) {
                    ids.push(n.id.clone());
                    pin |= !n.pinned;
                }
            }
        }
        // A seat can only be removed by its explicit command.
        if !ids.is_empty() {
            self.apply_pins(&ids, Some(pin), w, cx);
        }
    }

    pub(crate) fn apply_pins(
        &mut self,
        ids: &[String],
        value: Option<bool>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_board();
        let maps = &mut self.maps[FOLDERS..];
        let page = self.idx - FOLDERS;
        let result = match value {
            Some(pin) => self.board.set_pins(maps, page, ids, pin),
            None => self.board.take_out_of_grid(maps, page, ids),
        };
        match result {
            Ok(true) => {
                self.clear_selection();
                self.selected_grid = None;
                self.sync_explorer(false);
                self.sync_tiles();
                self.last_frame = None;
                self.notice = Some(match value {
                    Some(true) => "Закреплено",
                    Some(false) => "Откреплено",
                    None => "Извлечено из сетки",
                });
                self.sync_autosave(w, cx);
            }
            Ok(false) => {}
            Err(reason) => self.notice = Some(reason),
        }
        cx.notify();
    }

    pub(crate) fn row_menu_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        if let Some(menu) = self.explorer.row_menu.as_mut() {
            let len = menu.choices.len();
            if shortcuts::command(k)
                && !k.modifiers.shift
                && !e.is_held
                && let Some(i) = menu.choices.iter().position(|(command, _)| {
                    matches!(
                        (shortcuts::physical(k), command),
                        ("c", Cmd::Copy) | ("v", Cmd::Paste)
                    )
                })
            {
                self.run_row_command(i, w, cx);
                return true;
            }
            match k.key.as_str() {
                "escape" => self.explorer.row_menu = None,
                "enter" if !e.is_held => {
                    let i = menu.cursor.unwrap_or(0);
                    self.run_row_command(i, w, cx);
                }
                "down" | "up" | "home" | "end" => {
                    let i = match k.key.as_str() {
                        "down" => menu.cursor.map_or(0, |i| (i + 1) % len),
                        "up" => menu.cursor.map_or(len - 1, |i| (i + len - 1) % len),
                        "home" => 0,
                        _ => len - 1,
                    };
                    menu.cursor = Some(i);
                    menu.scroll.scroll_to_item(i);
                }
                _ => {}
            }
            cx.notify();
            return true;
        }
        if k.key != "f10"
            || self.explorer.divider_focused()
            || !k.modifiers.shift
            || shortcuts::command(k)
            || k.modifiers.alt
            || self.explorer.picker.is_some()
            || self.explorer.selection.choosing
            || self.explorer.look.open()
            || self.quick.showing()
            || self.metrics.open()
        {
            return false;
        }
        let nav = &self.explorer;
        let tree = nav.tree_cursor.is_some() || nav.selection.tree_active();
        if !tree && (!self.listing() || self.preview.is_some()) {
            return false;
        }
        let (rows, scroll, height) = if tree {
            (&nav.rows, &nav.scroll, crate::explorer::TREE_ROW)
        } else {
            (&nav.entries, &nav.list_scroll, crate::explorer::LIST_ROW)
        };
        let cursor = nav
            .tree_cursor
            .as_ref()
            .map(|c| c.index)
            .or_else(|| nav.selection.tile_cursor(rows, &self.maps[FOLDERS..]));
        let Some(i) = cursor else {
            return false;
        };
        let Some(&row) = rows.get(i) else {
            return false;
        };
        let at = {
            let state = scroll.0.borrow();
            let bounds = state.base_handle.bounds();
            p(
                f32::from(bounds.left()) + 80.,
                f32::from(bounds.top() + state.base_handle.offset().y) + height * (i as f32 + 0.5),
            )
        };
        self.open_row_menu(row, tree, at, w, cx);
        if let Some(menu) = self.explorer.row_menu.as_mut() {
            menu.cursor = Some(0);
        }
        true
    }
}
