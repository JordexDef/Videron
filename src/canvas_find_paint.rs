//! Search is a view of the existing scene. Coordinate transforms, text
//! wrapping and sparse sheet geometry are shared with normal editing.
use super::*;
use crate::{editor_widgets::CanvasGrid, rotation::Turn};
use videron_map::canvas_find::{Field, Hit};

fn tint(pal: Palette, active: bool, opacity: f32) -> Rgba {
    let alpha = match (active, pal.bg == DARK.bg) {
        (true, true) => 77,
        (true, false) => 115,
        (false, true) => 30,
        (false, false) => 43,
    };
    rgba(0xfcac2800 | (alpha as f32 * opacity).round() as u32)
}

pub(super) fn highlight_text(
    turn: Turn,
    rect: Bounds<Pixels>,
    pal: Palette,
    opacity: f32,
    w: &mut Window,
) {
    turn.quad(rect, 2., tint(pal, true, opacity), 0., rgba(0), w);
}

// Use the same centered and clipped lines as document_paint::text_at. An
// overlong caption remains searchable through the panel's matching snippet.
fn caption_bounds(el: &Value, hit: &Hit, z: f32, w: &mut Window) -> Option<Bounds<Pixels>> {
    let label = el["label"].as_str()?;
    let extent = cm::object_size(el) * z;
    let em = ((el["fontSize"].as_f64().unwrap_or(16.) as f32).clamp(8., 180.) * z).min(180.);
    let height = em * 1.25;
    let mut y = (extent.y - height * label.lines().take(256).count() as f32) * 0.5;
    let mut start = 0;
    for raw in label.split_inclusive('\n').take(256) {
        if start + raw.len() > hit.range.start
            || (hit.range.is_empty()
                && start + raw.len() == label.len()
                && hit.range.start == label.len())
        {
            let line = raw.trim_end_matches(['\r', '\n']);
            let line = &line[..line.floor_char_boundary(line.len().min(4096))];
            let from = hit.range.start - start;
            if from > line.len() || (from == line.len() && !hit.range.is_empty()) {
                return None;
            }
            let run = rich_run(&Value::Null, line.len(), "paragraph", false, DARK);
            let shape = w
                .text_system()
                .shape_line(line.to_owned().into(), px(em), &[run], None);
            let x = ((extent.x - f32::from(shape.width)) * 0.5).max(0.);
            let a = x + f32::from(shape.x_for_index(from));
            let b = x + f32::from(shape.x_for_index((hit.range.end - start).min(line.len())));
            let mark =
                rect(p(a, y), p((b - a).max(1.), height)).intersect(&rect(Pos::default(), extent));
            return (mark.size.width > px(0.) && mark.size.height > px(0.)).then_some(mark);
        }
        start += raw.len();
        y += height;
    }
    None
}

// Hits are sorted by element, then by field. A sheet commonly has one hit
// per populated cell, but a single long text can also contain all 100k.
fn group_len(hits: &[Hit], same: impl Fn(&Hit) -> bool) -> usize {
    if hits.get(1).is_some_and(&same) {
        hits.partition_point(same)
    } else {
        1
    }
}

fn paint_cells(
    grid: CanvasGrid,
    mut matches: &[Hit],
    active: Option<&Hit>,
    at: Pos,
    z: f32,
    turn: Turn,
    pal: Palette,
    opacity: f32,
    w: &mut Window,
) {
    // Narrow to the visible rows even on rotated sheets. Repeated matches
    // inside one cell must not accumulate opacity or cost a draw per match.
    let view = w.content_mask().bounds;
    let clip = turn.inverse().bounds(view);
    let first = grid.row_at((f32::from(clip.top()) - at.y) / z);
    let last = grid.row_at((f32::from(clip.bottom()) - at.y) / z);
    matches = &matches[matches.partition_point(|h| h.field < Field::Cell(first, 0))..];
    while let Some(hit) = matches.first() {
        let Field::Cell(row, col) = hit.field else {
            break;
        };
        if row > last {
            break;
        }
        matches = &matches[group_len(matches, |h| h.field == hit.field)..];
        let Some((lo, hi)) = grid.bounds(row, col) else {
            continue;
        };
        let cell = rect(at + lo * z, (hi - lo) * z);
        if !turn.bounds(cell).intersects(&view) {
            continue;
        }
        let current = active.is_some_and(|a| a.field == hit.field);
        turn.quad(
            cell,
            0.,
            tint(pal, current, opacity),
            if current { 1.8 } else { 0. },
            rgba((pal.outline[3] << 8) | (255. * opacity).round() as u32),
            w,
        );
    }
}

