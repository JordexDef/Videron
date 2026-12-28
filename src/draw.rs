//! GPUI painting is fed a small, frame-local snapshot. No timer or render loop.
use crate::labels::{HEIGHT, LabelHits, LabelLayout, PAD};
use crate::lines::Lines;
use gpui::*;
use std::{cell::RefCell, rc::Rc};
use videron_map::{Appearance, Pos, Scene, Shape, p};

mod note;
use note::Marker;
pub use note::preview;

mod palette;
pub use palette::{DARK, LIGHT, Palette};
// The --measure harness arms the probe for a single synthetic wheel
// event. Normal draws do not read a clock or retain frame history.
pub(super) enum Phase {
    PrepareLinks,
    PrepareNodes,
    PaintLinks,
    PaintNodes,
    // Both of these are included in PaintLinks, only on a fresh raster.
    RasterLinks,
    SubmitLinks,
}
thread_local! {
    static PROBE: std::cell::Cell<Option<[f64;6]>> = const {std::cell::Cell::new(None)};
}
pub(super) fn begin_sample() {
    PROBE.set(Some([0.; 6]));
}
pub(super) fn end_sample() -> [f64; 6] {
    PROBE.take().unwrap()
}
pub(super) fn measure_start() -> Option<std::time::Instant> {
    PROBE.get().map(|_| std::time::Instant::now())
}
pub(super) fn measure_end(phase: Phase, start: Option<std::time::Instant>) {
    if let Some(start) = start
        && let Some(mut stats) = PROBE.get()
    {
        stats[phase as usize] += start.elapsed().as_secs_f64() * 1000.;
        PROBE.set(Some(stats));
    }
}

pub fn pos(a: Point<Pixels>) -> Pos {
    p(a.x.into(), a.y.into())
}
fn pt(a: Pos) -> Point<Pixels> {
    point(px(a.x), px(a.y))
}
fn rect(a: Pos, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(pt(a), size(px(width), px(height)))
}
struct Symbol {
    index: usize,
    marker: Marker,
    selected: bool,
    hovered: bool,
    matched: bool,
}

// Keep titles out of the hot marker array. The overview often has thousands
// of symbols but no captions at all. Sorting never moves the markers.
#[derive(Default)]
pub(super) struct Symbols {
    markers: Vec<Symbol>,
    captions: Vec<(usize, Option<String>)>,
}
impl Symbols {
    fn prepare<'a>(
        &mut self,
        scene: &Scene,
        caption: impl Fn(&str) -> Option<&'a str>,
        mid: Pos,
        extent: Pos,
        project: impl Fn(&videron_map::Node) -> (Pos, f32),
        preview: crate::note_style::Preview<'_>,
        hover: Option<usize>,
        labels: bool,
        matches: impl Fn(usize) -> bool,
        metrics: &crate::map_metrics_ui::Metrics,
    ) {
        debug_assert!(self.markers.is_empty() && self.captions.is_empty());
        let overview = scene.camera.zoom < 0.58;
        let mut lead = None;
        let tasks = metrics.has_tasks();
        for (i, loc, r) in scene.visible_at(extent, project) {
            let n = &scene.nodes[i];
            let hovered = hover == Some(i);
            let matched = matches(i);
            // Only a tiny selected note needs to know which selection leads.
            // That leader can be offscreen, so use the entire scene, once.
            if labels
                && (!overview
                    || hovered
                    || ((n.selected || matched) && r > 9.)
                    || (n.selected
                        && *lead.get_or_insert_with(|| {
                            scene.nodes.iter().position(|node| node.selected)
                        }) == Some(i)))
                && (n.locked || !n.title.trim().is_empty())
            {
                // Never read a stale projected title for a locked record.
                let visible = if n.locked {
                    caption(&n.id)
                } else {
                    Some(n.title.as_str())
                };
                let title = visible.map(|label| {
                    if label.chars().nth(28).is_some() {
                        let mut short = label.chars().take(27).collect::<String>();
                        short.push('…');
                        short
                    } else {
                        label.to_owned()
                    }
                });
                self.captions.push((self.markers.len(), title));
            }
            let style = preview.appearance(n);
            let mut marker = Marker::new(
                mid + loc,
                r,
                Appearance {
                    color: style.color.or(n.inherited_tint),
                    ..style
                },
                n.locked,
                n.pinned || (r > 7. && scene.seated(n)),
                n.color,
            );
            if tasks && !n.locked {
                marker = marker.with_task(metrics.task_mark(&n.id), style);
            }
            self.markers.push(Symbol {
                index: i,
                marker,
                selected: n.selected,
                hovered,
                matched,
            });
        }
    }

    fn sort_captions(&mut self) {
        self.captions.sort_by_key(|&(index, _)| {
            let n = &self.markers[index];
            (!n.selected, !n.hovered, !n.matched)
        });
    }

    // Only keep the empty allocation for the next frame of this same map.
    // Release every title, including captions skipped at the layout limit.
    fn empty_buffer(mut self) -> Self {
        const LIMIT: usize = 4 << 20;
        let bytes = self.markers.capacity() * size_of::<Symbol>()
            + self.captions.capacity() * size_of::<(usize, Option<String>)>();
        if bytes > LIMIT {
            return Self::default();
        }
        self.markers.clear();
        self.captions.clear();
        self
    }
}
// Keep the full graph for search, layout and returning to the main map.
// A folder paints only explicit links between its own visible members.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Connections {
    None,
    Manual,
    All,
}

