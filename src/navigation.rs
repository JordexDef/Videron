//! Map chrome and navigation. The folder icon's painted bounds also reserve
//! space in the caption layout, including at a reduced zoom.
use super::*;

pub(super) fn quantity(n: usize, forms: [&str; 3]) -> String {
    let form = match (n % 100, n % 10) {
        _ if !crate::language_ui::russian() => usize::from(n != 1),
        (11..=14, _) => 2,
        (_, 1) => 0,
        (_, 2..=4) => 1,
        _ => 2,
    };
    format!("{n} {}", crate::tr_owned(forms[form]))
}
pub(super) fn auto_button(
    on: bool,
    compact: bool,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> impl IntoElement {
    div()
        .id("auto")
        .cursor_pointer()
        .flex()
        .gap_2()
        .items_center()
        .px_2()
        .h(px(30.))
        .rounded_md()
        .text_size(px(13.))
        .hover(move |s| s.bg(rgb(pal.hover())))
        .on_click(cx.listener(|v, _, w, cx| v.act(Action::Automatic, w, cx)))
        .child(crate::tr(if compact {
            "Авто"
        } else {
            "Авторасстановка"
        }))
        .child(
            div()
                .w(px(25.))
                .h(px(15.))
                .rounded_full()
                .flex()
                .items_center()
                .p(px(2.))
                .bg(rgb(if on { pal.highlight } else { pal.muted }))
                .when(on, |d| d.justify_end())
                .child(div().size(px(11.)).rounded_full().bg(rgb(pal.panel))),
        )
}

const TILE: f32 = 148.;
const HEIGHT: f32 = 82.;
pub(super) fn compact_tile(
    camera: videron_map::Camera,
    viewport: Pos,
    at: Pos,
) -> Option<(Pos, f32)> {
    let side = (camera.zoom * 106.).clamp(10., 46.);
    (camera.zoom < 0.58).then(|| {
        (
            viewport * 0.5 + camera.screen(at) - p(side * 0.5, side * 0.5),
            side,
        )
    })
}
fn tile_origin(camera: videron_map::Camera, viewport: Pos, at: Pos) -> Pos {
    viewport * 0.5 + camera.screen(at) - p(TILE * 0.5, 29.)
}

pub(super) const RING: f32 = 5.;

pub(super) fn tile_rect(camera: videron_map::Camera, extent: Pos, pos: Pos) -> (Pos, Pos, bool) {
    match compact_tile(camera, extent, pos) {
        Some((a, side)) => (a, p(side, side), true),
        None => (tile_origin(camera, extent, pos), p(TILE, HEIGHT), false),
    }
}

// Use the very same visible region when reserving label space and painting
// folder controls. The outer ring may still cross the edge of the viewport.
pub(super) fn visible_tile(
    camera: videron_map::Camera,
    extent: Pos,
    pos: Pos,
) -> Option<(Pos, Pos, bool)> {
    let (a, size, compact) = tile_rect(camera, extent, pos);
    let b = a + size;
    (a.x < extent.x + RING && a.y < extent.y + RING && b.x > -RING && b.y > -RING)
        .then_some((a, size, compact))
}

fn folder_ring(color: u32, compact: bool, hot: bool) -> Div {
    // Account for the thicker drop-target border without moving the outline.
    let inset = px(-RING - if hot { 2. } else { 1. });
    div()
        .absolute()
        .left(inset)
        .top(inset)
        .right(inset)
        .bottom(inset)
        .rounded(px(if compact { 10. } else { 16. }))
        .border_2()
        .border_color(rgb(color))
}

fn folder_icon(color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let xy = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let mut path = PathBuilder::stroke(px(1.7));
            path.move_to(xy(2., 6.));
            for (x, y) in [
                (2., 3.),
                (3., 2.),
                (11., 2.),
                (14., 5.),
                (26., 5.),
                (27., 6.),
                (27., 21.),
                (26., 22.),
                (3., 22.),
                (2., 21.),
            ] {
                path.line_to(xy(x, y))
            }
            path.close();
            path.move_to(xy(2., 9.));
            path.line_to(xy(27., 9.));
            if let Ok(path) = path.build() {
                w.paint_path(path, rgb(color))
            }
        },
    )
    .w(px(29.))
    .h(px(24.))
}
impl MapView {
    pub(super) fn reserve_markers(&self, idx: usize, bounds: Bounds<Pixels>, hits: &mut LabelHits) {
        let extent = pos(bounds.bottom_right()) - pos(bounds.origin);
        hits.reserved.clear();
        for marker in &self.maps[idx].markers {
            let Some((at, span, _)) = visible_tile(self.maps[idx].scene.camera, extent, marker.pos)
            else {
                continue;
            };
            let gap = if self.map_search_folder(FOLDERS + marker.target) {
                RING
            } else {
                0.
            };
            hits.reserved.push(Bounds::new(
                bounds.origin + point(px(at.x - gap), px(at.y - gap)),
                size(px(span.x + gap * 2.), px(span.y + gap * 2.)),
            ));
        }
        if self.idx == idx && !self.trail.is_empty() {
            hits.reserved
                .push(Bounds::new(bounds.origin, size(px(306.), px(59.))));
        }
    }
    pub(super) fn markers(&self, idx: usize, extent: Pos, pal: Palette) -> Vec<AnyElement> {
        let mut children = vec![];
        let paired = self.explorer.paired_folder();
        for m in &self.maps[idx].markers {
            let Some((a, span, compact)) = visible_tile(self.maps[idx].scene.camera, extent, m.pos)
            else {
                continue;
            };
            let index = m.target + FOLDERS;
            let matched = self.map_search_folder(index);
            let tint = self
                .maps
                .get(index)
                .and_then(|f| f.color)
                .map(|color| tab_icon::blend(color, pal.text, pal.bg == LIGHT.bg))
                .unwrap_or(pal.highlight);
            let progress = self
                .maps
                .get(index)
                .and_then(|folder| self.area_metric(&folder.id));
            let interactive = idx == self.idx
                && self.drawing.choosing()
                && !self.space
                && !self.hand
                && !self.scene().active()
                && self.draft.is_none();
            let hot = self.drop_folder() == Some(m.target)
                || (interactive && paired == Some(m.target))
                || (idx == self.idx
                    && (self.explorer.selection.folders.contains(&m.target)
                        || self.drawing.box_targets.as_ref().is_some_and(|targets| {
                            targets.count == 0 && targets.folders.contains(&m.target)
                        })));
            if compact {
                let side = span.x;
                let tile = div()
                    .absolute()
                    .left(px(a.x))
                    .top(px(a.y))
                    .size(px(side))
                    .id(("mini-folder", index))
                    .rounded_md()
                    .when(hot, |d| d.border_2())
                    .when(!hot, |d| d.border_1())
                    .border_color(rgb(if hot { pal.highlight } else { tint }))
                    .bg(rgb(if hot { pal.highlight } else { pal.active }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.))
                    .when(matched, |d| d.child(folder_ring(pal.search, true, hot)))
                    .when(hot, |d| d.text_color(rgb(pal.panel)))
                    .when(side >= 20., |d| d.child(m.count.to_string()))
                    .when_some(progress.filter(|_| side >= 24.), |d, ratio| {
                        d.child(map_metrics_ui::paint::folder_bar(
                            side - 16.,
                            ratio,
                            pal,
                            hot,
                        ))
                    })
                    .when(interactive, |d| {
                        d.cursor_pointer()
                            .hover(move |s| s.border_color(rgb(pal.text)))
                    });
                children.push(tile.into_any_element());
                continue;
            }
            let tile = div()
                .absolute()
                .left(px(a.x))
                .top(px(a.y))
                .w(px(TILE))
                .h(px(HEIGHT))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(if matched { 9. } else { 5. }))
                .child(
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .justify_center()
                        .id(("folder", index))
                        .rounded_xl()
                        .w(px(62.))
                        .h(px(52.))
                        .bg(rgb(if hot { pal.highlight } else { pal.active }))
                        .when(hot, |d| d.border_2())
                        .when(!hot, |d| d.border_1())
                        .border_color(rgb(if hot { pal.highlight } else { tint }))
                        .when(interactive, |d| {
                            d.cursor_pointer()
                                .hover(move |s| s.border_color(rgb(pal.text)))
                        })
                        .when(matched, |d| d.child(folder_ring(pal.search, false, hot)))
                        .child(folder_icon(if hot { pal.panel } else { tint }))
                        .when_some(progress, |d, ratio| {
                            d.child(map_metrics_ui::paint::folder_bar(34., ratio, pal, hot))
                        })
                        .child(
                            div()
                                .absolute()
                                .bottom(px(-4.))
                                .right(px(-6.))
                                .h(px(20.))
                                .min_w(px(20.))
                                .px_1()
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .bg(rgb(pal.highlight))
                                .text_color(rgb(pal.panel))
                                .child(m.count.to_string()),
                        ),
                )
                .child(
                    div()
                        .id(("folder-title", index))
                        .rounded_md()
                        .bg(rgb(pal.bg))
                        .px_1()
                        .when(matched, |d| d.text_color(rgb(pal.search)))
                        .when(interactive, |d| {
                            d.cursor_pointer()
                                .hover(move |s| s.text_color(rgb(pal.highlight)))
                        })
                        .max_w(px(TILE - 5.))
                        .truncate()
                        .child(if let Some(ratio) = progress.filter(|_| hot) {
                            format!("{}% · {}", (ratio * 100.).round(), m.title)
                        } else {
                            m.title.clone()
                        }),
                );
            children.push(tile.into_any_element());
        }
        children
    }
    pub(super) fn related_notes(
        &self,
        n: usize,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = vec![];
        let active = &self.scene().nodes[n];
        for link in &self.maps[self.idx].outgoing {
            if link.from != active.id {
                continue;
            }
            let to = link.target + FOLDERS;
            let dest = &self.maps[to];
            if let Some((j, other)) = dest
                .scene
                .nodes
                .iter()
                .enumerate()
                .find(|(_, note)| note.id == link.to)
            {
                let card = div()
                    .id(gpui::SharedString::from(format!(
                        "linked-note-{}",
                        other.id
                    )))
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .rounded_md()
                    .bg(rgb(pal.active))
                    .p_2()
                    .hover(move |s| s.bg(rgb(pal.hover())))
                    .on_click(cx.listener(move |v, _, w, cx| v.act(Action::Follow(to, j), w, cx)))
                    .child(div().text_color(rgb(pal.muted)).child(dest.title.clone()))
                    .child(
                        div()
                            .text_color(rgb(pal.highlight))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{}  →", other.title)),
                    );
                out.push(card.into_any_element())
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{RING, p, visible_tile};

    #[test]
    fn both_folder_sizes_keep_rings_on_the_viewport_edge() {
        let extent = p(640., 480.);
        for zoom in [0.08, 0.4, 0.58, 2.] {
            let camera = videron_map::Camera {
                zoom,
                ..Default::default()
            };
            let (_, span, compact) = visible_tile(camera, extent, p(0., 0.)).unwrap();
            assert_eq!(compact, zoom < 0.58);
            for direction in [-1., 1.] {
                let edge = (extent.x + span.x) * 0.5;
                let at = |gap: f32| p(direction * (edge + gap) / zoom, 0.);
                assert!(visible_tile(camera, extent, at(RING - 1.)).is_some());
                assert!(visible_tile(camera, extent, at(RING + 1.)).is_none());
            }
        }
    }
}
