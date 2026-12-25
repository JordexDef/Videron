//! Merge three immutable, bare workspace documents, using Go conflict IDs.
//! None means deletion. An explicit JSON null is a different value.
//! Large bodies and ciphertext are borrowed until a result has been selected.
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

mod repair;
#[cfg(test)]
mod tests;

type Object = Map<String, Value>;
type Field<'a> = Option<&'a Value>;
type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "Некорректная версия пространства для объединения";

#[derive(Clone, Debug)]
pub struct Conflict {
    pub key: String,
    pub local: Option<Value>,
    pub remote: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct Merged {
    /// This is provisional while conflicts remain. Do not publish it yet.
    pub value: Value,
    pub conflicts: Vec<Conflict>,
}

struct Decisions<'a> {
    choices: &'a BTreeMap<String, bool>,
    used: usize,
    conflicts: Vec<Conflict>,
}

impl Decisions<'_> {
    fn choose<'a>(
        &mut self,
        kind: &str,
        id: &str,
        local: Field<'a>,
        remote: Field<'a>,
    ) -> Field<'a> {
        let key = format!("{kind}:{id}");
        if let Some(&take_remote) = self.choices.get(&key) {
            self.used += 1;
            return if take_remote { remote } else { local };
        }
        self.conflicts.push(Conflict {
            key,
            local: local.cloned(),
            remote: remote.cloned(),
        });
        local
    }
}

// Older clients generate IDs ordered by JavaScript UTF-16 code units.
fn sort_ids(keys: &mut Vec<&str>) {
    keys.sort_unstable_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    keys.dedup();
}

fn keys<'a>(records: [&'a Object; 3]) -> Vec<&'a str> {
    let mut keys = records
        .into_iter()
        .flat_map(|r| r.keys().map(String::as_str))
        .collect();
    sort_ids(&mut keys);
    keys
}

// serde_json with arbitrary_precision keeps number spelling. Compare the
// exact decimal values when spellings differ, including integers above 2^53.
fn decimal(s: &str) -> Option<(bool, String, i64)> {
    let (mantissa, exp) = match s.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i64>().ok()?),
        None => (s, 0),
    };
    let (whole, fract) = mantissa
        .trim_start_matches('-')
        .split_once('.')
        .unwrap_or((mantissa.trim_start_matches('-'), ""));
    let digits = format!("{whole}{fract}");
    let nonzero = digits.trim_start_matches('0');
    if nonzero.is_empty() {
        return Some((false, String::new(), 0));
    }
    let sig = nonzero.trim_end_matches('0');
    let exponent = exp.checked_add((nonzero.len() - sig.len()) as i64 - fract.len() as i64)?;
    Some((s.starts_with('-'), sig.to_owned(), exponent))
}

fn equal(a: &Value, b: &Value) -> bool {
    if std::ptr::eq(a, b) {
        return true;
    }
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            // Same-writer revisions normally share key order. Only do a hash
            // lookup when another writer changed the order of this field.
            a.len() == b.len()
                && a.iter().zip(b).all(|((k, v), (other, w))| {
                    if k == other {
                        equal(v, w)
                    } else {
                        b.get(k).is_some_and(|x| equal(v, x))
                    }
                })
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equal(a, b))
        }
        (Value::Number(a), Value::Number(b)) => {
            a == b
                || (a.as_f64() == b.as_f64()
                    && decimal(a.as_str()).is_some_and(|x| Some(x) == decimal(b.as_str())))
        }
        _ => a == b,
    }
}

fn same(a: Field<'_>, b: Field<'_>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => equal(a, b),
        (None, None) => true,
        _ => false,
    }
}

fn three_way<T: Copy>([base, local, remote]: [T; 3], eq: impl Fn(T, T) -> bool) -> Option<T> {
    if eq(local, remote) || eq(remote, base) {
        Some(local)
    } else if eq(local, base) {
        Some(remote)
    } else {
        None
    }
}