impl Connections {
    pub(super) fn for_page(visible: bool, folder: bool) -> Self {
        match (visible, folder) {
            (false, _) => Self::None,
            (true, true) => Self::Manual,
            (true, false) => Self::All,
        }
    }

    fn includes(self, edge: &videron_map::Edge) -> bool {
        self == Self::All || (self == Self::Manual && edge.manual)
    }
}

#[cfg(test)]
mod folder_link_tests {
    use super::Connections;
    #[test]
    fn folder_keys_local_lines_have_no_duplicate_or_implicit_tag_edges() {
        let edges = videron_map::edges(&[(1, 0), (0, 1)], &[vec![0, 1, 2]]);
        let visible = |on, folder| {
            let mode = Connections::for_page(on, folder);
            edges
                .iter()
                .filter(|e| mode.includes(e))
                .map(|e| (e.a, e.b))
                .collect::<Vec<_>>()
        };
        assert_eq!(visible(true, true), [(0, 1)]);
        assert_eq!(visible(true, false).len(), 3);
        assert!(visible(false, false).is_empty() && visible(false, true).is_empty());
    }
}

pub struct Frame {
    board: crate::board_paint::BoardPaint,
    ink: crate::sketch::InkLayer,
    palette: Palette,
    origin: Pos,
    spacing: f32,
    edges: [Lines; 2],
    focus_edges: [Lines; 2],
    pending: Option<(Pos, Pos)>,
    layers: crate::lines::Layers,
    nodes: Symbols,
    title_drift: bool,
    label_hits: Rc<RefCell<LabelHits>>,
    selection: Option<(Pos, Pos)>,
}
impl Frame {
    pub fn prepare<'a>(
        scene: &Scene,
        caption: impl Fn(&str) -> Option<&'a str>,
        resizing: Option<&crate::grid_ui::Preview>,
        style: crate::note_style::Preview<'_>,
        board: crate::board_paint::BoardPaint,
        ink: crate::sketch::InkLayer,
        bounds: Bounds<Pixels>,
        palette: Palette,
        links: Connections,
        source: Option<&str>,
        labels: bool,
        grid: bool,
        paired: Option<usize>,
        only_note: Option<usize>,
        title_drift: bool,
        overview_zoom: Option<bool>,
        layers: crate::lines::Layers,
        label_hits: Rc<RefCell<LabelHits>>,
        matches: impl Fn(usize) -> bool,
        metrics: &crate::map_metrics_ui::Metrics,
    ) -> Self {
        let mid = pos(bounds.center());
        let extent = pos(bounds.bottom_right()) - pos(bounds.origin);
        let mut edges = [Lines::default(), Lines::default()];
        let mut focus_edges = [Lines::default(), Lines::default()];
        let hovered = label_hits.borrow().hover;
        let focus = paired.or(hovered).or(only_note);
        let camera = scene.camera;
        let project = |node: &videron_map::Node| {
            resizing
                .and_then(|r| r.project(node))
                .unwrap_or_else(|| style.project(scene, node))
        };
        let t = measure_start();
        if links != Connections::None {
            let min = pos(bounds.origin);
            let max = min + extent;
            for link in scene.links.iter().filter(|edge| links.includes(edge)) {
                let at = |n: &videron_map::Node| {
                    resizing.and_then(|r| r.project(n)).map_or(n.pos, |p| p.0)
                };
                let a = at(&scene.nodes[link.a]);
                let b = at(&scene.nodes[link.b]);
                // Decide alignment in world space. Projecting first can make
                // nearly vertical lines switch batches as the camera moves.
                let axis = a.x == b.x || a.y == b.y;
                let start = mid + camera.screen(a);
                let end = mid + camera.screen(b);
                let add = |batch: &mut [Lines; 2]| {
                    batch[link.manual as usize].push(
                        start,
                        end,
                        min - p(1., 1.),
                        max + p(1., 1.),
                        axis,
                    );
                };
                // Keep the entire base layer stable when the pointer moves.
                // Re-rasterizing 10,000 edges to emphasize two is expensive.
                add(&mut edges);
                if focus == Some(link.a) || focus == Some(link.b) {
                    add(&mut focus_edges);
                }
            }
        }
        measure_end(Phase::PrepareLinks, t);
        let pending = source.and_then(|id| {
            let to = scene.nodes.get(hovered?)?;
            let from = scene.nodes.iter().find(|n| n.id == id)?;
            if links == Connections::None
                || from.id == to.id
                || scene.links.iter().any(|e| {
                    let a = &scene.nodes[e.a].id;
                    let b = &scene.nodes[e.b].id;
                    e.manual && ((a == id && *b == to.id) || (b == id && *a == to.id))
                })
            {
                return None;
            }
            Some((mid + camera.screen(from.pos), mid + camera.screen(to.pos)))
        });
        let t = measure_start();
        let mut nodes = std::mem::take(&mut label_hits.borrow_mut().spare);
        nodes.prepare(
            scene,
            caption,
            mid,
            extent,
            project,
            style,
            paired.or(hovered),
            labels,
            matches,
            metrics,
        );
        measure_end(Phase::PrepareNodes, t);
        if let Some(closer) = overview_zoom
            && scene.nodes.len() >= 2000
            && camera.zoom < 0.22
            && !scene.settling()
            && !scene.active()
            && focus.is_none()
            && source.is_none()
            && nodes.captions.is_empty()
            && !nodes.markers.iter().any(|m| m.matched)
            && !scene.nodes.iter().any(|n| n.selected)
        {
            for layer in &mut edges {
                layer.overview(camera, bounds, closer);
            }
        }
        let mut spacing = 24. * camera.zoom;
        while spacing < 16. {
            spacing *= 2.
        }
        while spacing > 32. {
            spacing *= 0.5
        }
        if !grid {
            spacing = 0.
        }
        Self {
            palette,
            board,
            ink,
            origin: mid + camera.screen(Pos::default()),
            spacing,
            edges,
            focus_edges,
            pending,
            layers,
            nodes,
            title_drift,
            label_hits,
            selection: scene.marquee().map(|(a, b)| (mid + a, mid + b)),
        }
    }
    pub fn paint(bounds: Bounds<Pixels>, mut f: Self, window: &mut Window, cx: &mut App) {
        let pal = f.palette;
        let min = pos(bounds.origin);
        let max = pos(bounds.bottom_right());
        if f.spacing > 0. {
            window.paint_layer(|window| {
                let mut y = min.y + (f.origin.y - min.y).rem_euclid(f.spacing);
                while y < max.y {
                    let mut x = min.x + (f.origin.x - min.x).rem_euclid(f.spacing);
                    while x < max.x {
                        window.paint_quad(fill(
                            rect(p(x.round(), y.round()), 1.4, 1.4),
                            rgb(pal.grid),
                        ));
                        x += f.spacing;
                    }
                    y += f.spacing;
                }
            });
        }
        f.board.paint(pal, window);
        let t = measure_start();
        {
            let mut layers = f.layers.borrow_mut();
            for (index, edges) in f.edges.into_iter().enumerate() {
                edges.paint(window, pal.edge[index], 1., &mut layers[index]);
            }
            // Shared tags stay lighter than deliberate links, even on focus.
            for ((edges, (ink, width)), slot) in f
                .focus_edges
                .into_iter()
                .zip([(pal.related(), 1.), (pal.accent(), 1.65)])
                .zip(&mut layers[2..])
            {
                edges.paint(window, ink, width, slot);
            }
        }
        measure_end(Phase::PaintLinks, t);
        if let Some((a, b)) = f.pending {
            let mut path = PathBuilder::stroke(px(1.5));
            let delta = b - a;
            let len = delta.norm2().sqrt().max(1.);
            let mut t = 0.;
            // Limit the dash count even for a source far outside the viewport.
            let step = (10. / len).max(1. / 512.);
            while t < 1. {
                let start = a + delta * t;
                let end = a + delta * (t + step * 0.55).min(1.);
                path.move_to(point(px(start.x), px(start.y)));
                path.line_to(point(px(end.x), px(end.y)));
                t += step;
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, rgb(pal.accent()))
            }
        }
        f.ink.paint(bounds, pal, window, cx);
        // Batch consecutive undecorated circles even when a few stickers are
        // visible. Paths, badges and sprites must keep their painter order.
        let t = measure_start();
        let inks = pal.outline.map(|c| Hsla::from(rgb(c)));
        for nodes in f
            .nodes
            .markers
            .chunk_by(|a, b| a.marker.quad_only() == b.marker.quad_only())
        {
            let paint = |window: &mut Window| {
                for n in nodes {
                    if n.matched {
                        n.marker
                            .search_ring(window, pal.search, n.selected, n.hovered);
                    }
                    if !n.selected
                        && !n.hovered
                        && let Some(swatch) = n.marker.plain_dot()
                    {
                        let r = n.marker.r;
                        let ink = inks[swatch];
                        window.paint_quad(quad(
                            rect(n.marker.center - p(r, r), 2. * r, 2. * r),
                            px(r),
                            ink,
                            px(0.),
                            ink,
                            BorderStyle::Solid,
                        ));
                    } else {
                        n.marker.paint(window, cx, pal, n.selected, n.hovered);
                    }
                }
            };
            if nodes.len() > 1 && nodes[0].marker.quad_only() {
                window.paint_layer(paint);
            } else {
                paint(window);
            }
        }
        measure_end(Phase::PaintNodes, t);
        let mut hits = f.label_hits.borrow_mut();
        paint_labels(
            &mut f.nodes,
            &mut hits,
            min,
            max,
            pal,
            f.title_drift,
            window,
            cx,
        );
        hits.spare = f.nodes.empty_buffer();
        if let Some((a, b)) = f.selection {
            window.paint_quad(quad(
                rect(a, b.x - a.x, b.y - a.y),
                px(2.),
                rgba((pal.accent() << 8) | 27),
                px(1.),
                rgb(pal.accent()),
                BorderStyle::Solid,
            ));
        }
    }
}
fn paint_labels(
    nodes: &mut Symbols,
    hits: &mut LabelHits,
    min: Pos,
    max: Pos,
    pal: Palette,
    title_drift: bool,
    window: &mut Window,
    cx: &mut App,
) {
    if nodes.captions.is_empty() {
        hits.clear();
        return;
    }
    let mut layout = LabelLayout::new(min, max, hits);
    for node in &nodes.markers {
        node.marker.reserve(&mut layout, node.matched);
    }
    nodes.sort_captions();
    for (index, title) in nodes.captions.drain(..) {
        if layout.full() {
            break;
        }
        let n = &nodes.markers[index];
        let color = if n.selected {
            pal.accent()
        } else if n.matched {
            pal.search
        } else {
            pal.text
        };
        let Some(title) = title else {
            let width = crate::protected_title::WIDTH;
            layout.place(
                n.index,
                n.marker.center,
                n.marker.label_radius(n.matched),
                width + 2. * PAD,
                |a| {
                    crate::protected_title::paint(
                        rect(a + p(PAD, 0.), width, HEIGHT),
                        color,
                        (title_drift && n.hovered).then(|| ("map-drift", n.index).into()),
                        window,
                        cx,
                    );
                    true
                },
            );
            continue;
        };
        let run = TextRun {
            len: title.len(),
            font: font(super::ui_font()),
            color: rgb(color).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window
            .text_system()
            .shape_line(title.into(), px(12.), &[run], None);
        let width = f32::from(line.width) + 2. * PAD;
        layout.place(
            n.index,
            n.marker.center,
            n.marker.label_radius(n.matched),
            width,
            |a| {
                let bg = if n.selected {
                    pal.selection()
                } else if n.hovered {
                    pal.hover()
                } else {
                    pal.bg
                };
                window.paint_quad(quad(
                    rect(a, width, HEIGHT),
                    px(4.),
                    rgb(bg),
                    px(0.),
                    rgb(bg),
                    BorderStyle::Solid,
                ));
                line.paint(
                    pt(a + p(PAD, 0.)),
                    px(HEIGHT),
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                )
                .is_ok()
            },
        );
    }
}
pub(super) fn symbol(
    window: &mut Window,
    c: Pos,
    r: f32,
    shape: Shape,
    inside: u32,
    stroke: u32,
    width: f32,
) {
    if shape == Shape::Circle {
        window.paint_quad(quad(
            rect(c - p(r, r), r * 2., r * 2.),
            px(r),
            rgb(inside),
            px(width),
            rgb(stroke),
            BorderStyle::Solid,
        ));
        return;
    }
    // Every note polygon is regular. An offset e perpendicular to every
    // side moves the vertices by e / cos(π/n). This gives exactly the
    // mitered outline without stroking thousands of paths via tiny-skia.
    let offset = 0.5 * width.max(0.5) / note::geometry(shape).apothem;
    let mut outline = PathBuilder::fill();
    trace_polygon(&mut outline, c, r + offset, shape);
    if inside != stroke && r > offset {
        let mut body = PathBuilder::fill();
        trace_polygon(&mut body, c, r, shape);
        if let Ok(body) = body.build() {
            window.paint_path(body, rgb(inside));
        }
        // Even-odd fill leaves the centre open. A solid overview mark
        // needs only its outer contour.
        trace_polygon(&mut outline, c, r - offset, shape);
    }
    if let Ok(path) = outline.build() {
        window.paint_path(path, rgb(stroke));
    }
}
fn trace_polygon(path: &mut PathBuilder, c: Pos, r: f32, shape: Shape) {
    for (i, &dir) in note::geometry(shape).vertices.iter().enumerate() {
        let at = pt(c + dir * r);
        if i == 0 {
            path.move_to(at)
        } else {
            path.line_to(at)
        }
    }
    path.close();
}

#[cfg(test)]
mod tests {
    use super::{Scene, Symbol, Symbols, p};

    fn frame(scene: &Scene, mut symbols: Symbols, labels: bool) -> Symbols {
        symbols.prepare(
            scene,
            |_| None,
            p(600., 420.),
            p(1200., 840.),
            |node| (node.pos, scene.radius(node)),
            Default::default(),
            Some(3),
            labels,
            |i| (4..=6).contains(&i),
            &Default::default(),
        );
        symbols.sort_captions();
        symbols
    }

    fn caption_order(symbols: &Symbols) -> Vec<usize> {
        symbols
            .captions
            .iter()
            .map(|(i, _)| symbols.markers[*i].index)
            .collect()
    }

    #[test]
    fn protected_titles_are_not_retained_by_map_paint_or_hover() {
        let mut scene = Scene::stress(5);
        scene.camera.zoom = 1.;
        for (i, n) in scene.nodes.iter_mut().enumerate() {
            n.pos = p(i as f32 * 60., 0.);
            n.title = if i == 1 {
                String::new()
            } else {
                "confidential".into()
            };
            n.locked = true;
            n.selected = i == 2;
        }
        let symbols = frame(&scene, Symbols::default(), true);
        assert_eq!(symbols.captions.len(), 5);
        assert!(symbols.captions.iter().all(|(_, title)| title.is_none()));
        assert_eq!(symbols.markers.iter().filter(|n| n.hovered).count(), 1);
        assert!(symbols.markers[3].hovered);
        assert!(symbols.markers[2].selected && !symbols.markers[2].hovered);
        scene.camera.zoom = 0.1;
        let symbols = frame(&scene, Symbols::default(), true);
        assert!(
            symbols
                .captions
                .iter()
                .any(|(i, title)| symbols.markers[*i].index == 3 && title.is_none())
        );
    }

    #[test]
    fn overview_preserves_offscreen_leader_thresholds_and_stable_caption_priority() {
        let mut scene = Scene::stress(8);
        scene.camera.zoom = 0.1;
        for (i, node) in scene.nodes.iter_mut().enumerate() {
            node.selected = matches!(i, 0 | 2 | 7);
            node.r = if i >= 5 { 100. } else { 90. };
        }
        scene.nodes[0].pos.x = 100_000.;
        scene.nodes[1].title = "  ".into();
        scene.nodes[6].title = "я".repeat(28);
        scene.nodes[7].title = "🐝".repeat(29);
        let overview = frame(&scene, Symbols::default(), true);
        assert_eq!(caption_order(&overview), [7, 3, 5, 6]);
        assert_eq!(
            overview.captions[0].1,
            Some(format!("{}…", "🐝".repeat(27)))
        );
        assert_eq!(overview.captions[3].1.as_ref(), Some(&scene.nodes[6].title));
        scene.nodes[0].selected = false;
        let next = frame(&scene, overview.empty_buffer(), true);
        assert_eq!(caption_order(&next), [2, 7, 3, 5, 6]);
        scene.camera.zoom = 0.58;
        let detail = frame(&scene, next.empty_buffer(), true);
        assert_eq!(caption_order(&detail), [2, 7, 3, 4, 5, 6]);
        assert!(detail.markers.iter().map(|n| n.index).eq(1..8));
    }

    #[test]
    fn reuse_empty_storage_only_and_drop_oversize_snapshots() {
        let mut scene = Scene::stress(16);
        let first = frame(&scene, Symbols::default(), true);
        assert_eq!(first.captions.len(), 16);
        let allocation = first.markers.as_ptr();
        let spare = first.empty_buffer();
        assert!(spare.captions.is_empty() && spare.markers.is_empty());
        scene.nodes[0].pos = p(25., 0.);
        let second = frame(&scene, spare, false);
        assert_eq!(second.markers.as_ptr(), allocation);
        assert_eq!(second.markers[0].marker.center, p(625., 420.));
        assert!(second.captions.is_empty());
        let mut large = second.empty_buffer();
        large
            .markers
            .reserve_exact((4 << 20) / size_of::<Symbol>() + 1);
        let spare = large.empty_buffer();
        assert_eq!(spare.markers.capacity(), 0);
        assert_eq!(spare.captions.capacity(), 0);
    }
}
