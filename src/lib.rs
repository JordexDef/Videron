//! Videron core. The map projects workspace data for interaction. Keep full, editable records in [storage].
mod appearance;
mod geometry;
mod history;
pub use appearance::{Appearance, BadgeSize};
pub use history::HistoryResult;
use history::{Edit, History, Step};
use layout::Layout;
#[cfg(feature = "desktop")]
pub mod acp;
#[cfg(feature = "desktop")]
pub mod ai_copy;
pub(crate) mod atomic_file;
pub mod board;
pub mod canvas_exchange;
pub mod canvas_find;
pub mod canvas_model;
pub mod data_buffer;
pub mod data_ops;
pub mod delimited;
pub mod device;
pub mod directory;
#[doc(hidden)]
pub mod drop_trace;
#[cfg(feature = "desktop")]
pub mod extensions;
pub mod floating;
pub mod folder_layout;
pub mod folder_tiles;
pub mod folders;
pub mod full_text;
pub mod grid;
pub mod history_write;
#[cfg(feature = "desktop")]
pub mod i18n;
pub mod idle;
pub mod ink;
pub mod ink_color;
pub mod layout;
mod legacy_anchor;
pub mod legacy_art;
pub mod legacy_content;
pub mod legacy_grid;
pub mod legacy_history;
pub mod legacy_note;
pub mod legacy_table;
pub mod legacy_workspace;
mod locked_note;
pub mod map_metrics;
#[cfg(feature = "desktop")]
pub mod mcp;
#[cfg(feature = "desktop")]
pub mod note_export;
pub mod note_find;
#[cfg(feature = "desktop")]
pub mod note_import;
pub mod note_tags;
pub mod profile;
#[cfg(feature = "desktop")]
pub mod python_run;
pub mod reading_fragments;
mod recovery_file;
pub mod routes;
pub mod save_layout;
pub mod shared_merge;
pub mod storage;
pub mod stroke;
#[cfg(feature = "server")]
pub mod sync_server;
pub mod tab_titles;
pub mod terminal_log;
pub mod vault;
#[cfg(feature = "desktop")]
pub mod voice;
pub use geometry::*;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug)]
pub struct Node {
    pub id: String,
    pub group: Option<String>,
    pub title: String,
    pub plain: String,
    pub pos: Pos,
    /// Radius from the unabridged public content, including when a manual size is set.
    pub auto_radius: f32,
    pub r: f32,
    pub shape: Shape,
    pub appearance: Appearance,
    /// Imported area/legacy tint without the custom override. Demo scenes use the palette.
    pub inherited_tint: Option<u32>,
    pub color: usize,
    pub selected: bool,
    pub pinned: bool,
    pub locked: bool,
}
impl Node {
    pub fn styled_radius(&self, style: Appearance) -> f32 {
        style.radius.map_or(self.auto_radius, f32::from)
    }
    pub fn set_appearance(&mut self, style: Appearance) {
        if let Some(tint) = self.inherited_tint {
            self.color = legacy_note::palette(style.color.unwrap_or(tint));
        }
        self.appearance = style;
        self.shape = style.shape;
        self.r = self.styled_radius(style);
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub a: usize,
    pub b: usize,
    pub manual: bool,
}

// Large tags use a ring, avoiding a quadratic edge count. Manual links win ties.
pub fn edges(manual: &[(usize, usize)], tags: &[Vec<usize>]) -> Vec<Edge> {
    // With no tag expansion the exact upper bound is known. Most imported
    // links are already in source order. Keep the same canonical edge order.
    if tags.is_empty() {
        let mut list = Vec::with_capacity(manual.len());
        for &(a, b) in manual {
            if a != b {
                list.push(Edge {
                    a: a.min(b),
                    b: a.max(b),
                    manual: true,
                });
            }
        }
        list.sort_unstable_by_key(|e| (e.a, e.b));
        list.dedup();
        return list;
    }
    let mut unique = BTreeMap::new();
    let mut add = |a: usize, b: usize, m: bool| {
        if a != b {
            unique.entry((a.min(b), a.max(b))).or_insert(m);
        }
    };
    for &(a, b) in manual {
        add(a, b, true)
    }
    for members in tags {
        for (i, &a) in members.iter().enumerate() {
            if members.len() > 6 {
                add(a, members[(i + 1) % members.len()], false)
            } else {
                for &b in &members[i + 1..] {
                    add(a, b, false)
                }
            }
        }
    }
    unique
        .into_iter()
        .map(|((a, b), manual)| Edge { a, b, manual })
        .collect()
}

#[derive(Deserialize)]
struct Record {
    id: String,
    title: String,
    plain: String,
    weight: usize,
    shape: Shape,
    pinned: bool,
    group: String,
    links: Vec<String>,
    tags: Vec<String>,
}

pub const EXAMPLE: &str = include_str!("../fixtures/demo.json");

#[derive(Debug)]
enum Gesture {
    Pan {
        from: Pos,
        initial: Camera,
    },
    Moving {
        start: Pos,
        anchor: Pos,
        pressed: String,
        before: Step,
        moved: bool,
    },
    Box {
        start: Pos,
        end: Pos,
        base: Vec<bool>,
        extend: bool,
    },
}
#[derive(Default)]
pub struct Scene {
    pub nodes: Vec<Node>,
    pub links: Vec<Edge>,
    pub tag_sets: Vec<Vec<usize>>,
    pub camera: Camera,
    gesture: Option<Gesture>,
    history: History,
    automatic: bool,
    // A grid seat limits display radius without overwriting the note's own size.
    // Other layout locks (a grouped frame) have an infinite limit.
    locked: HashMap<String, f32>,
    // Board transfers and seat changes invalidate inherited colours on this page.
    tints_dirty: bool,
    engine: Layout,
    settling: Option<Step>,
    layout_interrupted: bool,
}
impl Scene {
    pub fn demo() -> Self {
        let rows: Vec<Record> = serde_json::from_str(EXAMPLE).expect("bundled map fixture");
        let ids: HashMap<_, _> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id.as_str(), i))
            .collect();
        let mut tags: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        let mut manual = Vec::new();
        let mut groups = [0; 4];
        let mut nodes = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            for tag in &r.tags {
                tags.entry(tag).or_default().push(i)
            }
            for link in &r.links {
                if let Some(&j) = ids.get(link.as_str()) {
                    manual.push((i, j))
                }
            }
            let g = match r.group.as_str() {
                "visual" => 0,
                "research" => 1,
                "ideas" => 2,
                _ => 3,
            };
            let j = groups[g];
            groups[g] += 1;
            // The three demo collections are spread out on one comparison surface.
            // This is a fixed fixture layout, not a conversion of workspace coordinates.
            let center = [p(-325., -34.), p(64., -128.), p(353., 86.), p(0., 0.)][g];
            let pos = if g == 3 {
                [p(-210., 231.), p(-34., 196.), p(124., 242.), p(418., -186.)][j]
            } else if j == 0 {
                center
            } else {
                let count = [10, 6, 4][g];
                let angle = std::f32::consts::TAU * (j - 1) as f32 / count as f32;
                center
                    + p(
                        angle.cos() * [179., 147., 149.][g],
                        angle.sin() * [183., 138., 125.][g],
                    )
            };
            let auto_radius = content_radius(r.weight.max(r.plain.encode_utf16().count()));
            nodes.push(Node {
                id: r.id.clone(),
                group: (r.group != "loose").then(|| r.group.clone()),
                title: r.title.clone(),
                plain: r.plain.clone(),
                pos,
                auto_radius,
                r: auto_radius,
                shape: r.shape,
                appearance: Appearance {
                    shape: r.shape,
                    ..Default::default()
                },
                inherited_tint: None,
                color: g,
                selected: false,
                pinned: r.pinned,
                locked: false,
            });
        }
        let tag_sets = tags.into_values().collect::<Vec<_>>();
        Self {
            nodes,
            links: edges(&manual, &tag_sets),
            tag_sets,
            ..Self::default()
        }
    }
    pub fn stress(n: usize) -> Self {
        let side = (n as f32).sqrt().ceil() as usize;
        let mut nodes = Vec::with_capacity(n);
        let mut links = Vec::with_capacity(n * 2);
        for i in 0..n {
            let row = i / side;
            let col = i % side;
            let center = (side as f32 - 1.) * 0.5;
            let auto_radius = content_radius((i * 71) % 480);
            nodes.push(Node {
                id: format!("stress-{i}"),
                group: None,
                title: format!("Запись {}", i + 1),
                plain: format!("Строка {}   ·   Столбец {}", row + 1, col + 1),
                pos: p((col as f32 - center) * 108., (row as f32 - center) * 92.),
                auto_radius,
                r: auto_radius,
                shape: Shape::Circle,
                appearance: Appearance::default(),
                inherited_tint: None,
                color: (row / 10 + col / 10) % 4,
                pinned: false,
                locked: false,
                selected: false,
            });
            if col > 0 {
                links.push(Edge {
                    a: i - 1,
                    b: i,
                    manual: false,
                })
            }
            if row > 0 {
                links.push(Edge {
                    a: i - side,
                    b: i,
                    manual: false,
                })
            }
        }
        Self {
            nodes,
            links,
            ..Self::default()
        }
    }
    pub fn fit(&mut self, viewport: Pos) {
        self.cancel();
        if self.nodes.is_empty() {
            self.camera = Camera::default();
            return;
        }
        let mut lo = p(f32::INFINITY, f32::INFINITY);
        let mut hi = lo * (-1.);
        for n in &self.nodes {
            let d = p(n.r, n.r);
            lo = lo.min(n.pos - d);
            hi = hi.max(n.pos + d)
        }
        self.camera.fit(lo, hi, viewport)
    }
    pub fn radius(&self, n: &Node) -> f32 {
        self.clamp_radius(n, n.r)
    }
    /// Grid seats impose the same limit on previews and committed radii.
    pub fn clamp_radius(&self, n: &Node, radius: f32) -> f32 {
        radius.min(self.locked.get(&n.id).copied().unwrap_or(f32::INFINITY))
    }
    pub fn seated(&self, n: &Node) -> bool {
        self.locked.get(&n.id).is_some_and(|r| r.is_finite())
    }
    pub fn hit(&self, s: Pos) -> Option<usize> {
        let point = self.camera.world(s);
        let mut best = f32::INFINITY;
        let mut result = None;
        let pad = 4. / self.camera.zoom;
        for (i, n) in self.nodes.iter().enumerate() {
            let d = point - n.pos;
            let dist = d.norm2();
            // The sharpest corner is 60°: the padded tip extends at
            // most 2*pad beyond r. A grid can only shrink that radius.
            if dist < best
                && dist <= (n.r + 2. * pad + 0.001).powi(2)
                && n.shape.hit(d, self.radius(n), pad)
            {
                best = dist;
                result = Some(i)
            }
        }
        result
    }
    pub fn visible(&self, size: Pos) -> impl Iterator<Item = (usize, Pos, f32)> + '_ {
        self.visible_at(size, |n| (n.pos, self.radius(n)))
    }
    pub fn visible_at<'a>(
        &'a self,
        size: Pos,
        project: impl Fn(&Node) -> (Pos, f32) + 'a,
    ) -> impl Iterator<Item = (usize, Pos, f32)> + 'a {
        self.nodes.iter().enumerate().filter_map(move |(i, n)| {
            let (at, radius) = project(n);
            let loc = self.camera.screen(at);
            let r = radius * self.camera.zoom;
            (loc.x.abs() <= size.x * 0.5 + r + 75. && loc.y.abs() <= size.y * 0.5 + r + 24.)
                .then_some((i, loc, r))
        })
    }
    pub fn select_all(&mut self, yes: bool) {
        for n in &mut self.nodes {
            n.selected = yes
        }
    }
    pub fn count(&self) -> usize {
        self.nodes.iter().filter(|n| n.selected).count()
    }
    pub fn active(&self) -> bool {
        self.gesture.is_some()
    }
    pub fn marquee(&self) -> Option<(Pos, Pos)> {
        match &self.gesture {
            Some(Gesture::Box { start, end, .. }) if (*start - *end).norm2() >= 16. => {
                Some((start.min(*end), start.max(*end)))
            }
            _ => None,
        }
    }
    pub fn press(&mut self, start: Pos, pan: bool, extend: bool) {
        self.press_on(start, pan, extend, None);
    }
    /// A hit on a *painted* label has the same semantics as its node. Use
    /// the actual pointer for the world-space grab anchor in both cases.
    pub fn press_on(&mut self, start: Pos, pan: bool, extend: bool, label: Option<usize>) {
        self.cancel();
        self.finish_layout();
        if pan {
            self.gesture = Some(Gesture::Pan {
                from: start,
                initial: self.camera,
            });
            return;
        }
        if let Some(i) = label
            .filter(|&i| i < self.nodes.len())
            .or_else(|| self.hit(start))
        {
            if extend {
                self.nodes[i].selected = !self.nodes[i].selected;
                return;
            }
            if !self.nodes[i].selected {
                self.select_all(false);
                self.nodes[i].selected = true
            }
            let before = self
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| {
                    n.selected && (!self.automatic || (!self.nodes[i].pinned && !n.pinned))
                })
                .map(|(j, n)| Edit::new(j, n))
                .collect();
            self.gesture = Some(Gesture::Moving {
                start,
                anchor: self.camera.world(start),
                pressed: self.nodes[i].id.clone(),
                before,
                moved: false,
            });
        } else {
            self.gesture = Some(Gesture::Box {
                start,
                end: start,
                base: self.nodes.iter().map(|n| n.selected).collect(),
                extend,
            });
            if !extend {
                self.select_all(false)
            }
        }
    }
    /// Keep the original world-space grab point under the pointer through zoom changes.
    pub fn wheel(&mut self, at: Pos, delta: Pos, shift: bool) {
        match self.gesture {
            None => self.camera.wheel(at, delta, shift),
            Some(Gesture::Moving { .. }) if !shift => {
                self.drag(at);
                self.camera.wheel(at, delta, false);
            }
            _ => {}
        }
    }
    pub fn drag(&mut self, s: Pos) {
        match &mut self.gesture {
            Some(Gesture::Pan { from, initial }) => {
                self.camera.center = initial.center + (*from - s) * (1. / initial.zoom)
            }
            Some(Gesture::Moving {
                start,
                anchor,
                before,
                moved,
                ..
            }) => {
                *moved |= (s - *start).norm2() >= 16.;
                if *moved {
                    let offset = self.camera.world(s) - *anchor;
                    before.drag(&mut self.nodes, offset);
                }
            }
            Some(Gesture::Box {
                start,
                end,
                base,
                extend,
            }) => {
                *end = s;
                let a = self.camera.world(*start);
                let b = self.camera.world(s);
                let draw = (s - *start).norm2() >= 16.;
                for (n, &old) in self.nodes.iter_mut().zip(base.iter()) {
                    n.selected = (*extend && old)
                        || (draw
                            && n.shape.intersects(
                                n.pos,
                                n.r.min(self.locked.get(&n.id).copied().unwrap_or(f32::INFINITY)),
                                a.min(b),
                                a.max(b),
                            ));
                }
            }
            None => {}
        }
    }
    pub fn release(&mut self, s: Pos) {
        self.drag(s);
        if let Some(Gesture::Moving {
            pressed,
            before,
            moved,
            ..
        }) = self.gesture.take()
        {
            if !moved {
                self.select_all(false);
                if let Some(n) = self.nodes.iter_mut().find(|n| n.id == pressed) {
                    n.selected = true
                }
            } else if before.changed() {
                self.commit_action(before);
            }
        }
    }
    pub fn cancel(&mut self) {
        match self.gesture.take() {
            Some(Gesture::Pan { initial, .. }) => self.camera = initial,
            Some(Gesture::Moving { mut before, .. }) => {
                before.invert(&mut self.nodes);
            }
            Some(Gesture::Box { base, .. }) => {
                for (n, old) in self.nodes.iter_mut().zip(base) {
                    n.selected = old
                }
            }
            None => {}
        }
    }
    pub fn automatic(&self) -> bool {
        self.automatic
    }
    /// Restore the workspace mode without scheduling a layout. Opening
    /// another folder must not move any notes or add history entries.
    pub fn restore_automatic(&mut self, enabled: bool) {
        if enabled != self.automatic {
            self.finish_layout();
            self.automatic = enabled;
        }
    }
    pub fn set_automatic(&mut self, yes: bool) {
        if yes == self.automatic {
            return;
        }
        self.cancel();
        self.finish_layout();
        self.automatic = yes;
        if yes {
            self.commit_action(Step::default())
        }
    }
    pub fn toggle_pins(&mut self) {
        self.cancel();
        self.finish_layout();
        // A grid seat is its own type of pin. Never change the manual
        // preference that the note will have after leaving the grid.
        let value = self
            .nodes
            .iter()
            .any(|n| n.selected && !n.pinned && !self.seated(n));
        let locks = &self.locked;
        let step: Step = self
            .nodes
            .iter_mut()
            .enumerate()
            .filter(|(_, n)| {
                n.selected && n.pinned != value && !locks.get(&n.id).is_some_and(|r| r.is_finite())
            })
            .map(|(i, n)| Edit::pin(i, n, value))
            .collect();
        if step.changed() {
            self.commit_action(step)
        }
    }
    fn commit_action(&mut self, step: Step) {
        if self.automatic {
            self.layout_interrupted = false;
            let mut engine = std::mem::take(&mut self.engine);
            engine.wake(self);
            self.engine = engine;
            if self.engine.active() {
                self.settling = Some(step.with_neighbours(&self.nodes));
                return;
            }
        }
        self.history.record(step)
    }
    pub fn settling(&self) -> bool {
        self.settling.is_some()
    }
    pub fn finish_layout(&mut self) {
        if let Some(step) = self.settling.take() {
            self.engine.stop();
            self.history.record(step);
        }
    }
    /// Each run is one transaction, including intermediate frames interrupted
    /// by switching maps, a new pointer gesture or an undo command.
    pub fn tick(&mut self, dt: f32) -> bool {
        let Some(mut pending) = self.settling.take() else {
            return false;
        };
        if !pending.is_current(&self.nodes) {
            self.layout_interrupted = true;
            self.engine.stop();
            self.history.record(pending);
            return false;
        }
        let mut engine = std::mem::take(&mut self.engine);
        let active = engine.step(self, dt);
        self.engine = engine;
        pending.after_tick(&self.nodes);
        if active {
            self.settling = Some(pending);
        } else {
            self.engine.stop();
            self.history.record(pending);
        }
        active
    }
    pub fn history(&mut self, redo: bool) -> HistoryResult {
        self.cancel();
        self.finish_layout();
        self.history.apply(&mut self.nodes, redo)
    }
    pub fn can_undo(&self) -> bool {
        self.settling.as_ref().is_some_and(Step::changed) || self.history.can_undo()
    }
    pub fn can_redo(&self) -> bool {
        !self.settling.as_ref().is_some_and(Step::changed) && self.history.can_redo()
    }
}
