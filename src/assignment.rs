//! Moving a selection to an explicit stage has the same semantics in the
//! tree, list and map. Only a drop on the track itself keeps existing stages.
use super::*;
use std::collections::HashSet;
use videron_map::directory::{Item, StageKey, TrackKey};

pub(super) struct Drop {
    pub target: StageKey,
    pub track_only: bool,
    pub seats: Vec<usize>,
    pub summary: String,
    pub error: Option<&'static str>,
    source: usize,
    ids: Vec<String>,
}

struct Choice {
    target: StageKey,
    label: String,
    status: String,
    current: bool,
    enabled: bool,
}

pub(super) struct Picker {
    source: usize,
    ids: Vec<String>,
    anchor: Pos,
    rows: Vec<Choice>,
    style_note: Option<usize>,
    cursor: usize,
    scroll: ScrollHandle,
}

impl MapView {
    fn assignment_ids(&self, page: usize, note: usize) -> Vec<String> {
        let map = &self.maps[FOLDERS + page];
        let n = &map.scene.nodes[note];
        if FOLDERS + page == self.idx && n.selected {
            map.scene
                .nodes
                .iter()
                .filter(|n| n.selected)
                .map(|n| n.id.clone())
                .collect()
        } else {
            vec![n.id.clone()]
        }
    }

    pub(super) fn grouped_notes(&self, page: usize, ids: &[String]) -> bool {
        let map = &self.maps[FOLDERS + page];
        if map.frames.is_empty() && map.selected_ink.is_empty() {
            return false;
        }
        let wanted: HashSet<_> = ids.iter().collect();
        map.frames
            .iter()
            .any(|f| f.members.iter().any(|id| wanted.contains(id)))
            || (!map.selected_ink.is_empty()
                && map
                    .scene
                    .nodes
                    .iter()
                    .any(|n| n.selected && wanted.contains(&n.id)))
    }

    pub(super) fn stage_target(
        &self,
        point: Pos,
        w: &Window,
        from_row: bool,
    ) -> Option<(StageKey, bool)> {
        if point.x < 0. {
            return None;
        }
        if point.x < self.sidebar(w) {
            let item = self
                .explorer
                .tree_item(point.y - self.tree_origin(), self.tree_height(w))?;
            // A note is not a header. Dropping on it must not silently change stages.
            if item.note.is_some() {
                return None;
            }
            return Some((
                StageKey {
                    track: item.track?,
                    column: item.column.unwrap_or(0),
                },
                item.column.is_none(),
            ));
        }
        if !from_row || self.listing() {
            return None;
        }
        let at = point - self.center(w);
        let half = self.extent(w) * 0.5;
        if at.x.abs() > half.x || at.y.abs() > half.y {
            return None;
        }
        let camera = self.scene().camera;
        for g in self.maps[self.idx]
            .grids
            .iter()
            .rev()
            .filter(|g| g.is_track())
        {
            let geo = grid_ui::Geometry::new(g, camera);
            let track = TrackKey {
                page: self.idx - FOLDERS,
                grid: g.id,
            };
            let (lo, hi) = geo.header_bounds();
            if geo.stages() && (lo.x..hi.x).contains(&at.x) && (lo.y..hi.y).contains(&at.y) {
                let column = (((at.x - lo.x) / (g.step.x * camera.zoom)) as usize).min(g.cols - 1);
                return Some((StageKey { track, column }, false));
            }
            if (at.x - geo.title.x).abs() <= geo.half_title && (at.y - geo.title.y).abs() <= 12. {
                return Some((StageKey { track, column: 0 }, true));
            }
            if let Some(i) = g.nearest(camera.world(at)) {
                return Some((
                    StageKey {
                        track,
                        column: i % g.cols,
                    },
                    false,
                ));
            }
        }
        None
    }

