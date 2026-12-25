//! Folder map operations. All page indices are relative to the folder root.
//!
//! Start with [Board::run] in commands.rs. Work on small Page snapshots,
//! validate both ends in transaction.rs, then commit a single history step.
//! History holds layout data only. Read live notes by ID to preserve edits.
//! Specialized operations (pins, stages, appearance) check only the fields
//! they own so unrelated changes do not prevent undo.
use crate::{
    Appearance, Node, Pos,
    folders::{FolderMap, Marker, Projection, update_counts},
    grid::Grid,
    ink::Ink,
    p,
};
use std::collections::{HashMap, HashSet, VecDeque};

#[path = "board_batch.rs"]
mod batch;
#[path = "board_delete.rs"]
mod deletion;
mod folder_arrange;
pub(crate) mod legacy_seats;
mod pins;
mod placement;
mod replay;
use placement::GridTarget;

mod commands;
mod frames;
mod grids;
mod history;
mod page;
mod stages;
mod transaction;
mod transfer;
use commands::Rename;
pub use frames::{FrameGroup, expand_selection, frame_at};
use history::AppearanceEdit;
use stages::StageEdit;
pub use stages::stage_plan;
use transfer::half_grid;
pub const HISTORY_LIMIT: usize = 20;

pub type Result<T> = std::result::Result<T, &'static str>;
const STALE: &str = "Карта изменилась. Действие отменено";
pub const GROUP_GRID: &str = "В сетку можно переносить только отдельные заметки";
pub const FULL: &str = "Недостаточно свободных мест в сетке";
pub const FULL_STAGE: &str = "В этапе недостаточно свободных мест";

pub fn folder_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("Введите название папки");
    }
    if raw.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'])
        || name.contains(char::is_control)
    {
        return Err("Название должно занимать одну строку");
    }
    if name.chars().count() > 80 {
        return Err("В названии папки может быть до 80 символов");
    }
    Ok(name.to_owned())
}

/// Keep names compatible with the legacy JavaScript grid format.
pub fn grid_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if raw.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'])
        || name.contains(char::is_control)
    {
        return Err("Название должно занимать одну строку");
    }
    if name.encode_utf16().count() > 80 {
        return Err("В названии может быть до 80 символов");
    }
    Ok(name.to_owned())
}

pub fn stage_name(raw: &str) -> Result<String> {
    let name = grid_name(raw)?;
    if name.is_empty() {
        return Err("Введите название этапа");
    }
    Ok(name)
}

