//! Workspace search uses live map membership. The note JSON may still contain
//! the original area and seat after a move, before the next save.
use crate::FOLDERS;
use std::collections::{HashMap, HashSet};
use videron_map::{directory::Directory, folders::FolderMap, grid::Grid};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    All,
    Root,
    Folder(String),
    Grid {
        folder: String,
        id: u64,
    },
}

#[derive(Clone, Debug)]
pub struct Choice {
    pub scope: Scope,
    pub label: String,
    pub grid: bool,
}

// Match the folder order in Directory::rows, including Ё after Е, without
// sorting all the notes when opening a folder-only dropdown.
fn order(title: &str) -> impl Iterator<Item = (char, bool)> + '_ {
    title
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| if c == 'ё' { ('е', true) } else { (c, false) })
}

fn breadcrumb(parent: Option<&str>, name: &str) -> String {
    let Some(parent) = parent else {
        return name.to_owned();
    };
    // Bound paths to four levels even for a very deep import. Inherit
    // disambiguated parent names rather than joining the raw titles again.
    const SEP: &str = " › ";
    if let Some((at, _)) = parent.rmatch_indices(SEP).nth(2) {
        format!("…{}{SEP}{name}", &parent[at..])
    } else {
        format!("{parent}{SEP}{name}")
    }
}

// Also reserve generated labels. An actual folder called "Plan (2)" must
// not collide with the second folder called "Plan".
fn distinct(label: String, used: &mut HashMap<String, usize>) -> String {
    let mut candidate = label.clone();
    while used.contains_key(&candidate) {
        let n = used.get_mut(&label).unwrap();
        *n += 1;
        candidate = format!("{label} ({n})");
    }
    used.insert(candidate.clone(), 1);
    candidate
}

/// Inputs start at the workspace root, never at the demo scenes.
/// The picker is independent of which sidebar branches are collapsed.
pub fn choices(maps: &[FolderMap], index: &Directory) -> Vec<Choice> {
    let mut out = vec![
        Choice {
            scope: Scope::All,
            label: crate::tr_owned("Всё пространство"),
            grid: false,
        },
        Choice {
            scope: Scope::Root,
            label: crate::tr_owned("Верхний уровень"),
            grid: false,
        },
    ];
    if maps.is_empty() || !index.contains(0) {
        return out;
    }
    let mut labels = out.iter().map(|c| (c.label.clone(), 1)).collect();
    let mut children = vec![Vec::new(); maps.len()];
    for page in 1..maps.len() {
        if let Some(parent) = index.ancestors(page).nth(1) {
            children[parent].push(page);
        }
    }
    let [track_label, grid_label, folder_label] = ["Дорожка", "Сетка", "Папка"].map(crate::tr);
    let mut pending = vec![(0, None::<&Grid>, None::<usize>)];
    while let Some((page, grid, mut parent)) = pending.pop() {
        let map = &maps[page];
        if page != 0 || grid.is_some() {
            let name = match grid {
                Some(g) if !g.title.trim().is_empty() => g.title.as_str(),
                Some(g) if g.is_track() => track_label.as_ref(),
                Some(_) => grid_label.as_ref(),
                None if map.title.trim().is_empty() => folder_label.as_ref(),
                None => map.title.as_str(),
            };
            let path = breadcrumb(parent.map(|i| out[i].label.as_str()), name);
            parent = Some(out.len());
            let scope = match grid {
                Some(g) => Scope::Grid {
                    folder: map.id.clone(),
                    id: g.id,
                },
                None => Scope::Folder(map.id.clone()),
            };
            out.push(Choice {
                scope,
                label: distinct(path, &mut labels),
                grid: grid.is_some(),
            });
        }
        if grid.is_some() {
            continue;
        }
        pending.extend(map.grids.iter().rev().map(|g| (page, Some(g), parent)));
        children[page].sort_unstable_by(|&a, &b| {
            order(&maps[a].title)
                .cmp(order(&maps[b].title))
                .then(a.cmp(&b))
        });
        pending.extend(
            children[page]
                .iter()
                .rev()
                .map(|&child| (child, None, parent)),
        );
    }
    out
}

enum Target<'a> {
    All,
    Root,
    Branch(usize),
    Grid(usize, &'a Grid),
}

fn resolve<'a>(maps: &'a [FolderMap], index: &Directory, scope: &Scope) -> Option<Target<'a>> {
    let locate = |id: &str| {
        maps.iter()
            .enumerate()
            .position(|(page, map)| index.contains(page) && map.id == id)
    };
    match scope {
        Scope::All => Some(Target::All),
        Scope::Root => Some(Target::Root),
        Scope::Folder(id) => Some(Target::Branch(locate(id).filter(|&p| p != 0)?)),
        Scope::Grid { folder, id } => {
            let page = locate(folder)?;
            Some(Target::Grid(
                page,
                maps[page].grids.iter().find(|g| g.id == *id)?,
            ))
        }
    }
}

pub fn available(maps: &[FolderMap], index: &Directory, scope: &Scope) -> bool {
    resolve(maps, index, scope).is_some()
}

