//! A folder can show the same notes as a free map or as a virtual grid.
//! Rows point to live map objects. No tile positions are ever serialised.
use super::*;
use crate::library_tools::{Icon, ToolsMenu, icon};
use std::collections::HashMap;
use videron_map::{directory::Item, folder_tiles, storage::FolderView};
mod cover;
mod toolbar;
#[cfg(feature = "screenshots")]
pub(crate) use cover::TRACE;

#[derive(Default)]
pub(super) struct Tiles {
    choices: Option<HashMap<String, FolderView>>,
    page: Option<usize>,
    stamp: Option<(usize, u64)>,
    pub view: Option<FolderView>,
    scroll: UniformListScrollHandle,
    hover: Option<usize>,
}

impl Tiles {
    pub fn invalidate(&mut self) {
        self.stamp = None;
    }
    pub fn active(&self) -> bool {
        self.view.is_some_and(|v| v.tiles)
    }
}

#[derive(Clone, Copy)]
struct GridSize {
    cols: usize,
    step: f32,
    height: f32,
}
const MARGIN: f32 = 12.;
const GAP: f32 = 10.;
impl GridSize {
    fn new(width: f32, size: u8) -> Self {
        let (min, height) = match size {
            0 => (107., 82.),
            1 => (140., 106.),
            _ => (202., 152.),
        };
        let room = (width - 2. * MARGIN).max(1.);
        let cols = ((room / min) as usize).max(1);
        Self {
            cols,
            step: room / cols as f32,
            height,
        }
    }
    fn index(self, offset: Pos) -> Option<usize> {
        if offset.x < 0.
            || offset.y < 0.
            || offset.x % self.step < GAP / 2.
            || offset.x % self.step >= self.step - GAP / 2.
            || offset.y % self.height >= self.height - GAP
        {
            return None;
        }
        let col = (offset.x / self.step) as usize;
        (col < self.cols).then(|| (offset.y / self.height) as usize * self.cols + col)
    }
}

impl MapView {
    pub(super) fn show_tiles(&self) -> bool {
        self.explorer.tiles.page == Some(self.idx)
            && self.explorer.tiles.active()
            && self.preview.is_none()
            && !self.listing()
            && self.archive.version.is_none()
    }
    // Called on navigation and after mutations. Hovers and camera events
    // must not reread preferences, walk documents or re-sort the directory.
    pub(super) fn sync_tiles(&mut self) {
        let tiles = &mut self.explorer.tiles;
        if self.idx <= FOLDERS
            || self.map_search.is_some()
            || self.preview.is_some()
            || self.archive.version.is_some()
            || self.explorer.list
            || self.library.profile.is_none()
            || self.io.store.is_none()
        {
            tiles.view = None;
            tiles.invalidate();
            return;
        }
        let stamp = (self.idx, self.board.revision());
        if tiles.stamp == Some(stamp) {
            return;
        }
        let store = self.io.store.as_ref().unwrap();
        let maps = &self.maps[FOLDERS..];
        let page = self.idx - FOLDERS;
        let map = &maps[page];
        let choices = tiles.choices.get_or_insert_with(|| {
            store.folder_views(self.library.profile.as_ref().unwrap(), maps)
        });
        let view = choices.get(&map.id).copied().unwrap_or_else(|| {
            let nodes = &map.scene.nodes;
            // Node::group is the owning folder id. Only frames represent object groups.
            let tiles = map.frames.is_empty() && map.ink.is_empty() && map.grids.is_empty();
            let large = tiles
                && nodes
                    .iter()
                    .filter(|n| tile_preview::is_drawing(store, n))
                    .count()
                    > nodes.len() / 2;
            FolderView {
                tiles,
                by_date: false,
                size: if large { 2 } else { 1 },
            }
        });
        if tiles.page != Some(self.idx) {
            tiles.scroll = Default::default();
            tiles.hover = None;
        }
        tiles.page = Some(self.idx);
        tiles.view = Some(view);
        tiles.stamp = Some(stamp);
        if view.tiles {
            self.explorer.entries = folder_tiles::rows(maps, page, Some(store), view.by_date);
        }
    }

    pub(super) fn folder_map_action(&self) -> Browse {
        if self.folder_path_active() && self.map_search.is_none() && self.archive.version.is_none()
        {
            Browse::FolderTiles(false)
        } else {
            Browse::List(false)
        }
    }

    pub(super) fn folder_layout_in_header(&self) -> bool {
        matches!(self.folder_map_action(), Browse::FolderTiles(false)) && !self.explorer.pane.open
    }