pub fn parent(maps: &[FolderMap], child: usize) -> Option<usize> {
    maps.iter()
        .position(|map| map.markers.iter().any(|m| m.target == child))
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DropAt {
    Free(Pos),
    Folder(usize),
    Slot(u64, usize),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapItem {
    Note(String),
    Ink(u64),
    Folder(usize),
}
#[derive(Clone, Copy, Debug)]
pub enum GridPlacement {
    Near(Pos),
    FirstSeat(Pos),
}

#[derive(Clone, Debug)]
pub struct GridSettings {
    pub title: String,
    pub color: Option<u32>,
    pub cols: usize,
    pub rows: usize,
    pub step: Pos,
}

impl GridSettings {
    // All changes are made on the working copy of the page, so failure
    // leaves both the layout and the undo stack untouched.
    fn apply(self, g: &mut Grid) -> Result<()> {
        if !(1..=100).contains(&self.cols) || !(1..=100).contains(&self.rows) {
            return Err("Введите целое число от 1 до 100");
        }
        if self.color.is_some_and(|c| c > 0xffffff) {
            return Err(STALE);
        }
        if !g.stages.is_empty() && self.cols != g.cols {
            return Err("Дорожку можно изменить только по высоте");
        }
        g.title = grid_name(&self.title)?;
        g.color = self.color;
        if !g.resize(self.cols, self.rows) {
            return Err(if g.stages.is_empty() {
                FULL
            } else {
                FULL_STAGE
            });
        }
        if !g.set_step(self.step) {
            return Err("Шаг от 24 до 320");
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub enum Command {
    Draw(Ink),
    ReplaceInk(Vec<Ink>),
    DeleteInk,
    /// One keyboard step on a free folder map. The target can be just
    /// the focused object, without changing the persistent selection.
    Nudge(Vec<MapItem>, Pos),
    Group,
    Ungroup,
    Move {
        target: DropAt,
        leader: Option<String>,
    },
    /// Move one note by ID, ignoring any unrelated map selection. A blank
    /// seat releases it onto the destination map, together with its frame.
    PlaceNote {
        id: String,
        page: usize,
        seat: Option<(u64, usize)>,
    },
    SetStage {
        notes: Vec<String>,
        page: usize,
        grid: u64,
        column: usize,
    },
    Grid {
        center: Pos,
        cols: usize,
        rows: usize,
    },
    Track {
        center: Pos,
        title: String,
        stages: Vec<String>,
        rows: usize,
    },
    CreateGrid(GridPlacement, GridSettings),
    ConfigureGrid(u64, GridSettings),
    RenameGrid(u64, String),
    RenameStage(u64, usize, String),
    InsertStage(u64, usize, String),
    DeleteStage(u64, usize, Option<usize>),
    Resize(u64, usize, usize),
    MoveStage(u64, usize, usize),
    Spacing(u64, Pos),
    ShiftGrid(u64, Pos),
    RemoveGrid(u64),
    Folder(usize, Pos),
    Rename(usize, String),
    EditFolder(usize, String, u32),
    MoveFolder(usize, DropAt),
    Unpack(usize),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    pub page: usize,
    pub grid: Option<u64>,
}
impl Outcome {
    fn page(page: usize) -> Self {
        Self { page, grid: None }
    }
}

// Layout commands must never restore old note bodies, passwords, titles,
// cameras, text histories or stroke contents.
#[derive(Clone, Debug, PartialEq)]
struct Item {
    id: String,
    pos: Pos,
    r: f32,
    // Ownership and pin travel together, including during batch transfers.
    pinned: bool,
}
// A move remembers only placement. Only explicit draw/edit/delete steps
// keep payloads, and only for the strokes they actually change.
#[derive(Clone, Debug, PartialEq)]
struct Art {
    id: u64,
    origin: Pos,
    payload: Option<Box<Ink>>,
}
impl Art {
    fn read(item: &Ink) -> Self {
        Self {
            id: item.id,
            origin: item.origin,
            payload: None,
        }
    }
    fn edit(item: Ink) -> Self {
        Self {
            id: item.id,
            origin: item.origin,
            payload: Some(Box::new(item)),
        }
    }
}
// A folder's current title belongs to its map. An unrelated move must
// neither depend on the title nor bring back a stale copy of it.
#[derive(Clone, Debug, PartialEq)]
struct Tile {
    target: usize,
    id: String,
    pos: Pos,
    pinned: bool,
}
#[derive(Clone, Debug, PartialEq)]
struct Page {
    index: usize,
    id: String,
    nodes: Vec<Item>,
    markers: Vec<Tile>,
    grids: Vec<Grid>,
    frames: Vec<FrameGroup>,
    ink: Vec<Art>,
    selected_ink: HashSet<u64>,
    selected: HashSet<String>,
}
// Deleted folders keep their slot for undo. A valid
// branch must reach the root, even when the drop skips several levels.
fn owners(maps: &[FolderMap]) -> Result<Vec<Option<usize>>> {
    let mut owners = vec![None; maps.len()];
    for (index, map) in maps.iter().enumerate() {
        for marker in &map.markers {
            if marker.target == 0
                || owners
                    .get_mut(marker.target)
                    .ok_or(STALE)?
                    .replace(index)
                    .is_some()
            {
                return Err(STALE);
            }
        }
    }
    Ok(owners)
}

fn attached(owners: &[Option<usize>], mut index: usize) -> bool {
    for _ in 0..owners.len() {
        if index == 0 {
            return true;
        }
        let Some(&Some(next)) = owners.get(index) else {
            return false;
        };
        index = next;
    }
    false
}

// Compress validated paths so checking a large selection spanning many
// levels doesn't walk the same branches once per affected map.
fn attached_batch(
    mut parents: Vec<Option<usize>>,
    pages: impl Iterator<Item = usize>,
    allow_empty: bool,
) -> bool {
    let mut path = Vec::new();
    for mut page in pages {
        if allow_empty && parents.get(page) == Some(&None) {
            continue;
        }
        while page != 0 {
            path.push(page);
            let Some(parent) = parents.get_mut(page).and_then(Option::take) else {
                return false;
            };
            page = parent;
        }
        for visited in path.drain(..) {
            parents[visited] = Some(0);
        }
    }
    true
}

enum Step {
    Delete {
        deletion: deletion::Deletion,
        batch: bool,
    },
    Batch(Box<batch::Batch>),
    Pins(pins::PinEdit),
    Stage(StageEdit),
    Appearance(AppearanceEdit),
    Arrange(folder_arrange::Arrangement),
    Layout(Change),
    Placement {
        id: String,
        serial: u64,
        change: Change,
    },
    Rename(Rename),
    Link {
        added: bool,
        from: String,
        to: String,
        page: usize,
    },
}
struct Change {
    from: Vec<Page>,
    to: Vec<Page>,
    before: Outcome,
    after: Outcome,
}
pub(crate) fn update_locks(m: &mut FolderMap) {
    m.scene.locked = m
        .grids
        .iter()
        .flat_map(|g| {
            g.slots
                .iter()
                .flatten()
                .map(move |id| (id.clone(), g.radius_limit()))
        })
        .chain(
            m.frames
                .iter()
                .flat_map(|f| f.members.iter().map(|id| (id.clone(), f32::INFINITY))),
        )
        .collect();
}

/// Identifies a single rejected undo. The UI may still have a click pending
/// after a retry, an edit, or even a switch to another workspace.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct UndoConflict(u64);

pub struct Board {
    graph: Projection,
    pub(crate) legacy_seats: legacy_seats::Parents,
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    undo_conflict: Option<UndoConflict>,
    revision: u64,
    next: u64,
    settling: Option<Change>,
}
impl Default for Board {
    fn default() -> Self {
        Self {
            graph: Projection::default(),
            legacy_seats: Default::default(),
            undo: VecDeque::new(),
            redo: Vec::new(),
            undo_conflict: None,
            revision: 0,
            next: 1,
            settling: None,
        }
    }
}
impl Board {
    pub(crate) fn replace_connections(&mut self, maps: &mut [FolderMap], graph: Projection) {
        // A running layout cached the old neighbours. Keep its final live
        // positions, but don't continue applying attraction to a removed edge.
        self.finish(maps);
        graph.rebuild(maps);
        self.graph = graph;
    }

    /// Keep the original directed edges, including between folders, across
    /// subsequent moves, unpack operations and undo.
    pub(crate) fn from_workspace(maps: &mut [FolderMap], graph: Projection) -> Self {
        graph.rebuild(maps);
        for map in maps {
            update_locks(map);
        }
        Self {
            graph,
            ..Default::default()
        }
    }

    pub fn seed_demo(&mut self, maps: &mut [FolderMap]) {
        let root = &mut maps[0];
        // Give the two nearly touching demo circles enough room for labels.
        root.scene.nodes[0].pos = p(-102., -94.);
        root.scene.nodes[1].pos = p(16., -94.);
        let members = root
            .scene
            .nodes
            .iter()
            .take(2)
            .map(|n| n.id.clone())
            .collect();
        root.frames.push(FrameGroup {
            id: self.allocate(),
            members,
            ink: vec![],
        });
        update_locks(root);
    }
    pub fn demo() -> Self {
        Self {
            graph: Projection::demo(),
            ..Self::default()
        }
    }
    fn allocate(&mut self) -> u64 {
        let id = self.next;
        self.next += 1;
        id
    }
}
