//! Folder projection of Videron's built-in demo. Only geometry and directed
//! cross-map links are stored separately from the flat demo.
use crate::{EXAMPLE, Pos, Record, Scene, board::FrameGroup, edges, grid::Grid, ink::Ink, p};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub pinned: bool,
    pub pos: Pos,
    pub title: String,
    pub target: usize,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CrossLink {
    pub from: String,
    pub to: String,
    pub target: usize,
}

#[derive(Default)]
pub struct FolderMap {
    /// A legacy folder needs its stacked notes checked only on first open.
    pub layout_prepared: bool,
    /// Empty only for the root of the folder workspace.
    pub id: String,
    pub frames: Vec<FrameGroup>,
    /// Back to front. Selecting artwork must not change its paint order.
    pub ink: Vec<Ink>,
    pub selected_ink: HashSet<u64>,
    pub grids: Vec<Grid>,
    pub color: Option<u32>,
    pub title: String,
    pub scene: Scene,
    pub markers: Vec<Marker>,
    pub outgoing: Vec<CrossLink>,
}

impl FolderMap {
    /// Only for an unseen map. An explicit fit must still show the full board.
    pub fn fit_initial(&mut self, viewport: Pos) {
        self.fit(viewport);
        if self.scene.camera.zoom >= 0.38 || viewport.x <= 0. || viewport.y <= 0. {
            return;
        }

        // A large grid can dwarf the loose notes next to it. Prefer those
        // notes when present, otherwise open at the first row and column.
        let loose = self.scene.nodes.iter().filter(|n| !self.scene.seated(n));
        if let Some(grid) = self.grids.first()
            && loose.clone().next().is_none()
        {
            let span = p(
                grid.cols as f32 * grid.step.x,
                grid.rows as f32 * grid.step.y,
            );
            let heading = if grid.stages.is_empty() { 84_f32 } else { 122. };
            let top = heading.min(viewport.y * 0.4).max(viewport.y * 0.14);
            let usable = p(viewport.x * 0.78, (viewport.y * 0.86 - top).max(1.));
            let zoom = (usable.x / span.x).min(usable.y / span.y).clamp(0.65, 1.12);
            let start = grid.position(0) - grid.step * 0.5;
            let visible = (usable * (1. / zoom)).min(span).max(grid.step);
            self.scene.camera.zoom = zoom;
            self.scene.camera.center =
                start + visible * 0.5 - p(0., (top - viewport.y * 0.14) * 0.5 / zoom);
            return;
        }

        // Leave artwork-only maps alone. For far-apart clusters the midpoint
        // may be entirely blank, so anchor the view to a real note or folder.
        let objects = loose
            .map(|n| (n.pos, p(n.r, n.r)))
            .chain(self.markers.iter().map(|m| (m.pos, p(32., 34.))));
        let mut lo = p(f32::INFINITY, f32::INFINITY);
        let mut hi = lo * -1.;
        for (at, half) in objects.clone() {
            lo = lo.min(at - half);
            hi = hi.max(at + half);
        }
        if !lo.x.is_finite() {
            return;
        }
        let center = (lo + hi) * 0.5;
        let span = hi - lo;
        let zoom = (viewport.x * 0.72 / span.x.max(1.)).min(viewport.y * 0.68 / span.y.max(1.));
        if zoom >= 0.38 {
            self.scene.camera.center = center;
            self.scene.camera.zoom = zoom.min(1.25);
        } else if let Some((at, _)) =
            objects.min_by(|(a, _), (b, _)| (*a - center).norm2().total_cmp(&(*b - center).norm2()))
        {
            self.scene.camera.center = at;
            self.scene.camera.zoom = 0.84;
        }
    }

    /// Fit all visible objects, including grids and empty folder tiles.
    pub fn fit(&mut self, viewport: Pos) {
        if self.markers.is_empty()
            && self.grids.is_empty()
            && self.frames.is_empty()
            && self.ink.is_empty()
        {
            self.scene.fit(viewport);
            return;
        }
        self.scene.cancel();
        let mut lo = p(f32::INFINITY, f32::INFINITY);
        let mut hi = lo * -1.;
        let mut include = |at: Pos, half: Pos| {
            lo = lo.min(at - half);
            hi = hi.max(at + half);
        };
        for node in &self.scene.nodes {
            include(node.pos, p(node.r, node.r));
        }
        // The extra vertical margin is for the tile's name below the icon.
        for marker in &self.markers {
            include(marker.pos + p(0., 10.), p(32., 34.));
        }
        for grid in &self.grids {
            include(
                grid.center,
                p(
                    grid.cols as f32 * grid.step.x,
                    grid.rows as f32 * grid.step.y,
                ) * 0.5,
            );
        }
        for ink in &self.ink {
            let (lo, hi) = ink.bounds();
            include(lo, Pos::default());
            include(hi, Pos::default());
        }
        for (_, a, b) in self.frame_bounds() {
            include(a, Pos::default());
            include(b, Pos::default());
        }
        if lo.x.is_finite() {
            self.scene.camera.fit(lo, hi, viewport);
            // After a group transfer the fixed toolbar extends 106px
            // below the header. Reserve room for it and the edge captions
            // without moving the group in world space. On short panes
            // cap the margins so the content remains usable.
            // Drawing-only folders have no note captions. Keep them centred.
            let artwork = !self.selected_ink.is_empty() && !self.scene.nodes.is_empty();
            if artwork || !self.grids.is_empty() {
                let cam = &mut self.scene.camera;
                let top: f32 = if artwork {
                    140.
                } else if self.grids.iter().any(|g| !g.stages.is_empty()) {
                    122.
                } else {
                    84.
                };
                let top = top.min(viewport.y * 0.4);
                let bottom = if artwork {
                    92_f32.min(viewport.y * 0.22)
                } else {
                    22.
                };
                let height = (hi.y - lo.y).max(1.);
                cam.zoom = cam
                    .zoom
                    .min(((viewport.y - top - bottom) / height).max(0.04));
                let shift = (top - (viewport.y - height * cam.zoom) * 0.5).max(0.);
                cam.center.y -= shift / cam.zoom;
            }
        } else {
            self.scene.camera = Default::default();
        }
    }
}