    pub(super) fn choose_folder_layout(
        &mut self,
        tiles: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_tiles();
        if let Some(view) = self.explorer.tiles.view
            && view.tiles != tiles
        {
            self.set_folder_view(FolderView { tiles, ..view }, w, cx);
        } else if !tiles {
            self.prepare_open_folder(w);
        }
    }

    fn set_folder_view(&mut self, view: FolderView, w: &mut Window, cx: &mut Context<Self>) {
        let Some(old) = self.explorer.tiles.view else {
            return;
        };
        self.focus.focus(w, cx);
        self.cancel_drag();
        self.tools = None;
        self.notice = None;
        if old.tiles != view.tiles {
            self.finish_board();
            self.scene_mut().finish_layout();
            self.clear_selection();
            self.drawing.close();
            self.selected_grid = None;
            self.hand = false;
            self.space = false;
            self.connect = None;
            self.links_panel = false;
            self.grid_hover = None;
        }
        let store = self.io.store.as_ref().unwrap();
        let id = &self.maps[self.idx].id;
        let tiles = &mut self.explorer.tiles;
        tiles
            .choices
            .get_or_insert_with(Default::default)
            .insert(id.clone(), view);
        if store
            .save_folder_view(self.library.profile.as_ref().unwrap(), id, view)
            .is_err()
        {
            self.notice = Some("Выбранный вид сохранён только до закрытия пространства");
        }
        if old.by_date != view.by_date || old.tiles != view.tiles {
            tiles.invalidate();
            tiles.scroll = Default::default();
            self.sync_tiles();
        } else {
            tiles.view = Some(view);
        }
        if !view.tiles {
            self.prepare_open_folder(w);
        }
        cx.notify();
    }

    fn tile_size(&self, w: &Window) -> GridSize {
        GridSize::new(self.extent(w).x, self.explorer.tiles.view.unwrap().size)
    }
    fn tile_origin(&self) -> Pos {
        let scroll = self.explorer.tiles.scroll.0.borrow();
        let b = &scroll.base_handle;
        pos(b.bounds().origin + b.offset())
    }
    pub(super) fn tile_target(&self, point: Pos, w: &Window, from_tree: bool) -> Option<usize> {
        if let Some(row) = self.tile_under(point, w) {
            return row.is_folder().then_some(row.page);
        }
        // Only a drag from the tree may file something on the empty surface.
        // Dropping a tile on the gaps must never rearrange its map.
        let half = self.extent(w) * 0.5;
        let delta = point - self.center(w);
        let toolbar = if self.compact_tile_toolbar(half.x * 2.) {
            105.
        } else {
            61.
        };
        (from_tree
            && delta.x.abs() < half.x
            && delta.y.abs() < half.y
            && delta.y + half.y > toolbar)
            .then_some(self.idx - FOLDERS)
    }
    pub(super) fn tile_under(&self, point: Pos, w: &Window) -> Option<Item> {
        if self.explorer.entries.is_empty() {
            return None;
        }
        let bounds = self.explorer.tiles.scroll.0.borrow().base_handle.bounds();
        if !bounds.contains(&gpui::point(px(point.x), px(point.y))) {
            return None;
        }
        let index = self.tile_size(w).index(point - self.tile_origin())?;
        self.explorer.entries.get(index).copied()
    }
    #[cfg(feature = "screenshots")]
    pub(super) fn tile_center(&self, index: usize, w: &Window) -> Pos {
        let g = self.tile_size(w);
        self.tile_origin()
            + p(
                (index % g.cols) as f32 * g.step + g.step * 0.5,
                (index / g.cols) as f32 * g.height + g.height * 0.5,
            )
    }