    pub(super) fn preview_row_stage(&mut self, point: Pos, w: &Window, page: usize, note: usize) {
        let Some((target, track_only)) = self.stage_target(point, w, true) else {
            self.stage_drop = None;
            return;
        };
        if !self.same_stage_drop(target, track_only) {
            self.preview_stage_drop(page, self.assignment_ids(page, note), target, track_only);
        }
    }
    pub(super) fn same_stage_drop(&self, target: StageKey, track_only: bool) -> bool {
        self.stage_drop
            .as_ref()
            .is_some_and(|d| d.target == target && d.track_only == track_only)
    }
    pub(super) fn preview_stage_drop(
        &mut self,
        source: usize,
        mut ids: Vec<String>,
        target: StageKey,
        track_only: bool,
    ) {
        self.stage_drop = None;
        let key = target.track;
        let Some(g) = self.maps[FOLDERS + key.page]
            .grids
            .iter()
            .find(|g| g.id == key.grid)
        else {
            return;
        };
        if !g.is_track() || target.column >= g.cols {
            return;
        }
        let blocked = ids.is_empty() || self.grouped_notes(source, &ids);
        if track_only && source == key.page {
            let assigned: HashSet<_> = g.slots.iter().flatten().collect();
            ids.retain(|id| !assigned.contains(id));
        }
        let mut seats = Vec::new();
        let error = if blocked {
            Some(board::GROUP_GRID)
        } else if ids.is_empty() {
            Some("Уже на этой дорожке")
        } else if let Some(plan) = board::stage_plan(g, target.column, &ids) {
            seats = plan.into_iter().map(|(i, _)| i).collect();
            None
        } else {
            Some(board::FULL_STAGE)
        };
        let summary = if let Some(error) = error {
            crate::tr_owned(error)
        } else {
            format!(
                "{}   ·   {}",
                g.stages[target.column],
                quantity(ids.len(), ["заметка", "заметки", "заметок"])
            )
        };
        self.stage_drop = Some(Drop {
            source,
            ids,
            target,
            track_only,
            seats,
            summary,
            error,
        });
    }
    pub(super) fn commit_stage_drop(&mut self, w: &Window) -> bool {
        let Some(d) = self.stage_drop.take() else {
            return false;
        };
        if let Some(msg) = d.error {
            self.notice = Some(msg);
        } else {
            self.assign_stage(d.source, d.ids, d.target, w);
        }
        true
    }
    fn assign_stage(&mut self, source: usize, notes: Vec<String>, target: StageKey, w: &Window) {
        self.finish_board();
        self.explorer.closed_tracks.remove(&target.track);
        self.explorer.closed_stages.remove(&target);
        self.execute(
            source,
            board::Command::SetStage {
                notes,
                page: target.track.page,
                grid: target.track.grid,
                column: target.column,
            },
            w,
        );
        let nav = &self.explorer;
        if nav.tree
            && let Some(i) = nav
                .rows
                .iter()
                .position(|r| r.stage() == Some(target) && r.note.is_none())
        {
            nav.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
        }
    }

    pub(super) fn note_context(
        &mut self,
        at: Pos,
        e: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.hand
            || self.space
            || self.drawing.editing()
            || !self.drawing.choosing()
            || self.draft.is_some()
            || self.grid_drag.is_some()
            || self.scene().active()
        {
            return false;
        }
        let anchor = pos(e.position);
        let hit = self
            .label_hits
            .borrow()
            .hit(anchor)
            .or_else(|| self.scene().hit(at));
        let Some(i) = hit else {
            return false;
        };
        let row = videron_map::directory::Row {
            page: self.idx - FOLDERS,
            depth: 0,
            note: Some(i),
        }
        .into();
        self.open_row_menu(row, false, anchor, w, cx);
        true
    }

