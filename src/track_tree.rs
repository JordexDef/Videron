//! Track and stage navigation in the folder tree.
use super::*;
use videron_map::directory::{Item, TrackKey};

impl MapView {
    pub(super) fn track_row(
        &self,
        handle: Entity<Self>,
        index: usize,
        row: Item,
        pal: Palette,
    ) -> AnyElement {
        let key = row.track.expect("track or stage row");
        let line = div()
            .id(("track-row", index))
            .relative()
            .h(px(31.))
            .w_full()
            .flex()
            .items_center()
            .pl(px(5. + row.depth.min(6) as f32 * 13.))
            .pr_2()
            .rounded_md()
            .text_size(px(13.));
        let Some(g) = self.maps[FOLDERS + key.page]
            .grids
            .iter()
            .find(|g| g.id == key.grid)
        else {
            return line.into_any_element();
        };
        let (fold, closed, title, count, capacity) = if let Some(stage) = row.stage() {
            let Some(title) = g.stages.get(stage.column) else {
                return line.into_any_element();
            };
            (
                Browse::FoldStage(stage),
                self.explorer.closed_stages.contains(&stage),
                title.clone(),
                g.stage_count(stage.column),
                g.rows,
            )
        } else {
            (
                Browse::FoldTrack(key),
                self.explorer.closed_tracks.contains(&key),
                if g.title.is_empty() {
                    crate::tr_owned("Дорожка")
                } else {
                    g.title.clone()
                },
                g.slots.iter().flatten().count(),
                g.slots.len(),
            )
        };
        let line = line
            .role(accesskit::Role::TreeItem)
            .aria_label(title.clone())
            .aria_level(row.depth + 1)
            .aria_expanded(!closed)
            .when(self.explorer.tree_focused(index), |d| {
                d.aria_active_descendant()
            })
            .on_a11y_action(
                accesskit::Action::Click,
                explorer::row_action(&handle, index, row, true, None),
            )
            .on_a11y_action(
                if closed {
                    accesskit::Action::Expand
                } else {
                    accesskit::Action::Collapse
                },
                explorer::row_action(&handle, index, row, true, Some(fold)),
            );
        let drop = self.stage_drop.as_ref().filter(|d| {
            d.target.track == key
                && d.track_only == row.column.is_none()
                && d.target.column == row.column.unwrap_or(0)
        });
        let accent = if drop.is_some_and(|d| d.error.is_some()) {
            pal.outline[3]
        } else {
            pal.highlight
        };
        let hot = drop.is_some();
        let secondary = if hot { pal.panel } else { pal.muted };
        let h = handle.clone();
        let fold_button = div()
            .id(("track-fold", index))
            .flex_shrink_0()
            .w(px(20.))
            .h_full()
            .flex()
            .justify_center()
            .items_center()
            .text_size(px(16.))
            .text_color(rgb(secondary))
            .cursor_pointer()
            .when(!hot, |d| d.hover(move |d| d.text_color(rgb(pal.highlight))))
            .child(if closed { "›" } else { "⌄" })
            .on_click(move |_, w, cx| h.update(cx, |v, cx| v.act(Action::Browse(fold), w, cx)));
        let icon = div()
            .flex_shrink_0()
            .flex()
            .w(px(16.))
            .justify_center()
            .text_size(px(11.))
            .text_color(rgb(secondary));
        let icon = if let Some(col) = row.column {
            icon.child((col + 1).to_string())
        } else {
            icon.gap(px(2.)).children([12., 7., 10.].map(|height| {
                div()
                    .w(px(3.))
                    .h(px(height))
                    .rounded_sm()
                    .bg(rgb(secondary))
            }))
        };
        let label = div()
            .id(("track-open", index))
            .h_full()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .child(icon)
            .child(div().min_w_0().flex_1().truncate().child(title))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.))
                    .text_color(rgb(secondary))
                    .child(format!("{count}/{capacity}")),
            )
            .on_click(move |_, w, cx| {
                handle.update(cx, |v, cx| {
                    v.act(Action::Browse(Browse::ViewTrack(key, row.column)), w, cx)
                })
            });
        line.text_color(rgb(if hot { pal.panel } else { pal.text }))
            .when(!hot && self.explorer.paired_row(row), |d| {
                d.bg(rgb(pal.active))
                    .child(crate::paired_hover::indicator(pal))
            })
            .when(hot, |d| d.bg(rgb(accent)))
            .when(self.explorer.tree_focused(index), |d| {
                d.child(crate::tree_keys::focus_ring(pal))
            })
            .when(!hot, |d| d.hover(move |d| d.bg(rgb(pal.hover()))))
            .child(fold_button)
            .child(label)
            .into_any_element()
    }

    pub(super) fn show_track(
        &mut self,
        key: TrackKey,
        column: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.explorer.index.contains(key.page) {
            return;
        }
        self.explorer.list = false;
        self.browse(Browse::Jump(key.page), w, cx);
        let size = self.extent(w);
        let map = &mut self.maps[self.idx];
        let Some(g) = map.grids.iter().find(|g| g.id == key.grid) else {
            return;
        };
        if g.stages.is_empty() || column.is_some_and(|c| c >= g.cols) {
            return;
        }
        map.scene.select_all(false);
        map.selected_ink.clear();
        self.selected_grid = Some(key.grid);

        // Fit a normal track, reserving room for both fixed-height headings.
        // On very large tracks keep the stage labels readable and start at row one.
        let top = 122_f32.min(size.y * 0.4);
        let available = (size.y - top - 22.).max(1.);
        let width = if column.is_some() { 1. } else { g.cols as f32 } * g.step.x;
        let height = g.rows as f32 * g.step.y;
        let min_zoom = (84. / g.step.x).min((available / g.step.y).max(40. / g.step.x));
        let cam = &mut map.scene.camera;
        cam.zoom = ((size.x - 48.) / width)
            .min(available / height)
            .min(1.3)
            .max(min_zoom)
            .clamp(0.04, 5.);
        cam.center = g.center;
        if let Some(col) = column {
            cam.center.x = g.position(col).x;
        }
        let shift = (top - (size.y - height * cam.zoom) * 0.5).max(0.);
        cam.center.y -= shift / cam.zoom;
    }
}
