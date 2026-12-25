use super::*;
use references::{rewrite, table_name, unique};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Delete,
    Duplicate,
    Group,
    Ungroup,
    Lock,
    Forward,
    Backward,
    Front,
    Back,
}

fn groups(e: &Value) -> impl DoubleEndedIterator<Item = &str> {
    e["groupIds"]
        .as_array()
        .into_iter()
        .flatten()
        .map(Value::as_str)
        .chain((!e["groupIds"].is_array()).then(|| e["groupId"].as_str()))
        .flatten()
        .filter(|s| !s.is_empty())
}
pub(super) fn outer(e: &Value) -> Option<&str> {
    groups(e).next_back()
}
fn set_groups(e: &mut Value, path: Vec<String>) {
    if let Some(obj) = e.as_object_mut() {
        obj.remove("groupId");
        if path.is_empty() {
            obj.remove("groupIds");
        } else {
            obj.insert("groupIds".into(), path.into());
        }
    }
}
pub fn group_members(board: &Value, index: usize) -> Vec<usize> {
    let items = elements(board);
    let Some(e) = items.get(index) else {
        return vec![];
    };
    let Some(id) = outer(e) else {
        return vec![index];
    };
    items
        .iter()
        .enumerate()
        .filter_map(|(i, e)| (outer(e) == Some(id)).then_some(i))
        .collect()
}
fn prune(items: &mut [Value]) {
    let mut counts = HashMap::<String, usize>::new();
    for g in items.iter().flat_map(groups) {
        *counts.entry(g.to_owned()).or_default() += 1;
    }
    for e in items {
        if groups(e).any(|g| counts[g] < 2) {
            let path = groups(e)
                .filter(|g| counts[*g] > 1)
                .map(str::to_owned)
                .collect();
            set_groups(e, path);
        }
    }
}

pub(super) fn copies(
    items: &[Value],
    mut copies: Vec<Value>,
    offset: Pos,
    restore_ids: bool,
) -> (Vec<Value>, references::Names) {
    prune(&mut copies);
    let ids = copies
        .iter()
        .filter_map(|e| {
            let id = e["id"].as_str()?;
            Some((
                id.to_owned(),
                if restore_ids { id.to_owned() } else { uid() },
            ))
        })
        .collect::<HashMap<_, _>>();
    let mut remap = HashMap::<String, String>::new();
    let mut used = items
        .iter()
        .filter(|e| e["type"] == "table")
        .map(|e| table_name(e).to_lowercase())
        .collect();
    let mut names = HashMap::new();
    for e in &mut copies {
        let path = groups(e)
            .map(|id| remap.entry(id.into()).or_insert_with(uid).clone())
            .collect();
        set_groups(e, path);
        e["id"] = e["id"]
            .as_str()
            .and_then(|id| ids.get(id))
            .cloned()
            .unwrap_or_else(uid)
            .into();
        e["x"] = (num(&e["x"], 0.) + offset.x).into();
        e["y"] = (num(&e["y"], 0.) + offset.y).into();
        for key in paths::BINDINGS {
            if let Some(id) = e[key]["id"].as_str().and_then(|id| ids.get(id)) {
                e[key]["id"] = id.clone().into();
            } else {
                e.as_object_mut().unwrap().remove(key);
            }
        }
        if e["type"] == "chart"
            && let Some(id) = e["tableId"].as_str().and_then(|id| ids.get(id))
        {
            e["tableId"] = id.clone().into();
        }
        if e["type"] == "table" {
            let old = table_name(e);
            let name = unique(&mut used, old);
            names.insert(old.to_lowercase(), Some(name.clone()));
            e["name"] = name.into();
        }
    }
    rewrite(&mut copies, &names);
    (copies, names)
}

