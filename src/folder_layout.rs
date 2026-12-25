//! Pure, page-local placement. A plan uses indices only until the board
//! commits the move. No child scene, document, draw order or selection changes.
use crate::{Pos, folders::FolderMap, p};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

const CAPTION: f32 = 26.;
const GAP: f32 = 16.;
const MIN_WIDTH: f32 = 132.;
const MIN_HEIGHT: f32 = 44.;
// Workspace coordinates must remain writable, even at the edge of a map.
const LIMIT: f32 = 16_777_216.;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Mode {
    Arrange,
    Separate,
}

#[derive(Default, Debug, PartialEq)]
pub struct Plan {
    pub notes: Vec<(usize, Pos)>,
    pub markers: Vec<(usize, Pos)>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.markers.is_empty()
    }
}

// Node.group identifies the containing folder, not a frame.
pub(crate) fn fixed_ids(map: &FolderMap) -> HashSet<&str> {
    map.scene
        .nodes
        .iter()
        .filter(|n| n.pinned)
        .map(|n| n.id.as_str())
        .chain(
            map.frames
                .iter()
                .flat_map(|f| f.members.iter().map(String::as_str)),
        )
        .chain(
            map.grids
                .iter()
                .flat_map(|g| g.slots.iter().flatten().map(String::as_str)),
        )
        .collect()
}

pub fn plan(map: &FolderMap, mode: Mode) -> Plan {
    let fixed = fixed_ids(map);
    match mode {
        Mode::Arrange => arrange(map, false, |_, n| fixed.contains(n.id.as_str())),
        Mode::Separate => separate(map, &fixed),
    }
}

#[derive(Clone, Copy)]
struct Rect {
    lo: Pos,
    hi: Pos,
}

impl Rect {
    fn item(center: Pos, size: Pos) -> Self {
        Self {
            lo: center - size * 0.5,
            hi: center + size * 0.5 + p(0., CAPTION),
        }
    }

    fn extend(&mut self, r: Self) {
        self.lo = self.lo.min(r.lo);
        self.hi = self.hi.max(r.hi);
    }

    fn contains(&self, point: Pos) -> bool {
        self.lo.x < point.x && point.x < self.hi.x && self.lo.y < point.y && point.y < self.hi.y
    }

    // Turn overlap of two rectangles into a point-in-rectangle test.
    fn forbidden(self, block: Rect) -> Self {
        Self {
            lo: self.lo - block.hi - p(GAP, GAP),
            hi: self.hi - block.lo + p(GAP, GAP),
        }
    }
}

fn artwork(map: &FolderMap) -> Vec<Rect> {
    let mut boxes = Vec::new();
    for ink in &map.ink {
        let (lo, hi) = ink.bounds();
        boxes.push(Rect { lo, hi });
    }
    for grid in &map.grids {
        let half = p(
            grid.step.x * grid.cols as f32,
            grid.step.y * grid.rows as f32,
        ) * 0.5;
        let header = if grid.is_track() { 64. } else { 22. };
        boxes.push(Rect {
            lo: grid.center - half - p(0., header),
            hi: grid.center + half + p(0., CAPTION),
        });
    }
    boxes.extend(map.frame_bounds().map(|(_, lo, hi)| Rect { lo, hi }));
    boxes
}

// Find the nearest point outside the union of open intervals. The endpoints
// are valid, since each interval already includes the caption and gutter.
fn clear_axis(mut intervals: Vec<(f32, f32)>, at: f32, limit: f32) -> Option<f32> {
    intervals.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut left = at;
    let mut right = at;
    for &(lo, hi) in &intervals {
        if lo < right && right < hi {
            right = hi;
        }
    }
    for &(lo, hi) in intervals.iter().rev() {
        if lo < left && left < hi {
            left = lo;
        }
    }
    if left >= -limit && (at - left < right - at || right > limit) {
        Some(left)
    } else {
        (right <= limit).then_some(right)
    }
}

