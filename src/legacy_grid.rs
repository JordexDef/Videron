//! Shared legacy envelope and grid reservation logic. The original grid-only
//! API reads labels and seats. legacy_workspace also projects folder content.
//! Borrow raw JSON so inactive spaces and note bodies stay out of layout.
use crate::{Appearance, Node, folders::FolderMap, grid::Grid, legacy_note, p};
use serde::{Deserialize, Deserializer, de::IgnoredAny};
use serde_json::{Value, value::RawValue};
use std::collections::{HashMap, HashSet};

pub(crate) const BAD_FORMAT: &str = "Нужен JSON пространства Videron или библиотеки версий 1–3";
const LOCKED: &str = "Файл зашифрован. Откройте его в основной версии Videron";
const NO_GRIDS: &str = "В пространстве нет сеток или дорожек этапов";
// Each 100x100 grid costs far more in RAM than its header on disk. Check
// the aggregate size before allocating seats, even for empty grids.
const MAX_SEATS: usize = 1_000_000;
pub(crate) const GRID_ID: u64 = 1 << 63;

#[derive(Deserialize)]
struct Document<'a> {
    version: Option<u8>,
    active: Option<String>,
    #[serde(borrow)]
    spaces: Option<HashMap<String, &'a RawValue>>,
    format: Option<String>,
    #[serde(borrow)]
    space: Option<&'a RawValue>,
    #[serde(default)]
    encrypted: bool,
    #[serde(default, deserialize_with = "present")]
    vault: bool,
}

#[derive(Deserialize)]
pub(crate) struct Workspace<'a> {
    #[serde(default, deserialize_with = "present")]
    vault: bool,
    #[serde(default, deserialize_with = "present")]
    folder: bool,
    #[serde(default)]
    encrypted: bool,
    pub name: Option<String>,
    #[serde(default)]
    pub areas: Option<Vec<Area>>,
    #[serde(borrow)]
    pub notes: Option<Vec<&'a RawValue>>,
    #[serde(borrow, default, rename = "mapInk")]
    pub ink: Vec<&'a RawValue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Area {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub parent_id: Option<String>,
    #[serde(default)]
    pub grid: Value,
    #[serde(default)]
    pub anchor: Value,
    #[serde(default, deserialize_with = "true_flag")]
    pub pinned: bool,
    #[serde(
        default,
        rename = "folderLayoutVersion",
        deserialize_with = "layout_v1"
    )]
    pub layout_prepared: bool,
    pub color: Option<String>,
}

// Older area records can carry nulls or extension values. Only recognise
// the markers used by the desktop client and leave the raw fields untouched.
fn true_flag<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(Value::deserialize(d)?.as_bool() == Some(true))
}

fn layout_v1<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(Value::deserialize(d)?.as_f64() == Some(1.))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Note {
    pub id: String,
    #[serde(default)]
    title: String,
    pub area_id: Option<String>,
    #[serde(default)]
    slot: Value,
    #[serde(default)]
    pinned: bool,
    #[serde(default, deserialize_with = "present")]
    pub sealed: bool,
}

// Presence alone locks the label, even for an invalid or null envelope.
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    IgnoredAny::deserialize(d).map(|_| true)
}

fn integer(value: &Value, min: usize, max: usize) -> Option<usize> {
    let n = value.as_f64()?;
    (n.fract() == 0. && n >= min as f64 && n <= max as f64).then_some(n as usize)
}

pub(crate) fn coordinate(value: &Value) -> Result<f32, &'static str> {
    let n = value.as_f64().unwrap_or_default();
    // Above 2^24, f32 cannot distinguish each integer seat coordinate.
    if n.is_finite() && n.abs() <= 16_777_216. {
        Ok(n as f32)
    } else {
        Err("Координаты сетки выходят за допустимые границы карты")
    }
}