/// Return absolute map indexes for the picker. None means a selected ID is
/// missing, not an empty folder and never permission to search all notes.
pub fn rows(
    maps: &[FolderMap],
    index: &Directory,
    scope: &Scope,
    pinned: bool,
) -> Option<Vec<(usize, usize, String)>> {
    let target = resolve(maps, index, scope)?;
    let mut branch = Vec::new();
    if let Target::Branch(root) = target {
        // Visit each page once. Testing the whole ancestor chain once per
        // note would make searches in a deep imported tree quadratic.
        branch.resize(maps.len(), false);
        branch[root] = true;
        let mut pending = vec![root];
        while let Some(parent) = pending.pop() {
            for marker in &maps[parent].markers {
                let p = marker.target;
                if p < maps.len() && !branch[p] && index.ancestors(p).nth(1) == Some(parent) {
                    branch[p] = true;
                    pending.push(p);
                }
            }
        }
    }
    let seats: Option<HashSet<&str>> = match target {
        Target::Grid(_, grid) => Some(grid.slots.iter().flatten().map(String::as_str).collect()),
        _ => None,
    };
    let mut out = Vec::new();
    for (page, map) in maps.iter().enumerate() {
        let included = match target {
            Target::All => index.contains(page),
            Target::Root => page == 0,
            Target::Branch(_) => branch[page],
            Target::Grid(owner, _) => page == owner,
        };
        if !included {
            continue;
        }
        for (i, node) in map.scene.nodes.iter().enumerate() {
            if node.locked
                || (pinned && !node.pinned && !map.scene.seated(node))
                || (matches!(target, Target::Root) && map.scene.seated(node))
                || seats
                    .as_ref()
                    .is_some_and(|s| !s.contains(node.id.as_str()))
            {
                continue;
            }
            out.push((FOLDERS + page, i, node.id.clone()));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use videron_map::legacy_workspace;

    fn workspace() -> Vec<FolderMap> {
        legacy_workspace::read(
            &json!({
                "areas":[
                    {"id":"child","name":"Архив","parentId":"group"},
                    {"id":"group","name":"Ёлка"},
                    {"id":"desk","name":"Проект","parentId":"child",
                     "grid":{"cols":2,"rows":2,"stages":["Открыто","Готово"]}},
                    {"id":"top","grid":{"cols":2,"rows":1}},
                    {"id":"other","name":"Журнал"},
                    {"id":"same","name":"Журнал"},
                    {"id":"nested","name":"Архив","parentId":"same"}
                ],
                "notes":[
                    {"id":"own","areaId":"group"},
                    {"id":"child-note","areaId":"child","pinned":true},
                    {"id":"first","areaId":"desk","slot":0},
                    {"id":"last","areaId":"desk","slot":3},
                    {"id":"hidden","areaId":"desk","slot":2,"sealed":"ciphertext"},
                    {"id":"free"},
                    {"id":"pinned","pinned":true},
                    {"id":"seated","areaId":"top","slot":0},
                    {"id":"unrelated","areaId":"nested"}
                ]
            })
            .to_string(),
        )
        .unwrap()
        .maps
    }

    fn ids(maps: &[FolderMap], scope: &Scope, pinned: bool) -> Vec<String> {
        rows(maps, &Directory::new(maps), scope, pinned)
            .unwrap()
            .into_iter()
            .map(|(page, i, id)| {
                assert_eq!(maps[page - FOLDERS].scene.nodes[i].id, id);
                id
            })
            .collect()
    }

    #[test]
    fn root_omits_grid_notes_and_folder_includes_subfolders_and_all_stages() {
        let maps = workspace();
        let group = Scope::Folder("group".into());
        assert_eq!(ids(&maps, &Scope::Root, false), ["free", "pinned"]);
        assert_eq!(ids(&maps, &Scope::Root, true), ["pinned"]);
        assert_eq!(
            ids(&maps, &Scope::All, true),
            ["pinned", "seated", "child-note", "first", "last"]
        );
        assert_eq!(
            ids(&maps, &group, false),
            ["child-note", "first", "last", "own"]
        );
        assert_eq!(ids(&maps, &group, true), ["child-note", "first", "last"]);
        let track = Scope::Grid {
            folder: "child".into(),
            id: maps[1].grids[0].id,
        };
        assert_eq!(ids(&maps, &track, true), ["first", "last"]);
        assert!(ids(&maps, &Scope::Folder("other".into()), false).is_empty());
    }

    #[test]
    fn missing_branch_and_grid_never_widen_search_even_when_undo_keeps_pages() {
        let mut maps = workspace();
        let track = Scope::Grid {
            folder: "child".into(),
            id: maps[1].grids[0].id,
        };
        let group = Scope::Folder("group".into());
        let mark = maps[0].markers.iter().position(|m| m.target == 2).unwrap();
        let hidden = maps[0].markers.remove(mark);
        let index = Directory::new(&maps);
        for scope in [&group, &track] {
            assert!(!available(&maps, &index, scope));
            assert!(rows(&maps, &index, scope, false).is_none());
            assert!(choices(&maps, &index).iter().all(|c| &c.scope != scope));
        }
        assert_eq!(
            ids(&maps, &Scope::All, false),
            ["free", "pinned", "seated", "unrelated"]
        );
        maps[0].markers.push(hidden);
        let index = Directory::new(&maps);
        assert!(available(&maps, &index, &group));
        let grid = maps[1].grids.pop().unwrap();
        assert!(!available(&maps, &index, &track));
        maps[1].grids.push(grid);
        assert!(available(&maps, &index, &track));
        assert_eq!(ids(&maps, &track, false), ["first", "last"]);
    }

    #[test]
    fn catalog_has_tree_order_and_distinguishes_repeated_names() {
        let maps = workspace();
        let list = choices(&maps, &Directory::new(&maps));
        let labels: Vec<_> = list.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Всё пространство",
                "Верхний уровень",
                "Ёлка",
                "Ёлка › Архив",
                "Ёлка › Архив › Проект",
                "Журнал",
                "Журнал (2)",
                "Журнал (2) › Архив",
                "Сетка"
            ]
        );
        assert_eq!(list[5].scope, Scope::Folder("other".into()));
        assert_eq!(list[6].scope, Scope::Folder("same".into()));
        assert!(list[4].grid && list[8].grid);
        assert_eq!(ids(&maps, &list[8].scope, false), ["seated"]);
    }
}