#[derive(Deserialize)]
struct Fixture {
    title: String,
    folders: Vec<Folder>,
    positions: HashMap<String, [f32; 2]>,
    outgoing: Vec<[String; 2]>,
}

#[derive(Deserialize)]
struct Folder {
    id: String,
    title: String,
    x: f32,
    y: f32,
}

/// A folder-only edit can change the badges without changing any note indices.
pub(crate) fn update_counts(maps: &mut [FolderMap]) {
    let counts: Vec<_> = maps
        .iter()
        .map(|m| m.scene.nodes.len() + m.markers.len())
        .collect();
    for marker in maps.iter_mut().flat_map(|m| &mut m.markers) {
        marker.count = counts.get(marker.target).copied().unwrap_or_default();
    }
}

/// Persistent graph of note IDs. Scene indices are always derived from it.
/// A manual link can become local, then cross a folder boundary again.
/// An undirected scene edge alone would lose the direction in that case.
#[derive(Default)]
pub struct Projection {
    manual: Vec<[String; 2]>,
    tags: Vec<Vec<String>>,
}

impl Projection {
    pub(crate) fn from_workspace(
        manual: Vec<[String; 2]>,
        tags: BTreeMap<String, Vec<String>>,
    ) -> Self {
        Self {
            manual,
            tags: tags.into_values().collect(),
        }
    }

    pub fn demo() -> Self {
        let records: Vec<Record> = serde_json::from_str(EXAMPLE).expect("bundled map fixture");
        let mut manual = Vec::new();
        let mut tags = BTreeMap::<String, Vec<String>>::new();
        for record in records {
            for target in record.links {
                manual.push([record.id.clone(), target]);
            }
            for tag in record.tags {
                tags.entry(tag).or_default().push(record.id.clone());
            }
        }
        Self::from_workspace(manual, tags)
    }

    /// Call after committing or undoing a structural change. The caller
    /// stops gestures before editing membership. Cameras, positions, note
    /// bodies, selection, and per-scene history belong to the live maps.
    pub fn rebuild(&self, maps: &mut [FolderMap]) {
        update_counts(maps);
        let pages = maps.len();
        let mut slots = HashMap::with_capacity(maps.iter().map(|m| m.scene.nodes.len()).sum());
        for (index, map) in maps.iter_mut().enumerate() {
            for (slot, node) in map.scene.nodes.iter_mut().enumerate() {
                if index == 0 {
                    node.group = None
                } else if node.group.as_ref() != Some(&map.id) {
                    node.group = Some(map.id.clone())
                }
                slots.insert(node.id.as_str(), (index, slot));
            }
        }
        let mut manual = vec![Vec::new(); pages];
        let mut outgoing = vec![Vec::new(); pages];
        for [from, to] in &self.manual {
            let (Some(&(source, a)), Some(&(target, b))) =
                (slots.get(from.as_str()), slots.get(to.as_str()))
            else {
                continue;
            };
            if source == target {
                manual[source].push((a, b));
            } else {
                outgoing[source].push(CrossLink {
                    from: from.clone(),
                    to: to.clone(),
                    target,
                });
            }
        }
        // Keep the original member order, including for large tags which
        // form a ring. Apply the clique/ring threshold separately per map.
        let mut tags = vec![BTreeMap::<usize, Vec<usize>>::new(); pages];
        for (tag, members) in self.tags.iter().enumerate() {
            for id in members {
                if let Some(&(owner, slot)) = slots.get(id.as_str()) {
                    tags[owner].entry(tag).or_default().push(slot);
                }
            }
        }
        for (index, map) in maps.iter_mut().enumerate() {
            map.scene.tag_sets = std::mem::take(&mut tags[index]).into_values().collect();
            map.scene.links = edges(&manual[index], &map.scene.tag_sets);
            map.outgoing = std::mem::take(&mut outgoing[index]);
        }
    }
}

/// Map 0 owns the four loose notes and the three markers. Each note belongs
/// to just one scene, with its own camera and selection. Undo spans maps.
pub fn demo() -> Vec<FolderMap> {
    let source: Fixture = serde_json::from_str(include_str!("../fixtures/folders.json"))
        .expect("bundled folder fixture");
    let mut maps = vec![FolderMap {
        title: source.title,
        ..Default::default()
    }];
    let mut targets = HashMap::new();
    for folder in source.folders {
        let target = maps.len();
        targets.insert(folder.id.clone(), target);
        maps[0].markers.push(Marker {
            pinned: false,
            pos: p(folder.x, folder.y),
            title: folder.title.clone(),
            target,
            count: 0,
        });
        maps.push(FolderMap {
            layout_prepared: true,
            id: folder.id,
            title: folder.title,
            ..Default::default()
        });
    }

    for mut node in Scene::demo().nodes {
        let [x, y] = source.positions[&node.id];
        node.pos = p(x, y);
        let index = node.group.as_ref().map_or(0, |id| targets[id]);
        maps[index].scene.nodes.push(node);
    }
    Projection::demo().rebuild(&mut maps);
    // Compare the initial cross-map links with the original JS projection.
    debug_assert_eq!(
        maps.iter()
            .flat_map(|m| &m.outgoing)
            .map(|link| [link.from.clone(), link.to.clone()])
            .collect::<Vec<_>>(),
        source.outgoing
    );
    maps
}