fn clear_center(avoid: &[Rect], origin: Pos, limit: Pos) -> Option<Pos> {
    let mut horizontal = Vec::new();
    let mut vertical = Vec::new();
    for r in avoid {
        if r.lo.y < origin.y && origin.y < r.hi.y {
            horizontal.push((r.lo.x, r.hi.x));
        }
        if r.lo.x < origin.x && origin.x < r.hi.x {
            vertical.push((r.lo.y, r.hi.y));
        }
    }
    let x = clear_axis(horizontal, origin.x, limit.x);
    let y = clear_axis(vertical, origin.y, limit.y);
    match (x, y) {
        (Some(x), Some(y)) if (y - origin.y).abs() < (x - origin.x).abs() => Some(p(origin.x, y)),
        (Some(x), _) => Some(p(x, origin.y)),
        (_, Some(y)) => Some(p(origin.x, y)),
        _ => None,
    }
}

// Normalize once per visible label, not at every comparison. The tile view
// and the explicit map arrangement use the same order.
pub(crate) fn sort_name(label: &str) -> String {
    let lower = label.to_lowercase();
    if lower.contains('ё') {
        lower.replace('ё', "е")
    } else {
        lower
    }
}

// Compare digit runs by significant length and bytes. Never parse note
// titles into integers and keep original order for equivalent names.
pub(crate) fn natural(mut a: &str, mut b: &str) -> Ordering {
    fn number<'a>(s: &mut &'a str) -> &'a str {
        let n = s.bytes().take_while(u8::is_ascii_digit).count();
        let (digits, rest) = s.split_at(n);
        *s = rest;
        digits.trim_start_matches('0')
    }
    // The Rust client's current interface locale is Russian.
    let key = |c: char| {
        (
            if ('а'..='я').contains(&c) {
                1
            } else if c.is_alphabetic() {
                2
            } else {
                0
            },
            c,
        )
    };
    while let (Some(x), Some(y)) = (a.chars().next(), b.chars().next()) {
        let order = if x.is_ascii_digit() && y.is_ascii_digit() {
            let n = number(&mut a);
            let m = number(&mut b);
            n.len().cmp(&m.len()).then_with(|| n.cmp(m))
        } else {
            a = &a[x.len_utf8()..];
            b = &b[y.len_utf8()..];
            key(x).cmp(&key(y))
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    a.len().cmp(&b.len())
}

struct Row {
    note: bool,
    index: usize,
    name: String,
    pos: Pos,
}

/// Use the same collision and caption bounds as Arrange, but only move
/// the released notes. Their old cells no longer cap their displayed radii.
pub(crate) fn release(map: &FolderMap, nodes: &HashSet<usize>) -> Plan {
    arrange(map, true, |i, _| !nodes.contains(&i))
}

fn arrange(map: &FolderMap, releasing: bool, fixed: impl Fn(usize, &crate::Node) -> bool) -> Plan {
    let mut rows = Vec::new();
    let mut boxes = artwork(map);
    let mut size = p(MIN_WIDTH, MIN_HEIGHT);
    let mut add = |note, index, label: &str, pos, dimensions: Pos, immovable| {
        if immovable {
            boxes.push(Rect::item(pos, dimensions));
        } else {
            size = size.max(p(dimensions.x.ceil(), dimensions.y.ceil()));
            rows.push(Row {
                note,
                index,
                pos,
                name: sort_name(label),
            });
        }
    };
    for (i, marker) in map.markers.iter().enumerate() {
        add(
            false,
            i,
            &marker.title,
            marker.pos,
            p(MIN_WIDTH, MIN_HEIGHT),
            releasing || marker.pinned,
        );
    }
    for (i, node) in map.scene.nodes.iter().enumerate() {
        let immovable = fixed(i, node);
        let d = 2.
            * if releasing && !immovable {
                node.r
            } else {
                map.scene.radius(node)
            };
        let label = if node.locked { "" } else { &node.title };
        add(true, i, label, node.pos, p(MIN_WIDTH.max(d), d), immovable);
    }
    if rows.is_empty() {
        return Plan::default();
    }
    rows.sort_by(|a, b| a.note.cmp(&b.note).then_with(|| natural(&a.name, &b.name)));
    let step = size + p(GAP, GAP + CAPTION);
    let cols = rows.len().min(
        ((rows.len() as f64 * 1.5 * step.y as f64 / step.x as f64)
            .sqrt()
            .ceil() as usize)
            .max(1),
    );
    let span = p(
        (cols - 1) as f32 * step.x,
        ((rows.len() - 1) / cols) as f32 * step.y,
    );
    let offset = |i: usize| p((i % cols) as f32 * step.x, (i / cols) as f32 * step.y);
    // If these are already the exact rows produced below, keep the first
    // position. Recomputing a midpoint from two differently rounded f32
    // extremes can shift it by one ULP and generate a spurious undo entry.
    if boxes.is_empty()
        && rows
            .iter()
            .enumerate()
            .all(|(i, row)| rows[0].pos + offset(i) == row.pos)
    {
        return Plan::default();
    }
    let half = span * 0.5;
    let limit = p(LIMIT, LIMIT) - half;
    if limit.x < 0. || limit.y < 0. {
        return Plan::default();
    }
    // Keep released notes close to their old cells even when a distant
    // marker extends the map. A full arrangement centres on fixed artwork.
    let mut center = if boxes.is_empty() || releasing {
        let mut bounds = Rect {
            lo: rows[0].pos,
            hi: rows[0].pos,
        };
        for row in &rows {
            bounds.extend(Rect {
                lo: row.pos,
                hi: row.pos,
            });
        }
        (bounds.lo + bounds.hi) * 0.5
    } else {
        let mut bounds = boxes[0];
        for b in &boxes {
            bounds.extend(*b);
        }
        (bounds.lo + bounds.hi - p(0., CAPTION)) * 0.5
    };
    let block = Rect::item(p(0., 0.), span + size);
    for b in &mut boxes {
        *b = b.forbidden(block);
    }
    center = center.max(limit * -1.).min(limit);
    let Some(center) = clear_center(&boxes, center, limit) else {
        return Plan::default();
    };
    let mut plan = Plan::default();
    let start = center - half;
    for (i, row) in rows.iter().enumerate() {
        let pos = start + offset(i);
        if row.pos != pos {
            let target = if row.note {
                &mut plan.notes
            } else {
                &mut plan.markers
            };
            target.push((row.index, pos));
        }
    }
    plan
}

// Preserve deliberate near-overlaps. A stack is a set of equal map
// coordinates, including +0 and -0, independent of screen zoom.
fn key(pos: Pos) -> (u32, u32) {
    ((pos.x + 0.).to_bits(), (pos.y + 0.).to_bits())
}

fn stacked<'a>(map: &'a FolderMap, fixed: &'a HashSet<&str>) -> impl Iterator<Item = usize> + 'a {
    let nodes = &map.scene.nodes;
    let mut taken: HashSet<_> = nodes
        .iter()
        .filter(|n| fixed.contains(n.id.as_str()))
        .map(|n| key(n.pos))
        .collect();
    nodes.iter().enumerate().filter_map(move |(i, n)| {
        (!fixed.contains(n.id.as_str()) && !taken.insert(key(n.pos))).then_some(i)
    })
}

/// Cheap menu check. No artwork traversal or destination search.
pub fn has_stacks(map: &FolderMap) -> bool {
    let fixed = fixed_ids(map);
    stacked(map, &fixed).next().is_some()
}

// Square rings in the original clockwise order. Keep one cursor per stack
// instead of rescanning all previous placements for each duplicate.
#[derive(Default)]
struct Rings {
    radius: i32,
    index: i32,
}

impl Rings {
    fn next(&mut self) -> Pos {
        if self.index == 8 * self.radius {
            self.index = 0;
            self.radius += 1;
        }
        let r = self.radius;
        let side = self.index / (2 * r);
        let i = self.index % (2 * r) - r;
        self.index += 1;
        let (x, y) = match side {
            0 => (r, i),
            1 => (-i, r),
            2 => (-r, -i),
            _ => (i, -r),
        };
        p(x as f32, y as f32)
    }
}

// One conservative footprint per occupied cell, including the space below
// the icon for its label. Coalescing a stack keeps neighbour lookups O(1)
// even for thousands of notes at the same point.
struct Seats {
    pitch: f32,
    item: Rect,
    cells: HashMap<(i32, i32), Rect>,
}

impl Seats {
    fn cell(&self, pos: Pos) -> (i32, i32) {
        let grid = |x: f32| (x / self.pitch + 0.5).floor() as i32;
        (grid(pos.x), grid(pos.y))
    }

    fn reserve(&mut self, pos: Pos, size: Pos) {
        let avoid = Rect::item(pos, size).forbidden(self.item);
        self.cells
            .entry(self.cell(pos))
            .and_modify(|r| r.extend(avoid))
            .or_insert(avoid);
    }

    fn available(&self, pos: Pos) -> bool {
        let (x, y) = self.cell(pos);
        // No reserved footprint extends more than one pitch from its
        // centre. Check neighbours too, especially across a cell boundary.
        for j in y - 1..=y + 1 {
            for i in x - 1..=x + 1 {
                if let Some(r) = self.cells.get(&(i, j))
                    && ((i, j) == (x, y) || r.contains(pos))
                {
                    return false;
                }
            }
        }
        true
    }
}

fn separate(map: &FolderMap, fixed: &HashSet<&str>) -> Plan {
    let mut duplicates = stacked(map, fixed).peekable();
    if duplicates.peek().is_none() {
        return Plan::default();
    }
    let nodes = &map.scene.nodes;
    let diameter = nodes
        .iter()
        .map(|n| map.scene.radius(n) * 2.)
        .fold(0., f32::max);
    // Keep the original 110-unit pitch for ordinary stacks. Only expand
    // when a large note and its caption would overlap the following row.
    let pitch = 110f32.max(diameter.ceil() + CAPTION + GAP);
    let footprint = |diameter: f32| p((110. - GAP).max(diameter), diameter);
    let mut seats = Seats {
        pitch,
        item: Rect::item(p(0., 0.), footprint(diameter)),
        cells: HashMap::new(),
    };
    for n in nodes {
        seats.reserve(n.pos, footprint(map.scene.radius(n) * 2.));
    }
    for m in &map.markers {
        seats.reserve(m.pos, footprint(MIN_HEIGHT));
    }
    let mut avoid = artwork(map);
    let item = Rect::item(p(0., 0.), p(MIN_WIDTH.max(diameter), diameter));
    for r in &mut avoid {
        *r = r.forbidden(item);
    }
    let mut cursors = HashMap::new();
    let mut plan = Plan::default();
    for index in duplicates {
        let pos = nodes[index].pos;
        let (origin, rings) = cursors.entry(key(pos)).or_insert_with(|| {
            // An imported stack may be inside a very large grid or drawing.
            // Jump out in one step rather than visiting each cell of its area.
            (
                clear_center(&avoid, pos, p(LIMIT, LIMIT)).unwrap_or(pos),
                Rings::default(),
            )
        });
        // A corrupt drawing can cover the entire writable map. Keep that
        // failure bounded and never hand a half-repaired plan to the board.
        let mut budget = 32 * (seats.cells.len() + 128);
        let dest = loop {
            if budget == 0 {
                return Plan::default();
            }
            budget -= 1;
            let at = *origin + rings.next() * pitch;
            if at.x.abs() <= LIMIT
                && at.y.abs() <= LIMIT
                && seats.available(at)
                && !avoid.iter().any(|r| r.contains(at))
            {
                break at;
            }
        };
        seats.reserve(dest, footprint(map.scene.radius(&nodes[index]) * 2.));
        plan.notes.push((index, dest));
    }
    plan
}