// GPUI shapes every map label as a single line.
pub(crate) fn label(text: &str) -> String {
    text.replace(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'], " ")
}

fn stages(value: &Value, cols: usize) -> Option<Vec<String>> {
    let names = value.as_array()?;
    if names.len() != cols {
        return None;
    }
    names
        .iter()
        .map(|name| {
            let text = name.as_str()?;
            // JavaScript's String.length counts UTF-16 code units.
            (!text.trim().is_empty() && text.encode_utf16().count() <= 80).then(|| label(text))
        })
        .collect()
}

fn grids_for(areas: &[Area]) -> Result<(Vec<Grid>, Vec<Option<usize>>), &'static str> {
    let mut ids = HashSet::new();
    let mut grids = Vec::new();
    let mut total = 0;
    let mut by_area = vec![None; areas.len()];
    for (i, area) in areas.iter().enumerate() {
        if area.id.is_empty() || !ids.insert(&area.id) {
            return Err("Пустой или повторяющийся идентификатор области");
        }
        let raw = &area.grid;
        // normalizeAreaTree treats invalid dimensions as a plain folder.
        let (Some(cols), Some(rows)) =
            (integer(&raw["cols"], 1, 100), integer(&raw["rows"], 1, 100))
        else {
            continue;
        };
        total += cols * rows;
        if total > MAX_SEATS {
            return Err("В сетках больше миллиона мест. Откройте меньше сеток за один раз");
        }
        let x = integer(&raw["spacing"], 24, 320).unwrap_or(184);
        let y = integer(&raw["rowSpacing"], 24, 320).unwrap_or(x);
        // Older files store the first seat, not the midpoint. Reserve the
        // upper ID range for imported grids, apart from Board::allocate.
        let first = p(coordinate(&raw["x"])?, coordinate(&raw["y"])?);
        let center = first + p(((cols - 1) * x) as f32, ((rows - 1) * y) as f32) * 0.5;
        let mut grid = Grid::new(GRID_ID | i as u64, center, cols, rows);
        grid.step = p(x as f32, y as f32);
        grid.title = label(&area.name);
        grid.color = area.color.as_deref().and_then(legacy_note::swatch);
        grid.stages = stages(&raw["stages"], cols).unwrap_or_default();
        by_area[i] = Some(grids.len());
        grids.push(grid);
    }
    Ok((grids, by_area))
}

// Match the original normalizeAreaTree. Break cycles in file order before
// following any grid's parent. Avoid recursion for very deep imports.
fn parents(areas: &[Area], by_id: &HashMap<&str, usize>) -> Vec<Option<usize>> {
    let mut parent: Vec<_> = areas
        .iter()
        .map(|area| {
            area.parent_id
                .as_deref()
                .and_then(|id| by_id.get(id).copied())
        })
        .collect();
    let mut visited = vec![None; areas.len()];
    for start in 0..areas.len() {
        let mut i = start;
        while visited[i].is_none() {
            visited[i] = Some(start);
            let Some(p) = parent[i] else { break };
            if visited[p] == Some(start) {
                parent[i] = None;
                break;
            }
            i = p;
        }
    }
    parent
}

/// Parse the occupied slots of a raw workspace or the active inline workspace
/// in a versioned library. For overflow notes without seats use load_map.
pub fn read(json: &str) -> Result<Vec<Grid>, String> {
    Ok(load_map(json)?.grids)
}

