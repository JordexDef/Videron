//! Open the active local map as a completely separate, in-memory workspace.
//! No path, URL, plugin, command, or embedded file in the document is resolved.
use crate::{
    Pos,
    board::{Board, FrameGroup},
    folders::{FolderMap, Marker, Projection},
    legacy_anchor, legacy_art,
    legacy_content::Source,
    legacy_grid::{self, BAD_FORMAT, Layout, label},
    legacy_note,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

pub struct Loaded {
    pub maps: Vec<FolderMap>,
    pub board: Board,
    pub documents: HashMap<String, Source>,
}

const LIMIT: &str = "Слишком много объектов или связей для предпросмотра";
const INVALID_GROUP: &str = "Некорректная группа объектов на карте";

// Non-grid areas get a page in file order. A grid belongs to the nearest
// enclosing folder. Iterative resolution also covers deep, child-first files.
fn owners(layout: &Layout) -> Vec<usize> {
    let mut next = 0;
    let mut page: Vec<_> = layout
        .by_area
        .iter()
        .map(|g| {
            if g.is_some() {
                None
            } else {
                next += 1;
                Some(next)
            }
        })
        .collect();
    let mut path = Vec::new();
    for start in 0..page.len() {
        let mut current = Some(start);
        let target = loop {
            let Some(i) = current else {
                break 0;
            };
            if let Some(owner) = page[i] {
                break owner;
            }
            path.push(i);
            current = layout.parent[i];
        };
        for i in path.drain(..) {
            page[i] = Some(target);
        }
    }
    page.into_iter().map(Option::unwrap).collect()
}

#[derive(Default)]
pub(crate) struct Links {
    manual: Vec<[String; 2]>,
    tags: BTreeMap<String, Vec<String>>,
    copied: usize,
}

impl Links {
    pub(crate) fn projection(self) -> Projection {
        Projection::from_workspace(self.manual, self.tags)
    }

    pub(crate) fn add(&mut self, raw: &Value, id: &str) -> Result<(), &'static str> {
        // Bound amplification when a long note ID has many short links.
        for key in ["links", "tags"] {
            if key == "tags" && legacy_note::private_note(raw) {
                continue;
            }
            let Some(items) = raw.get(key) else {
                continue;
            };
            let mut seen = HashSet::new();
            for entry in items.as_array().ok_or(BAD_FORMAT)? {
                let name = entry.as_str().ok_or(BAD_FORMAT)?;
                let name = if key == "tags" {
                    crate::note_tags::canonical(name)
                } else {
                    name.to_string()
                };
                if name.is_empty() || !seen.insert(name.clone()) {
                    continue;
                }
                self.copied += id.len() + name.len() + 64;
                if self.copied > 64 * 1024 * 1024 {
                    return Err(LIMIT);
                }
                if key == "links" {
                    if name != id {
                        self.manual.push([id.to_owned(), name]);
                    }
                } else {
                    self.tags.entry(name).or_default().push(id.to_owned());
                }
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct Groups {
    groups: Vec<(usize, FrameGroup)>,
    index: HashMap<String, usize>,
}
impl Groups {
    fn get(&mut self, group: &str, page: usize) -> Result<&mut FrameGroup, &'static str> {
        if group.is_empty() || group.len() > 256 {
            return Err(INVALID_GROUP);
        }
        let i = *self.index.entry(group.to_owned()).or_insert_with(|| {
            let i = self.groups.len();
            self.groups.push((
                page,
                FrameGroup {
                    id: (1 << 61) | i as u64,
                    members: vec![],
                    ink: vec![],
                },
            ));
            i
        });
        let (owner, frame) = &mut self.groups[i];
        if *owner != page {
            return Err(INVALID_GROUP);
        }
        Ok(frame)
    }
}

/// Read a bare workspace, a Videron.space envelope or the active inline
/// workspace in a v1–3 library. No data from other spaces enters the board.
pub fn read(json: &str) -> Result<Loaded, &'static str> {
    if json.len() > 32 * 1024 * 1024 {
        return Err("Размер файла превышает 32 МиБ");
    }
    let doc = legacy_grid::workspace(json)?;
    let areas = doc.areas.ok_or(BAD_FORMAT)?;
    let raw = doc.notes.ok_or(BAD_FORMAT)?;
    if areas.len() > 50_000 || raw.len() > 200_000 || doc.ink.len() > 100_000 {
        return Err(LIMIT);
    }
    let layout = legacy_grid::layout(&areas, &raw)?;
    let pages = owners(&layout);
    let mut maps = vec![FolderMap {
        layout_prepared: true,
        title: doc
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(label)
            .unwrap_or_else(|| "Пространство".into()),
        ..Default::default()
    }];
    let mut by_id = HashMap::new();
    for (i, a) in areas.iter().enumerate() {
        if a.id.len() > 512 {
            return Err(LIMIT);
        }
        by_id.insert(a.id.as_str(), i);
        if layout.by_area[i].is_none() {
            maps.push(FolderMap {
                id: a.id.clone(),
                layout_prepared: a.layout_prepared,
                color: a.color.as_deref().and_then(legacy_note::swatch),
                title: if a.name.trim().is_empty() {
                    "Папка".into()
                } else {
                    label(&a.name)
                },
                ..Default::default()
            });
        }
    }
    // A repaired seat may now belong to an ancestor grid. Its position and
    // inherited colour come from the final owner, not the stale slot number.
    let mut seats = HashMap::new();
    for (i, grid) in layout.by_area.iter().enumerate() {
        if let Some(g) = grid {
            let grid = &layout.grids[*g];
            for (slot, id) in grid.slots.iter().enumerate() {
                if let Some(id) = id {
                    seats.insert(id.as_str(), (i, grid.position(slot)));
                }
            }
        }
    }
    let area_index = |id: Option<&str>| id.and_then(|id| by_id.get(id).copied());
    let owner = |area: Option<usize>| area.map_or(0, |i| pages[i]);
    let mut links = Links::default();
    let mut groups = Groups::default();
    let mut documents = HashMap::new();
    let mut points = Vec::<(Option<usize>, Pos, bool)>::new();
    for (i, (note, source)) in layout.notes.iter().zip(raw).enumerate() {
        if note.id.len() > 512 {
            return Err(LIMIT);
        }
        let value: Value = serde_json::from_str(source.get()).map_err(|_| BAD_FORMAT)?;
        if value.get("body").is_some_and(|body| !body.is_array())
            || value
                .get("mapGroupId")
                .is_some_and(|v| !v.is_null() && !v.is_string())
            || (!note.sealed && value["type"] == "data" && !value["dataText"].is_string())
        {
            return Err(BAD_FORMAT);
        }
        let mut node = legacy_note::parse(&value, i)?;
        let seat = seats.get(note.id.as_str());
        let area = if let Some(&(grid, pos)) = seat {
            node.pos = pos;
            Some(grid)
        } else {
            area_index(note.area_id.as_deref())
        };
        let page = owner(area);
        if let Some(tint) = area
            .and_then(|a| areas[a].color.as_deref())
            .and_then(legacy_note::swatch)
        {
            node.inherited_tint = Some(tint);
            node.color = legacy_note::palette(node.appearance.color.unwrap_or(tint));
        }
        if let Some(group) = value["mapGroupId"].as_str() {
            // A note cannot be simultaneously locked to a seat and a frame.
            if seat.is_some() {
                return Err(INVALID_GROUP);
            }
            groups.get(group, page)?.members.push(node.id.clone());
        }
        links.add(&value, &node.id)?;
        if seat.is_some() || (value["x"].is_number() && value["y"].is_number()) {
            points.push((area, node.pos, true));
        }
        if let Some(doc) = Source::from_note(value) {
            documents.insert(node.id.clone(), doc);
        }
        maps[page].scene.nodes.push(node);
    }
    drop(seats);
    let drawings = doc
        .ink
        .iter()
        .map(|item| serde_json::from_str(item.get()).map_err(|_| BAD_FORMAT))
        .collect::<Result<Vec<Value>, _>>()?;
    let art = legacy_art::parse(&drawings)?;
    for item in art {
        let area = area_index(item.area.as_deref());
        let page = owner(area);
        if let Some(group) = item.group {
            groups.get(&group, page)?.ink.push(item.ink.id);
        }
        points.push((area, item.ink.origin, false));
        maps[page].ink.push(item.ink);
    }
    for (page, frame) in groups.groups {
        if frame.members.len() + frame.ink.len() >= 2 {
            maps[page].frames.push(frame);
        }
    }
    let anchors = legacy_anchor::anchors(&areas, &layout, &points)?;
    // Grids and their subfolders share a visible page, but older clients
    // also use the original parent grid to seat notes on folder dissolution.
    let mut parents = crate::board::legacy_seats::Parents::default();
    for (i, parent) in layout.parent.iter().enumerate() {
        let Some(g) = parent.and_then(|p| layout.by_area[p]) else {
            continue;
        };
        let parent_grid = layout.grids[g].id;
        if let Some(grid) = layout.by_area[i] {
            parents.grids.insert(layout.grids[grid].id, parent_grid);
        } else {
            parents.folders.insert(areas[i].id.clone(), parent_grid);
        }
    }
    let mut grids = layout.grids.into_iter();
    for (i, g) in layout.by_area.iter().enumerate() {
        if g.is_some() {
            maps[pages[i]].grids.push(grids.next().ok_or(BAD_FORMAT)?);
        } else {
            let target = pages[i];
            let title = maps[target].title.clone();
            maps[owner(layout.parent[i])].markers.push(Marker {
                target,
                pinned: areas[i].pinned,
                title,
                pos: anchors[i],
                count: 0,
            });
        }
    }
    let mut board = Board::from_workspace(&mut maps, links.projection());
    board.legacy_seats = parents;
    Ok(Loaded {
        maps,
        board,
        documents,
    })
}