    pub(super) fn open_assignment(
        &mut self,
        page: usize,
        note: usize,
        anchor: Pos,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.maps[FOLDERS + page].grids.iter().any(|g| g.is_track()) {
            self.open_style(page, note, w, cx);
            return;
        }
        if self.drawing.editing() {
            self.end_caption(true, w, cx);
        }
        self.cancel_drag();
        self.finish_board();
        self.focus.focus(w, cx);
        self.preview = None;
        self.notice = None;
        self.space = false;
        self.grid_hover = None;
        cx.notify();
        let ids = self.assignment_ids(page, note);
        if self.grouped_notes(page, &ids) {
            self.open_style(page, note, w, cx);
            self.notice = Some(board::GROUP_GRID);
            return;
        }
        let wanted: HashSet<_> = ids.iter().collect();
        let tracks: Vec<_> = self.maps[FOLDERS + page]
            .grids
            .iter()
            .filter(|g| g.is_track())
            .collect();
        let mut rows = vec![];
        for (i, g) in tracks.iter().enumerate() {
            let track = TrackKey { page, grid: g.id };
            let prefix = if tracks.len() == 1 {
                String::new()
            } else if g.title.is_empty() {
                crate::tr_format("Дорожка {index}  /  ", &[("index", &(i + 1).to_string())])
            } else {
                format!("{}  /  ", g.title)
            };
            for (column, name) in g.stages.iter().enumerate() {
                let mut occupied = 0;
                let mut already = 0;
                for id in g.slots[column..].iter().step_by(g.cols).flatten() {
                    occupied += 1;
                    already += usize::from(wanted.contains(id));
                }
                let current = already == ids.len();
                let enabled = !current
                    && ids
                        .len()
                        .checked_sub(already)
                        .is_some_and(|remaining| remaining <= g.rows - occupied);
                let status = if current {
                    "✓".to_string()
                } else if !enabled {
                    if occupied == g.rows {
                        crate::tr_owned("Нет мест")
                    } else {
                        crate::tr_owned("Мало мест")
                    }
                } else {
                    format!("{occupied}/{}", g.rows)
                };
                let label = format!("{prefix}{}   {name}", column + 1);
                rows.push(Choice {
                    target: StageKey { track, column },
                    label,
                    status,
                    enabled,
                    current,
                });
            }
        }
        let cursor = rows
            .iter()
            .position(|r| r.current)
            .or_else(|| rows.iter().position(|r| r.enabled))
            .unwrap_or(0);
        let scroll = ScrollHandle::new();
        scroll.scroll_to_item(cursor);
        self.assignment = Some(Picker {
            style_note: (ids.len() == 1).then_some(note),
            source: page,
            ids,
            anchor,
            rows,
            cursor,
            scroll,
        });
    }