pub(crate) fn workspace(json: &str) -> Result<Workspace<'_>, &'static str> {
    let json = json.trim_start_matches('\u{feff}');
    let doc: Document = serde_json::from_str(json).map_err(|_| BAD_FORMAT)?;
    if doc.vault || doc.encrypted {
        return Err(LOCKED);
    }
    let payload = if doc.format.is_some() || doc.space.is_some() {
        // internal/workspacestore/space.go writes this JSON to Videron.space.
        if doc.format.as_deref() != Some("videron.space")
            || doc.version != Some(1)
            || doc.spaces.is_some()
            || doc.active.is_some()
        {
            return Err(BAD_FORMAT);
        }
        doc.space.ok_or(BAD_FORMAT)?.get()
    } else if doc.spaces.is_some() || doc.active.is_some() || doc.version.is_some() {
        if !matches!(doc.version, Some(1..=3)) {
            return Err(BAD_FORMAT);
        }
        let active = doc.active.ok_or(BAD_FORMAT)?;
        if active.is_empty() {
            return Err("Нет активного пространства. Выберите файл Videron.space");
        }
        doc.spaces
            .and_then(|mut s| s.remove(&active))
            .ok_or(BAD_FORMAT)?
            .get()
    } else {
        json
    };
    let doc: Workspace = serde_json::from_str(payload).map_err(|_| BAD_FORMAT)?;
    if doc.folder {
        return Err("Это ссылка на папку. Выберите Videron.space в самой папке");
    }
    if doc.vault || doc.encrypted {
        return Err(LOCKED);
    }
    Ok(doc)
}

pub(crate) struct Layout {
    pub grids: Vec<Grid>,
    pub by_area: Vec<Option<usize>>,
    pub parent: Vec<Option<usize>>,
    pub notes: Vec<Note>,
}

// Reserve seats once for both the original grid-only demo and the complete
// folder projection. Do not materialize note bodies when planning the layout.
pub(crate) fn layout(areas: &[Area], raw: &[&RawValue]) -> Result<Layout, &'static str> {
    let notes = raw
        .iter()
        .map(|n| serde_json::from_str::<Note>(n.get()).map_err(|_| BAD_FORMAT))
        .collect::<Result<Vec<_>, _>>()?;
    let (mut grids, by_area) = grids_for(areas)?;
    let by_id: HashMap<_, _> = areas
        .iter()
        .enumerate()
        .map(|(i, a)| (a.id.as_str(), i))
        .collect();
    let parent = parents(areas, &by_id);
    let mut grid_parent: Vec<_> = by_area
        .iter()
        .enumerate()
        .filter(|(_, g)| g.is_some())
        .map(|(i, _)| parent[i].and_then(|p| by_area[p]))
        .collect();

    // Reserve all uncontested positions first, including those in ancestors.
    // Process repairs by first appearance of each grid and then by note order.
    let mut waiting = vec![Vec::new(); grids.len()];
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    for note in &notes {
        if note.id.is_empty() || !seen.insert(note.id.clone()) {
            return Err("Пустой или повторяющийся идентификатор заметки");
        }
        let Some(g) = note
            .area_id
            .as_deref()
            .and_then(|id| by_id.get(id))
            .and_then(|&i| by_area[i])
        else {
            continue;
        };
        let grid = &mut grids[g];
        let slot =
            integer(&note.slot, 0, grid.slots.len() - 1).filter(|&s| grid.slots[s].is_none());
        if let Some(s) = slot {
            grid.slots[s] = Some(note.id.clone());
        } else {
            if waiting[g].is_empty() {
                order.push(g);
            }
            waiting[g].push(note.id.clone());
        }
    }
    let mut next = vec![0; grids.len()];
    let mut full = Vec::new();
    for source in order {
        let mut pending = waiting[source].drain(..).peekable();
        let mut target = Some(source);
        while let Some(g) = target {
            let seats = &mut grids[g].slots;
            while pending.peek().is_some() && next[g] < seats.len() {
                let s = next[g];
                next[g] += 1;
                if seats[s].is_none() {
                    seats[s] = pending.next();
                }
            }
            if next[g] == seats.len() {
                full.push(g);
                target = grid_parent[g];
            }
            if pending.peek().is_none() {
                break;
            }
        }
        // Once full, a grid never gains a vacancy during repair. Compress
        // paths so sibling grids don't each walk the full ancestor chain.
        for index in full.drain(..) {
            grid_parent[index] = target;
        }
    }

    Ok(Layout {
        grids,
        by_area,
        parent,
        notes,
    })
}