fn strings(v: Field<'_>) -> impl Iterator<Item = &str> {
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn links([base, local, remote]: [Field<'_>; 3]) -> Option<Value> {
    if let Some(v) = three_way([base, local, remote], same) {
        return v.cloned();
    }
    let before: HashSet<_> = strings(base).collect();
    let left: HashSet<_> = strings(local).collect();
    let right: HashSet<_> = strings(remote).collect();
    let mut seen = HashSet::new();
    let mut kept: Vec<Value> = strings(base)
        .filter(|s| left.contains(s) && right.contains(s) && seen.insert(*s))
        .map(Value::from)
        .collect();
    let mut added: Vec<_> = left
        .union(&right)
        .copied()
        .filter(|s| !before.contains(s))
        .collect();
    sort_ids(&mut added);
    kept.extend(added.into_iter().map(Value::from));
    Some(Value::Array(kept))
}

fn point(k: &str) -> bool {
    matches!(k, "x" | "y")
}
fn location(k: &str) -> bool {
    matches!(k, "areaId" | "slot" | "pinned" | "mapGroupId")
}
fn transient(k: &str) -> bool {
    point(k) || matches!(k, "opens" | "modified")
}
fn fixed(n: &Value) -> bool {
    n["pinned"] == true || !n["mapGroupId"].is_null()
}

fn same_subset(a: &Value, b: &Value, keep: impl Fn(&str) -> bool) -> bool {
    let (Some(a), Some(b)) = (a.as_object(), b.as_object()) else {
        return false;
    };
    a.iter().all(|(k, v)| !keep(k) || same(Some(v), b.get(k)))
        && b.keys().all(|k| !keep(k) || a.contains_key(k))
}

fn copy_subset(target: &mut Object, from: &Value, keep: impl Fn(&str) -> bool) {
    for (key, v) in from.as_object().into_iter().flatten() {
        if keep(key) {
            target.insert(key.clone(), v.clone());
        }
    }
}

fn choose_point<'a>(records: [&'a Value; 3], position: &'a Value) -> Option<&'a Value> {
    let [_, l, r] = records;
    if !position["mapGroupId"].is_null() && l["mapGroupId"] != r["mapGroupId"] {
        return Some(if position["mapGroupId"] == l["mapGroupId"] {
            l
        } else {
            r
        });
    }
    if let Some(n) = three_way(records, |a, b| same_subset(a, b, point)) {
        return Some(n);
    }
    if fixed(position) && position["slot"].is_null() {
        return None;
    }
    if !same_subset(l, r, location) {
        return Some(position);
    }
    // Only unpinned drift can be resolved by a deterministic tiebreaker.
    let xy = |n: &Value| {
        (
            n["x"].as_f64().unwrap_or_default(),
            n["y"].as_f64().unwrap_or_default(),
        )
    };
    // Break numerical ties (absent vs zero) the same way on either peer.
    let order = xy(l).partial_cmp(&xy(r))?.then_with(|| {
        let spelling = |n: &Value| ["x", "y"].map(|k| n.get(k).map(Value::to_string));
        spelling(l).cmp(&spelling(r))
    });
    Some(if order.is_lt() { r } else { l })
}

// A 0.50 peer writes the three public style keys as one replacement. It
// could only open a sealed base without the newer fields. Combine that
// edit with a peer which only added size or side icons. A reset or changes
// to the same keys still require an explicit choice.
fn legacy_appearance([base, left, right]: [Field<'_>; 3]) -> Option<Value> {
    let (base, left, right) = (base?, left?, right?);
    let old_key = |key: &str| matches!(key, "shape" | "icon" | "color");
    let old_style = |v: &Value| {
        v.as_object()
            .is_some_and(|o| o.len() == 3 && o.keys().all(|k| old_key(k)))
    };
    if !old_style(base) {
        return None;
    }
    let (legacy, extended) = match (old_style(left), old_style(right)) {
        (true, false) => (left, right),
        (false, true) => (right, left),
        _ => return None,
    };
    if (legacy["shape"] == "circle" && legacy["icon"].is_null() && legacy["color"].is_null())
        || !same_subset(base, extended, old_key)
        || extended.as_object()?.keys().any(|key| {
            !old_key(key)
                && !matches!(
                    key.as_str(),
                    "radius" | "leftIcon" | "rightIcon" | "badgeSize"
                )
        })
    {
        return None;
    }
    let mut result = extended.clone();
    copy_subset(result.as_object_mut()?, legacy, old_key);
    Some(result)
}

fn merge_note(records: [&Value; 3]) -> Option<Value> {
    let [_, local, remote] = records;
    // A protection transition travels with the entire payload. No fields
    // of an old plaintext record may get patched into its sealed wrapper.
    let sealed = records.iter().all(|n| n.get("sealed").is_some());
    let style = |k: &str| sealed && matches!(k, "appearance" | "mapLabel");
    let content = |k: &str| !transient(k) && !location(k) && k != "links" && !style(k);
    let source = three_way(records, |a, b| same_subset(a, b, content))?;
    let loc = three_way(records, |a, b| same_subset(a, b, location))?;
    let xy = choose_point(records, loc)?;
    let mut result = Object::new();
    if sealed {
        let styles = records.map(|r| r.get("appearance"));
        let appearance = match three_way(styles, same) {
            Some(style) => style.cloned(),
            None => Some(legacy_appearance(styles)?),
        };
        if let Some(style) = appearance {
            result.insert("appearance".to_owned(), style);
        }
        if let Some(label) = three_way(records.map(|r| r.get("mapLabel")), same)? {
            result.insert("mapLabel".to_owned(), label.clone());
        }
    }
    if let Some(v) = links(records.map(|r| r.get("links"))) {
        result.insert("links".to_owned(), v);
    }
    for k in ["opens", "modified"] {
        let chosen = match (local[k].as_f64(), remote[k].as_f64()) {
            (Some(l), Some(r)) if l < r => Some(&remote[k]),
            (Some(_), _) => Some(&local[k]),
            (_, Some(_)) => Some(&remote[k]),
            _ => three_way(records.map(|r| r.get(k)), same)?,
        };
        if let Some(v) = chosen {
            result.insert(k.to_owned(), v.clone());
        }
    }
    copy_subset(&mut result, source, content);
    copy_subset(&mut result, loc, location);
    copy_subset(&mut result, xy, point);
    Some(Value::Object(result))
}

fn merge_record(kind: &str, records: [&Value; 3]) -> Option<Value> {
    if kind == "note" {
        return merge_note(records);
    }
    if kind == "ink" && records[1..].iter().any(|r| !r["mapGroupId"].is_null()) {
        // A grouped frame cannot pick one axis from each device.
        three_way(records, |a, b| same_subset(a, b, point))?;
    }
    let mut out = Object::new();
    for k in keys(records.map(|v| v.as_object().unwrap())) {
        if let Some(v) = three_way(records.map(|r| r.get(k)), same)? {
            out.insert(k.to_owned(), v.clone());
        }
    }
    Some(Value::Object(out))
}

// Most offline changes edit records in place. If the ID sequence stayed
// intact, walk the three arrays in lockstep. There are no dangling links to
// restore, and we need just one uniqueness check instead of three indexes.
fn aligned_notes(fields: [Field<'_>; 3], decisions: &mut Decisions<'_>) -> Result<Option<Value>> {
    let [base, left, right] = fields.map(|field| field.unwrap().as_array().unwrap());
    if base.len() != left.len() || left.len() != right.len() {
        return Ok(None);
    }
    let mut ids = HashSet::with_capacity(base.len());
    for ((b, l), r) in base.iter().zip(left).zip(right) {
        let id = b["id"].as_str().filter(|s| !s.is_empty()).ok_or(INVALID)?;
        if l["id"] != id || r["id"] != id {
            return Ok(None);
        }
        if !ids.insert(id) {
            return Err(INVALID);
        }
    }
    let mut merged = Vec::with_capacity(base.len());
    for ((b, l), r) in base.iter().zip(left).zip(right) {
        let records = [b, l, r];
        let note = if let Some(source) = three_way(records, equal) {
            source.clone()
        } else if let Some(value) = merge_note(records) {
            value
        } else {
            decisions
                .choose("note", b["id"].as_str().unwrap(), Some(l), Some(r))
                .unwrap()
                .clone()
        };
        merged.push(note);
    }
    Ok(Some(Value::Array(merged)))
}

#[derive(Default)]
struct Index<'a> {
    ids: Vec<&'a str>,
    items: HashMap<&'a str, &'a Value>,
}

impl<'a> Index<'a> {
    fn new(v: Field<'a>) -> Result<Self> {
        let Some(v) = v else {
            return Ok(Self::default());
        };
        if v.is_null() {
            return Ok(Self::default());
        }
        let items = v.as_array().ok_or(INVALID)?;
        let mut out = Self {
            ids: Vec::with_capacity(items.len()),
            items: HashMap::with_capacity(items.len()),
        };
        for item in items {
            let id = item["id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or(INVALID)?;
            if out.items.insert(id, item).is_some() {
                return Err(INVALID);
            }
            out.ids.push(id);
        }
        Ok(out)
    }
}

fn collection(kind: &str, indexes: &[Index<'_>; 3], decisions: &mut Decisions<'_>) -> Value {
    let [base, left, right] = indexes;
    let order = three_way([&base.ids, &left.ids, &right.ids], |a, b| a == b).unwrap_or(&base.ids);
    let mut ids = order.clone();
    if order != &base.ids {
        // A deletion on one side might conflict with an edit on the other.
        let selected = if order == &left.ids { left } else { right };
        ids.extend(
            base.ids
                .iter()
                .copied()
                .filter(|id| !selected.items.contains_key(id)),
        );
    } else {
        let mut added: Vec<_> = left
            .ids
            .iter()
            .chain(&right.ids)
            .copied()
            .filter(|id| !base.items.contains_key(id))
            .collect();
        sort_ids(&mut added);
        ids.extend(added);
    }
    let mut result = Vec::with_capacity(ids.len());
    for id in ids {
        let values = indexes.each_ref().map(|idx| idx.items.get(id).copied());
        let [b, l, r] = values;
        let item = if let Some(selected) = three_way(values, same) {
            selected.cloned()
        } else {
            if let (Some(b), Some(l), Some(r)) = (b, l, r)
                && let Some(v) = merge_record(kind, [b, l, r])
            {
                result.push(v);
                continue;
            }
            if kind == "note"
                && let (Some(before), Some(remaining)) = (b, l.or(r))
                && (l.is_none() || r.is_none())
                && same_subset(before, remaining, |k| {
                    !transient(k) || point(k) && fixed(before)
                })
            {
                continue;
            }
            decisions.choose(kind, id, l, r).cloned()
        };
        if let Some(v) = item {
            result.push(v);
        }
    }
    Value::Array(result)
}

/// Resolve independent edits, then apply explicit conflict choices (true = remote).
/// A key absent from the current conflict set indicates a stale resolution.
pub fn merge(
    base: &Value,
    local: &Value,
    remote: &Value,
    choices: &BTreeMap<String, bool>,
) -> Result<Merged> {
    let sources = [base, local, remote];
    for s in sources {
        if s.get("folder").is_some() || !s["notes"].is_array() || !s["areas"].is_array() {
            return Err(INVALID);
        }
        for n in s["notes"].as_array().unwrap() {
            if n["links"]
                .as_array()
                .is_some_and(|links| !links.iter().all(Value::is_string))
                || !(n["links"].is_array() || n["links"].is_null())
            {
                return Err(INVALID);
            }
        }
    }
    let mut decisions = Decisions {
        choices,
        used: 0,
        conflicts: vec![],
    };
    let mut result = Object::new();
    for key in keys(sources.map(|s| s.as_object().unwrap())) {
        let fields = sources.map(|s| s.get(key));
        let kind = match key {
            "notes" => "note",
            "areas" => "area",
            "mapInk" => "ink",
            "routes" => "route",
            _ => "",
        };
        if kind.is_empty() {
            let selected = three_way(fields, same)
                .unwrap_or_else(|| decisions.choose("setting", key, fields[1], fields[2]));
            if let Some(v) = selected {
                result.insert(key.to_owned(), v.clone());
            }
            continue;
        }
        if kind == "note"
            && let Some(v) = aligned_notes(fields, &mut decisions)?
        {
            result.insert(key.to_owned(), v);
            continue;
        }
        // Sparse older files can omit optional collections or keep a null.
        let [b, l, r] = fields.map(Index::new);
        let indexes = [b?, l?, r?];
        let mut merged = match three_way(fields, same) {
            Some(Some(v)) => v.clone(),
            Some(None) => continue,
            None => collection(kind, &indexes, &mut decisions),
        };
        if kind == "note" {
            repair::links(merged.as_array_mut().ok_or(INVALID)?, &indexes);
        }
        result.insert(key.to_owned(), merged);
    }
    if decisions.used != choices.len() {
        return Err("Версии изменились. Сверьте изменения ещё раз");
    }
    let mut value = Value::Object(result);
    repair::workspace(&mut value, sources)?;
    Ok(Merged {
        value,
        conflicts: decisions.conflicts,
    })
}
