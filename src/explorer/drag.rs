//! Tree and list gestures, stationary hover, scrolling and drop handling.
use super::*;

impl MapView {
    // Keep the stationary pointer bound to the row under it. A folder may
    // open even when it is the current parent and the drop itself is a no-op.
    fn over_tree(&self, at: Pos, w: &Window) -> bool {
        (0. ..self.sidebar(w)).contains(&at.x)
            && (0. ..self.tree_height(w)).contains(&(at.y - self.tree_origin()))
            && (self.moves_to_tree() || self.explorer.press.as_ref().is_some_and(|p| p.dragged))
    }

    pub(crate) fn follow_tree_drag(&mut self, at: Pos, w: &Window, cx: &mut Context<Self>) {
        if !self.over_tree(at, w) {
            self.explorer.stop_tree_drag();
            return;
        }
        let row = self
            .explorer
            .tree_item(at.y - self.tree_origin(), self.tree_height(w));
        if let Some(drag) = &mut self.explorer.tree_drag {
            drag.at = at;
            if drag.row != row {
                drag.row = row;
                drag.since = Instant::now();
            }
            return;
        }
        let mut last = Instant::now();
        let timer = cx.spawn_in(w, async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let keep = view.update_in(cx, |v, w, cx| {
                    let now = Instant::now();
                    let seconds = now.duration_since(last).as_secs_f32();
                    last = now;
                    v.tick_tree_drag(seconds, w, cx)
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        });
        self.explorer.tree_drag = Some(TreeDrag {
            at,
            row,
            since: Instant::now(),
            _timer: timer,
        });
    }

    fn tick_tree_drag(&mut self, seconds: f32, w: &Window, cx: &mut Context<Self>) -> bool {
        let Some(drag) = &self.explorer.tree_drag else {
            return false;
        };
        let at = drag.at;
        if session::pending(cx) || self.shielded() || self.io.blocked() || !self.over_tree(at, w) {
            self.explorer.stop_tree_drag();
            return false;
        }
        let y = at.y - self.tree_origin();
        let height = self.tree_height(w);
        let state = self.explorer.scroll.0.borrow();
        let handle = &state.base_handle;
        let offset = handle.offset();
        let next = (offset.y + px(tree_scroll_step(y, height, seconds)))
            .clamp(-handle.max_offset().y, px(0.));
        if next != offset.y {
            handle.set_offset(point(offset.x, next));
            cx.notify();
        }
        drop(state);
        let row = self.explorer.tree_item(y, height);
        if drag.row != row {
            if self.explorer.press.is_some() {
                self.move_row(at, w);
            } else {
                self.board_drag(at - self.center(w), w);
            }
            self.follow_tree_drag(at, w, cx);
            cx.notify();
        } else if let Some(folder) = row.filter(|r| r.is_folder()).map(|r| r.page)
            && self.explorer.collapsed.contains(&folder)
            && drag.since.elapsed() >= OPEN_DELAY
            && has_tree_children(&self.maps[FOLDERS + folder])
            && self.can_open_drag_folder(folder)
        {
            // Only rows below the header change. Rebuilding the whole view
            // would also reset the gesture, the flat list and search state.
            let nav = &mut self.explorer;
            nav.collapsed.remove(&folder);
            nav.tree_cursor = None;
            nav.rows = nav.index.tree_items(
                &self.maps[FOLDERS..],
                &nav.collapsed,
                &nav.closed_tracks,
                &nav.closed_stages,
            );
            cx.notify();
        }
        true
    }

    fn can_open_drag_folder(&self, folder: usize) -> bool {
        if self.drop_folder() == Some(folder) {
            return true;
        }
        let nav = &self.explorer;
        let Some(p) = &nav.press else {
            return self.idx == FOLDERS + folder;
        };
        if nav.selection.contains(p.row, &self.maps[FOLDERS..]) {
            return !nav
                .index
                .ancestors(folder)
                .any(|i| nav.selection.folders.contains(&i));
        }
        if p.row.is_folder() {
            nav.index.ancestors(p.row.page).nth(1) == Some(folder)
        } else {
            p.row.page == folder
        }
    }

    pub(crate) fn press_row(
        &mut self,
        row: Row,
        tree: bool,
        e: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.drawing.editing() {
            self.end_caption(true, w, cx);
        }
        self.focus.focus(w, cx);
        self.cancel_drag();
        self.tools = None;
        self.explorer.selection.choosing = false;
        self.explorer.press = Some(Press {
            row,
            start: pos(e.position),
            mods: e.modifiers,
            tree,
            dragged: false,
            allow_root: false,
            dest: None,
        });
        cx.stop_propagation();
    }
    fn row_under(&self, point: Pos, w: &Window) -> Option<usize> {
        let nav = &self.explorer;
        let y = point.y - self.view_top();
        if point.x < 0. || point.x > viewport(w).x {
            return None;
        }
        if point.x < self.sidebar(w) {
            return nav.tree_drop_row(point.y - self.tree_origin(), self.tree_height(w));
        }
        if y < 0. || y > self.map_size(w).y {
            return None;
        }
        if self.show_tiles() {
            return self.tile_target(point, w, nav.press.as_ref().is_some_and(|p| p.tree));
        }
        if !self.listing() {
            let at = point - self.center(w);
            let half = self.extent(w) * 0.5;
            if self.preview.is_some() || at.x.abs() > half.x || at.y.abs() > half.y {
                return None;
            }
            return workspace::marker_at(&self.maps[self.idx], at, None);
        }
        let row = nav.list_item(point)?;
        row.note.is_none().then_some(row.page)
    }
    pub(crate) fn move_row(&mut self, point: Pos, w: &Window) {
        let Some(press) = &self.explorer.press else {
            return;
        };
        if !press.dragged && (point - press.start).norm2() < 25. {
            return;
        }
        let src = press.row.page;
        let batch = self
            .explorer
            .selection
            .contains(press.row, &self.maps[FOLDERS..]);
        let candidate = self.row_under(point, w);
        if batch && candidate.is_some() && press.dragged && press.dest == candidate {
            return;
        }
        let valid = |dest| {
            if batch {
                self.valid_batch_target(dest)
            } else if press.row.note.is_some() {
                dest != src
            } else {
                self.explorer.index.can_move_folder(src, dest)
            }
        };
        let allow_root = if press.dragged {
            press.allow_root
        } else {
            valid(0)
        };
        let dest = candidate.filter(|&dest| valid(dest));
        if !self.show_tiles()
            && (!batch || self.explorer.selection.stage_source == Some(src))
            && let Some(note) = press.row.note
        {
            self.preview_row_stage(point, w, src, note);
        }
        let p = self.explorer.press.as_mut().unwrap();
        p.allow_root = allow_root;
        p.dragged = true;
        p.dest = dest;
    }
    pub(crate) fn open_directory_row(
        &mut self,
        row: Row,
        tree: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = row.page;
        let action = row
            .note
            .map_or(Browse::Jump(page), |i| Browse::Note(page, i));
        self.act(Action::Browse(action), w, cx);
        if row.note.is_some() && self.idx == FOLDERS + page && self.preview == row.note {
            self.request_note_open(cx);
        }
        self.explorer
            .selection
            .open_anchor(row, tree, &self.maps[FOLDERS..]);
    }

    pub(crate) fn release_row(&mut self, e: &MouseUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.explorer.stop_tree_drag();
        self.move_row(pos(e.position), w);
        let Some(press) = self.explorer.press.take() else {
            return;
        };
        if self.commit_stage_drop(w) {
            cx.notify();
            return;
        }
        let row = press.row;
        let page = row.page;
        if !press.dragged {
            let mods = press.mods;
            let add = mods.control
                || mods.platform
                || (!press.tree
                    && self.listing()
                    && !mods.shift
                    && !self.explorer.selection.is_empty());
            if add || mods.shift {
                self.choose_row(row, press.tree, mods.shift, add);
            } else {
                self.open_directory_row(row, press.tree, w, cx);
            }
        } else if let Some(dest) = press.dest {
            if !press.tree
                && self.show_tiles()
                && !self.explorer.selection.contains(row, &self.maps[FOLDERS..])
            {
                self.choose_row(row, false, false, false);
            }
            if self.explorer.selection.contains(row, &self.maps[FOLDERS..]) {
                self.move_selection(dest, w, cx);
                return;
            }
            self.clear_selection();
            self.finish_board();
            let target = board::DropAt::Folder(dest);
            if let Some(i) = row.note {
                let map = &mut self.maps[FOLDERS + page];
                if self.idx != FOLDERS + page || !map.scene.nodes[i].selected {
                    map.scene.select_all(false);
                    map.selected_ink.clear();
                    map.scene.nodes[i].selected = true;
                }
                let leader = Some(map.scene.nodes[i].id.clone());
                self.execute(page, board::Command::Move { target, leader }, w);
            } else if let Some(parent) = board::parent(&self.maps[FOLDERS..], page) {
                self.execute(parent, board::Command::MoveFolder(page, target), w);
            }
        } else {
            self.notice = Some("Перенос отменён");
        }
        cx.notify();
    }
}