/// Stable partition for front/back and grouping. Forward/backward cross only
/// one unselected neighbor, even with multiple disjoint ranges.
fn stack(items: &mut [Value], sel: &[usize], cmd: Command) -> Vec<usize> {
    let mut picked = vec![false; items.len()];
    for &i in sel {
        picked[i] = true
    }
    if matches!(cmd, Command::Forward | Command::Backward) {
        let reverse = cmd == Command::Forward;
        for i in 1..items.len() {
            let (a, b) = if reverse {
                (items.len() - 1 - i, items.len() - i)
            } else {
                (i, i - 1)
            };
            if picked[a] && !picked[b] {
                items.swap(a, b);
                picked.swap(a, b);
            }
        }
        return picked
            .iter()
            .enumerate()
            .filter_map(|(i, v)| v.then_some(i))
            .collect();
    }
    let from = match cmd {
        Command::Back => 0,
        Command::Group => sel.last().unwrap() + 1 - sel.len(),
        _ => items.len() - sel.len(),
    };
    let mut chosen = sel.iter().map(|&i| items[i].take()).collect::<Vec<_>>();
    let mut remaining = items
        .iter_mut()
        .zip(picked)
        .filter_map(|(e, chosen)| (!chosen).then(|| e.take()))
        .collect::<Vec<_>>();
    remaining.splice(from..from, chosen.drain(..));
    items.swap_with_slice(&mut remaining);
    (from..from + sel.len()).collect()
}

pub fn command(board: &mut Value, sel: &[usize], cmd: Command) -> Vec<usize> {
    let Some(items) = elements_mut(board) else {
        return vec![];
    };
    let mut sel = sel
        .iter()
        .copied()
        .filter(|&i| items.get(i).is_some_and(Value::is_object))
        .collect::<Vec<_>>();
    sel.sort_unstable();
    sel.dedup();
    if sel.is_empty() {
        return sel;
    }
    let has_lock = sel.iter().any(|&i| items[i]["locked"] == true);
    match cmd {
        Command::Lock => {
            for &i in &sel {
                if has_lock {
                    items[i].as_object_mut().unwrap().remove("locked");
                } else {
                    items[i]["locked"] = true.into();
                }
            }
        }
        Command::Delete => {
            let protected = items
                .iter()
                .filter(|e| e["locked"] == true)
                .filter_map(outer)
                .collect::<HashSet<_>>();
            let mut retained = vec![];
            let mut names = HashMap::new();
            let mut remove = HashSet::new();
            for &i in &sel {
                let e = &items[i];
                if e["locked"] == true || outer(e).is_some_and(|id| protected.contains(id)) {
                    retained.push(i - remove.len());
                } else {
                    if e["type"] == "table" {
                        names.insert(table_name(e).to_lowercase(), None);
                    }
                    remove.insert(i);
                }
            }
            if remove.is_empty() {
                return sel;
            }
            let mut i = 0;
            items.retain(|_| {
                i += 1;
                !remove.contains(&(i - 1))
            });
            prune(items);
            rewrite(items, &names);
            paths::refresh_bindings(items);
            return retained;
        }
        Command::Duplicate => {
            let start = items.len();
            if start + sel.len() > 4095 {
                return sel;
            }
            let selected = sel.iter().map(|&i| items[i].clone()).collect();
            let (copies, _) = copies(items, selected, p(18., 18.), false);
            items.extend(copies);
            return (start..items.len()).collect();
        }
        _ if has_lock => return sel,
        Command::Group | Command::Ungroup => {
            let selected = sel
                .iter()
                .filter_map(|&i| outer(&items[i]))
                .collect::<HashSet<_>>();
            if sel.len() < 2
                || items.iter().enumerate().any(|(i, e)| {
                    outer(e).is_some_and(|g| selected.contains(g)) && sel.binary_search(&i).is_err()
                })
            {
                return sel;
            }
            if cmd == Command::Group
                && selected.len() == 1
                && sel.iter().all(|&i| outer(&items[i]).is_some())
            {
                return sel;
            }
            let id = uid();
            for &i in &sel {
                let mut path = groups(&items[i]).map(str::to_owned).collect::<Vec<_>>();
                if cmd == Command::Ungroup {
                    path.pop();
                } else {
                    path.push(id.clone());
                }
                set_groups(&mut items[i], path);
            }
            if cmd == Command::Group {
                return stack(items, &sel, cmd);
            }
        }
        _ => return stack(items, &sel, cmd),
    }
    sel
}