pub fn load_map(json: &str) -> Result<FolderMap, &'static str> {
    // The grid-only preview has no editor. Read the public styling without
    // allocating a second copy of the note body or any sealed payload.
    #[derive(Deserialize)]
    struct Style {
        #[serde(default)]
        appearance: Value,
        #[serde(default)]
        color: Value,
        // Mirror legacy_note::private_note without deserializing any secrets.
        #[serde(default, deserialize_with = "present")]
        vault: bool,
        #[serde(default, deserialize_with = "present")]
        password: bool,
        #[serde(default, deserialize_with = "true_flag")]
        locked: bool,
        #[serde(default, rename = "type")]
        kind: Value,
    }
    let doc = workspace(json)?;
    let areas = doc.areas.ok_or(BAD_FORMAT)?;
    let raw = doc.notes.ok_or(BAD_FORMAT)?;
    let Layout {
        grids,
        by_area,
        notes,
        ..
    } = layout(&areas, &raw)?;
    if grids.is_empty() {
        return Err(NO_GRIDS);
    }
    let grid_ids: HashMap<_, _> = areas
        .iter()
        .zip(by_area)
        .filter(|(_, g)| g.is_some())
        .map(|(a, _)| {
            (
                a.id.as_str(),
                a.color.as_deref().and_then(legacy_note::swatch),
            )
        })
        .collect();
    let mut nodes = Vec::new();
    for (note, source) in notes.into_iter().zip(raw) {
        let Some(&area_color) = note.area_id.as_deref().and_then(|id| grid_ids.get(id)) else {
            continue;
        };
        let style: Style = serde_json::from_str(source.get()).map_err(|_| BAD_FORMAT)?;
        let appearance = Appearance::read(&style.appearance);
        let locked = note.sealed
            || style.vault
            || style.password
            || style.locked
            || style.kind == "credentials";
        let title = if locked {
            "Зашифрованная заметка".into()
        } else if note.title.trim().is_empty() {
            "Без названия".into()
        } else {
            label(&note.title)
        };
        nodes.push(Node {
            id: note.id,
            group: None,
            title,
            plain: String::new(),
            pos: p(0., 0.),
            auto_radius: 22.,
            r: appearance.radius.map_or(22., f32::from),
            shape: appearance.shape,
            appearance,
            inherited_tint: area_color
                .or_else(|| style.color.as_str().and_then(legacy_note::swatch)),
            color: 0,
            selected: false,
            pinned: note.pinned,
            locked,
        });
    }
    // Flatten only the grid portion of a workspace. Any overflow promoted to
    // a non-grid parent remains accessible as free notes below the layouts.
    let mut occupied = HashMap::new();
    let mut left = f32::INFINITY;
    let mut bottom = f32::NEG_INFINITY;
    for grid in &grids {
        left = left.min(grid.position(0).x);
        bottom = bottom.max(grid.position(grid.slots.len() - 1).y + grid.step.y * 0.5);
        for (i, id) in grid.slots.iter().enumerate() {
            if let Some(id) = id {
                let color = if grid.stages.is_empty() {
                    0
                } else {
                    [0, 1, 3, 2][i % grid.cols % 4]
                };
                occupied.insert(id.as_str(), (grid.position(i), color));
            }
        }
    }
    let mut map = FolderMap {
        title: doc
            .name
            .filter(|n| !n.trim().is_empty())
            .map(|n| label(&n))
            .unwrap_or_else(|| "Сетки и этапы".into()),
        ..Default::default()
    };
    let mut free = 0;
    for node in &mut nodes {
        if let Some(&(pos, color)) = occupied.get(node.id.as_str()) {
            node.pos = pos;
            node.color = color;
        } else {
            node.pos = p(
                left + (free % 8) as f32 * 110.,
                bottom + 80. + (free / 8) as f32 * 96.,
            );
            free += 1;
        }
    }
    map.scene.nodes = nodes;
    map.grids = grids;
    crate::board::update_locks(&mut map);
    Ok(map)
}

pub fn demo() -> FolderMap {
    load_map(include_str!("../fixtures/grids.json")).expect("bundled legacy grid fixture")
}