    pub(super) fn tile_key(
        &mut self,
        k: &Keystroke,
        cmd: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let nav = &self.explorer;
        if nav.press.is_some() || nav.resizing.is_some() || k.modifiers.alt {
            return false;
        }
        let key = k.key.as_str();
        let view = nav.tiles.view.unwrap();
        if !cmd && matches!(key, "0" | "-" | "+" | "=") {
            let size = match key {
                "0" => 1,
                "-" => view.size.saturating_sub(1),
                _ => (view.size + 1).min(2),
            };
            self.set_folder_view(FolderView { size, ..view }, w, cx);
        } else if matches!(key, "left" | "right" | "up" | "down" | "home" | "end")
            && !nav.selection.tree_active()
        {
            let rows = &nav.entries;
            let cols = self.tile_size(w).cols;
            if !rows.is_empty() {
                let next = match (key, nav.selection.tile_cursor(rows, &self.maps[FOLDERS..])) {
                    ("end", _) => rows.len() - 1,
                    ("home", _) | (_, None) => 0,
                    ("left", Some(i)) => i.saturating_sub(1),
                    ("right", Some(i)) => (i + 1).min(rows.len() - 1),
                    ("up", Some(i)) => i.checked_sub(cols).unwrap_or(i),
                    (_, Some(i)) => {
                        if i / cols + 1 < rows.len().div_ceil(cols) {
                            (i + cols).min(rows.len() - 1)
                        } else {
                            i
                        }
                    }
                };
                nav.tiles
                    .scroll
                    .scroll_to_item(next / cols, ScrollStrategy::Nearest);
                let row = rows[next];
                self.explorer.look.keyboard_at = Some(w.mouse_position());
                self.choose_row(row, false, k.modifiers.shift, cmd && k.modifiers.shift);
            }
        } else {
            return false;
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
        true
    }

    fn tile(
        &self,
        i: usize,
        row: Item,
        g: GridSize,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let map = &self.maps[FOLDERS + row.page];
        let note = row.note.map(|n| &map.scene.nodes[n]);
        let active = self.explorer.selection.contains(row, &self.maps[FOLDERS..]);
        let hot = note.is_none() && self.drop_folder() == Some(row.page);
        let size = self.explorer.tiles.view.unwrap().size;
        let tint = pal.outline[1];
        let side = match size {
            0 => 22.,
            1 => 30.,
            _ => 40.,
        };
        let private = note.is_some_and(|n| n.locked);
        let title = crate::protected_title::label(("tile-mask", i), private, pal.text, || {
            note.map_or_else(|| map.title.clone(), |n| n.title.clone())
        });
        let cover = if size == 2 {
            note.and_then(|n| tile_preview::preview(self, n, pal, cx))
        } else {
            None
        };
        let large = size == 2 && note.is_some() && !private;
        let ready = cover.is_some();
        let style = self.style_preview();
        let symbol =
            cover.unwrap_or_else(|| match note {
                None => div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(library_sidebar::icon(
                        library_sidebar::Icon::Folder,
                        side,
                        tint,
                    ))
                    .when(size > 0, |d| {
                        d.child(div().text_size(px(11.)).text_color(rgb(pal.muted)).child(
                            quantity(
                                folder_tiles::count(map),
                                ["элемент", "элемента", "элементов"],
                            ),
                        ))
                    })
                    .into_any_element(),
                Some(n) if n.locked => {
                    library_sidebar::icon(library_sidebar::Icon::Lock, side, pal.muted)
                        .into_any_element()
                }
                Some(n) => {
                    let kind = self
                        .io
                        .store
                        .as_ref()
                        .and_then(|s| s.public_note(&n.id))
                        .and_then(|v| v["type"].as_str())
                        .unwrap_or("text");
                    tab_icon::sized_note(
                        kind,
                        style.appearance(n).icon,
                        style.symbol_tint(n, kind, pal),
                        side,
                    )
                }
            });
        let image = if large {
            cover::Preview {
                index: i,
                active,
                hovered: self.explorer.tiles.hover == Some(i),
                ready,
                tint: style.appearance(note.unwrap()).color.unwrap_or(tint),
                symbol,
                pal,
            }
            .into_any_element()
        } else {
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .child(symbol)
                .into_any_element()
        };
        let label = div()
            .relative()
            .w_full()
            .flex_shrink_0()
            .truncate()
            .text_center()
            .text_size(px(if size == 0 { 12. } else { 13. }))
            .px_2()
            .when(large, |d| d.pt(px(6.)))
            .pb(px(7.))
            .when(private, |d| d.flex().justify_center())
            .child(title);
        #[cfg(feature = "screenshots")]
        let label = label.when(large && cover::tracking(), |d| {
            crate::library_checks::watch_filter(d, format!("tile-text-{i}"))
        });
        let card = div()
            .id(("folder-tile", i))
            .relative()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .w(px((g.step - GAP).max(1.)))
            .mx(px(GAP / 2.))
            .h(px(g.height - GAP))
            .rounded_lg()
            .when(!large, |d| {
                d.overflow_hidden()
                    .border_1()
                    .border_color(rgb(if hot {
                        pal.outline[2]
                    } else if active {
                        pal.outline[1]
                    } else {
                        pal.line
                    }))
                    .bg(rgb(if hot || active { pal.active } else { pal.panel }))
            })
            .when(large, |d| {
                d.on_hover(cx.listener(move |v, over: &bool, _, cx| {
                    let current = &mut v.explorer.tiles.hover;
                    if *over {
                        *current = Some(i);
                    } else if *current == Some(i) {
                        *current = None;
                    }
                    cx.notify();
                }))
            })
            .cursor_pointer()
            .when(!large && !active && !hot, |d| {
                d.hover(move |b| b.bg(rgb(pal.active)).border_color(rgb(pal.muted)))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, e, w, cx| v.press_row(row, false, e, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |v, _, w, cx| {
                    v.cancel_drag();
                    if !v.explorer.selection.contains(row, &v.maps[FOLDERS..]) {
                        v.choose_row(row, false, false, false);
                    }
                    v.explorer.selection.choosing = false;
                    v.toggle_batch_picker(w, cx);
                    cx.stop_propagation();
                }),
            )
            .child(image)
            .child(label)
            .when(active || hot || size == 0 && note.is_none(), |d| {
                d.child(
                    div()
                        .absolute()
                        .top_1()
                        .right_1()
                        .rounded_md()
                        .px_1()
                        .py(px(2.))
                        .text_size(px(11.))
                        .bg(rgb(pal.active))
                        .map(|b| {
                            if active || hot {
                                b.child(icon(
                                    if hot { Icon::Plus } else { Icon::Check },
                                    if hot { pal.outline[2] } else { pal.outline[1] },
                                ))
                            } else {
                                b.child(folder_tiles::count(map).to_string())
                            }
                        }),
                )
            });
        let capture = note.filter(|n| {
            !n.locked
                && self.quick.has_notes()
                && self
                    .io
                    .store
                    .as_ref()
                    .is_some_and(|s| s.can_add_quick_entry(&n.id))
        });
        card.when_some(capture, |d, n| {
            let id = n.id.clone();
            d.child(
                session_panel::filled_action(("tile-quick", i), pal)
                    .absolute()
                    .top_1()
                    .left_1()
                    .w(px(25.))
                    .h(px(25.))
                    .px_0()
                    .rounded_full()
                    .child(icon(Icon::Plus, pal.text))
                    .tooltip(move |_, cx| {
                        cx.new(move |_| library_tools::Hint("Добавить запись", pal))
                            .into()
                    })
                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |v, _, w, cx| v.start_quick(id.clone(), w, cx))),
            )
        })
        .into_any_element()
    }
    pub(super) fn tile_surface(
        &self,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let g = self.tile_size(w);
        let n = self.explorer.entries.len();
        let entity = cx.entity();
        let body = if n == 0 {
            let map = &self.maps[self.idx];
            let message = if !map.ink.is_empty() || !map.frames.is_empty() || !map.grids.is_empty()
            {
                "Рисунки и сетки видны на карте"
            } else {
                "Перетащите заметки сюда или создайте новую"
            };
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(pal.muted))
                .child(crate::tr(message))
                .into_any_element()
        } else {
            uniform_list(
                "folder-tile-rows",
                n.div_ceil(g.cols),
                move |range, _, cx| {
                    entity.update(cx, |v, cx| {
                        let rows = &v.explorer.entries;
                        range
                            .map(|j| {
                                let start = j * g.cols;
                                div().w_full().h(px(g.height)).flex().children(
                                    (start..(start + g.cols).min(rows.len()))
                                        .map(|i| v.tile(i, rows[i], g, pal, cx)),
                                )
                            })
                            .collect()
                    })
                },
            )
            // GPUI measures one row outside the visible range. Use the
            // first visible row to avoid decoding the first covers offscreen.
            .with_width_from_item(Some(
                ((-f32::from(self.explorer.tiles.scroll.0.borrow().base_handle.offset().y)
                    / g.height) as usize)
                    .min(n.div_ceil(g.cols) - 1),
            ))
            .track_scroll(&self.explorer.tiles.scroll)
            .size_full()
            .into_any_element()
        };
        div()
            .relative()
            .flex_1()
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .text_size(px(13.))
            .text_color(rgb(pal.text))
            .bg(rgb(pal.bg))
            .when(self.explorer.pane.open, |d| {
                d.rounded_b_xl().on_mouse_move(cx.listener(|v, e, w, cx| {
                    v.motion(e, w, cx);
                    cx.stop_propagation();
                }))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| {
                    v.focus.focus(w, cx);
                    v.clear_selection();
                    v.tools = None;
                    v.notice = None;
                    cx.notify();
                }),
            )
            .child(self.tile_toolbar(self.extent(w).x, pal, cx))
            .when(
                self.explorer.destination() == Some(self.idx - FOLDERS),
                |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .border_2()
                            .rounded_lg()
                            .border_color(rgb(pal.outline[2])),
                    )
                },
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .mx(px(MARGIN))
                    .pt(px(12.))
                    .pb(px(8.))
                    .when(
                        !self.explorer.pane.open && !self.explorer.selection.is_empty(),
                        |d| d.pb(px(74.)),
                    )
                    .child(body),
            )
            .when(self.tools == Some(ToolsMenu::Create), |d| {
                d.child(self.map_options(ToolsMenu::Create, pal, cx))
            })
            .into_any_element()
    }
}