    fn pick_stage(&mut self, i: usize, w: &Window, cx: &mut Context<Self>) {
        let Some(picker) = self.assignment.as_ref() else {
            return;
        };
        let row = &picker.rows[i];
        let target = row.target;
        let enabled = row.enabled;
        if !enabled && !row.current {
            return;
        }
        let picker = self.assignment.take().unwrap();
        if enabled {
            self.assign_stage(picker.source, picker.ids, target, w);
        }
        cx.notify();
    }
    pub(super) fn assignment_key(&mut self, k: &Keystroke, w: &Window, cx: &mut Context<Self>) {
        let picker = self.assignment.as_mut().unwrap();
        let i = picker.cursor;
        let len = picker.rows.len();
        match k.key.as_str() {
            "escape" => self.assignment = None,
            "enter" => return self.pick_stage(i, w, cx),
            "up" | "down" | "home" | "end" => {
                let up = matches!(k.key.as_str(), "up" | "end");
                let start = match k.key.as_str() {
                    "home" => len - 1,
                    "end" => 0,
                    _ => i,
                };
                if let Some(next) = (1..=len)
                    .map(|step| {
                        if up {
                            (start + len - step) % len
                        } else {
                            (start + step) % len
                        }
                    })
                    .find(|&j| picker.rows[j].enabled)
                {
                    picker.cursor = next;
                    picker.scroll.scroll_to_item(next);
                }
            }
            _ => return,
        }
        cx.notify();
    }
}
impl MapView {
    pub(super) fn stage_button(
        &self,
        handle: Entity<Self>,
        row: Item,
        index: usize,
        pal: Palette,
    ) -> AnyElement {
        let map = &self.maps[FOLDERS + row.page];
        let name = row
            .stage()
            .and_then(|s| {
                map.grids
                    .iter()
                    .find(|g| g.id == s.track.grid)?
                    .stages
                    .get(s.column)
            })
            .cloned();
        let assigned = name.is_some();
        let title = name.unwrap_or_else(|| crate::tr_owned("+  В этап"));
        div()
            .id(("assign", index))
            .flex()
            .items_center()
            .gap_1()
            .h(px(27.))
            .w(px(136.))
            .flex_shrink_0()
            .rounded_md()
            .border_1()
            .border_color(rgb(pal.line))
            .bg(rgb(pal.panel))
            .text_color(rgb(if assigned { pal.text } else { pal.muted }))
            .text_size(px(12.))
            .px_2()
            .cursor_pointer()
            .hover(move |d| {
                d.border_color(rgb(pal.highlight))
                    .text_color(rgb(pal.highlight))
            })
            .child(div().min_w_0().flex_1().truncate().child(title))
            .child("⌄")
            .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                handle.update(cx, |v, cx| {
                    v.open_assignment(row.page, row.note.unwrap(), pos(e.position), w, cx)
                });
                cx.stop_propagation();
            })
            .into_any_element()
    }
    pub(super) fn assignment_panel(
        &self,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(picker) = self.destinations() {
            return picker.panel(self, w, pal, cx);
        }
        let picker = self.assignment.as_ref().unwrap();
        let size = pos(point(w.viewport_size().width, w.viewport_size().height));
        let width = (size.x - 16.).min(302.);
        let height = (picker.rows.len().min(7) as f32 * 33.).min((size.y - 64.).max(33.));
        let left = (picker.anchor.x - 22.).clamp(8., (size.x - width - 8.).max(8.));
        let extra = if picker.style_note.is_some() { 36. } else { 0. };
        let top = (picker.anchor.y + 6.)
            .min(size.y - height - 54. - extra)
            .max(8.);
        let title = if picker.ids.len() == 1 {
            crate::tr_owned("Выбрать этап")
        } else {
            crate::tr_format(
                "Выбрать этап  ·  {name}",
                &[(
                    "name",
                    &quantity(picker.ids.len(), ["заметка", "заметки", "заметок"]),
                )],
            )
        };
        let rows = picker.rows.iter().enumerate().map(|(i, row)| {
            let enabled = row.enabled;
            let current = row.current;
            let hot = picker.cursor == i && (enabled || current);
            div()
                .id(("choice", i))
                .flex()
                .items_center()
                .h(px(33.))
                .flex_shrink_0()
                .px_2()
                .rounded_md()
                .gap_2()
                .when(hot, |d| {
                    d.bg(rgb(pal.active)).text_color(rgb(pal.highlight))
                })
                .when(!enabled && !current, |d| d.text_color(rgb(pal.muted)))
                .when(enabled || current, |d| {
                    d.cursor_pointer()
                        .when(!hot, |d| d.hover(move |d| d.bg(rgb(pal.hover()))))
                        .on_click(cx.listener(move |v, _, w, cx| v.pick_stage(i, w, cx)))
                })
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_ellipsis_middle()
                        .child(row.label.clone()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(if current { 14. } else { 12. }))
                        .text_color(rgb(if current { pal.highlight } else { pal.muted }))
                        .child(row.status.clone()),
                )
        });
        let panel = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .bg(rgb(pal.panel))
            .border_1()
            .border_color(rgb(pal.line))
            .shadow_md()
            .rounded_lg()
            .p_1()
            .text_color(rgb(pal.text))
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .px_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .id("stage-choices")
                    .h(px(height))
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&picker.scroll)
                    .children(rows),
            )
            .when_some(picker.style_note, |d, note| {
                let page = picker.source;
                d.child(div().h(px(1.)).bg(rgb(pal.line)).my(px(2.))).child(
                    session_panel::control("stage-appearance", pal, false)
                        .justify_start()
                        .child(tab_icon::icon("lucide/palette", pal.text, 15.))
                        .child(crate::tr("Внешний вид заметки"))
                        .on_click(cx.listener(move |v, _, w, cx| v.open_style(page, note, w, cx))),
                )
            });
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, _, cx| {
                    v.assignment = None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|v, _, _, cx| {
                    v.assignment = None;
                    cx.notify();
                }),
            )
            .child(panel)
            .into_any_element()
    }
}