impl Editor {
    pub(super) fn match_opacity(&self) -> f32 {
        if self.state().find.is_some() {
            1.
        } else {
            self.destination.as_ref().map_or(1., |v| v.opacity)
        }
    }

    pub(super) fn active_match(&self, index: usize) -> Option<&Hit> {
        let hit = match &self.state().find {
            Some(search) => search.hits.get(search.active),
            None => self.destination.as_ref()?.hit.as_ref(),
        };
        hit.filter(|h| h.index == index)
    }

    pub(super) fn find_bounds(&self, hit: &Hit, w: &mut Window) -> Option<(Pos, Pos)> {
        let el = items(self.scene()).get(hit.index)?;
        let local = match hit.field {
            Field::Cell(row, col) => CanvasGrid::geometry(el)
                .and_then(|grid| grid.bounds(row, col))
                .map(|(a, b)| rect(a, b - a)),
            Field::Label => caption_bounds(el, hit, 1., w),
            Field::Text | Field::Body(_) => frames::find_frame_bounds(el, hit, self.pal, w),
        };
        let Some(mut region) = local else {
            return cm::bounds(self.scene(), &[hit.index]);
        };
        let center = xy(el) + cm::object_size(el) * 0.5;
        region.origin += pt(xy(el));
        let world = Turn::new(center, num(&el["angle"])).bounds(region);
        Some((pos(world.origin), pos(world.bottom_right())))
    }

    pub(super) fn paint_find(&self, base: Pos, z: f32, w: &mut Window) {
        let opacity = self.match_opacity();
        let mut hits = if let Some(search) = &self.state().find {
            search.hits.as_slice()
        } else if let Some(hit) = self.destination.as_ref().and_then(|d| d.hit.as_ref()) {
            std::slice::from_ref(hit)
        } else {
            if let Some(videron_map::full_text::Target::Canvas { element, .. }) = self
                .destination
                .as_ref()
                .and_then(|d| d.search.as_ref())
                .map(|s| s.field)
                && let Some(object) = items(self.scene()).get(element)
            {
                let at = base + xy(object) * z;
                let extent = cm::object_size(object) * z;
                let turn = Turn::new(at + extent * 0.5, num(&object["angle"]));
                turn.quad(
                    rect(at, extent),
                    5.,
                    rgba(0),
                    2.,
                    rgba((self.pal.outline[3] << 8) | (255. * opacity).round() as u32),
                    w,
                );
            }
            return;
        };
        let pal = self.pal;
        let view = w.content_mask().bounds;
        while let Some(first) = hits.first() {
            let end = group_len(hits, |h| h.index == first.index);
            let entries = &hits[..end];
            hits = &hits[end..];
            let Some(el) = items(self.scene()).get(first.index) else {
                continue;
            };
            let at = base + xy(el) * z;
            let extent = cm::object_size(el) * z;
            let outline = rect(at, extent);
            let turn = Turn::new(at + extent * 0.5, num(&el["angle"]));
            if !turn.bounds(outline).intersects(&view) {
                continue;
            }
            let active = self.active_match(first.index);
            if let Some(grid) = CanvasGrid::geometry(el) {
                paint_cells(grid, entries, active, at, z, turn, pal, opacity, w);
                continue;
            }
            // Text frames draw the exact match behind the glyphs in paint_frame.
            if let Some(hit) = active
                && hit.field == Field::Label
                && let Some(mut mark) = caption_bounds(el, hit, z, w)
            {
                mark.origin += pt(at);
                highlight_text(turn, mark, pal, opacity, w);
                #[cfg(feature = "screenshots")]
                if let Some(location) = self.destination.as_ref().and_then(|d| d.search.as_ref()) {
                    crate::library_checks::painted_search_match(
                        location,
                        turn.bounds(mark),
                        view,
                        opacity,
                    );
                }
            }
            let (width, alpha) = if active.is_some() {
                (1.6, 220)
            } else {
                (1., 96)
            };
            turn.quad(
                outline,
                6.,
                rgba(0),
                width,
                rgba((pal.outline[3] << 8) | (alpha as f32 * opacity).round() as u32),
                w,
            );
        }
    }
}
