//! Reuse the unchanged bytes of a note already present on both sides.
//! No new logical record type: legacy clients, old heads, and offline merges
//! continue to use precisely the original canonical bytes and IDs.
use super::*;
use crate::sync_server::remote::digest_matches;
use std::collections::BTreeMap;
use zeroize::Zeroizing;

pub(super) type Sources = BTreeMap<String, String>;

#[derive(Deserialize)]
struct Snapshot<'a> {
    #[serde(borrow)]
    parents: Option<Vec<&'a str>>,
    #[serde(borrow)]
    lists: Lists<'a>,
}
#[derive(Deserialize)]
struct Lists<'a> {
    #[serde(borrow)]
    notes: Vec<&'a str>,
}

// Align only the newly saved revision and its verified direct parent.
// Reordering, bulk imports and divergent branches can always use /batch.
pub(super) fn sources(
    files: &ServerFiles,
    index: &Manifest,
    revisions: &[&String],
) -> Option<Sources> {
    let [path] = revisions else { return None };
    let next = files.read(path).ok()?;
    let latest: Snapshot = serde_json::from_slice(&next).ok()?;
    let [id] = latest.parents.as_deref()? else {
        return None;
    };
    if !valid_id(id) {
        return None;
    }
    let dir = format!(".videron-sync/{}", files.lineage());
    let parent = format!("{dir}/revisions/{id}.json");
    let digest = index.files.get(&parent)?;
    let base = files.read(&parent).ok()?;
    if !digest_matches(&base, digest) {
        return None;
    }
    let previous: Snapshot = serde_json::from_slice(&base).ok()?;
    if previous.lists.notes.len() != latest.lists.notes.len() {
        return None;
    }
    let mut hints = BTreeMap::new();
    for (old, new) in previous.lists.notes.into_iter().zip(latest.lists.notes) {
        if old != new && valid_id(old) && valid_id(new) {
            let from = format!("{dir}/objects/{old}.json");
            if index.files.contains_key(&from) {
                hints.insert(format!("{dir}/objects/{new}.json"), from);
            }
        }
    }
    Some(hints)
}

// Compression boundaries only. Never infer identity, permission or note
// equality from JSON substrings. The peer validates both complete records.
fn body(data: &[u8]) -> Option<(usize, usize)> {
    let text = std::str::from_utf8(data).ok()?;
    let (begin, end) = if text.starts_with(r#"{"value":{"#) {
        (r#""body":"#, r#","x":"#)
    } else if text.starts_with(r#"{"text":["{"#) {
        (r#"\"body\":"#, r#",\"x\":"#)
    } else {
        return None;
    };
    let first = text.find(begin)?;
    let last = text.rfind(end)?;
    (first > 0 && last >= first + 128).then_some((first, last))
}

fn encode(prior: &str, old: &[u8], new: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let (start, end) = body(new)?;
    let (a, b) = body(old)?;
    if new[start..end] != old[a..b] {
        return None;
    }
    let id = prior.rsplit('/').next()?.strip_suffix(".json")?;
    if !valid_id(id) {
        return None;
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity(68 + new.len() - (end - start)));
    bytes.extend_from_slice(id.as_bytes());
    bytes.extend_from_slice(&u32::try_from(start).ok()?.to_be_bytes());
    bytes.extend_from_slice(&new[..start]);
    bytes.extend_from_slice(&new[end..]);
    Some(bytes)
}

pub(super) fn patch(
    files: &ServerFiles,
    index: &Manifest,
    base: &str,
    new: &[u8],
) -> Option<Zeroizing<Vec<u8>>> {
    let expected = index.files.get(base)?;
    let old = files.read(base).ok()?;
    if !digest_matches(&old, expected) {
        return None;
    }
    encode(base, &old, new)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_only_and_split_notes_reassemble_exact_bytes() {
        let path = format!("{}.json", "a".repeat(64));
        let note = |area: &str, x: i32, word: &str| {
            serde_json::json!({"areaId":area,"body":[{"text":word.repeat(4096)}],"id":"n","x":x,"y":1}).to_string()
        };
        for split in [false, true] {
            let record = |area: &str, x, word: &str| {
                let value = note(area, x, word);
                if split {
                    format!(
                        r#"{{"text":[{},"}}"],"refs":["{}"],"size":{}}}"#,
                        serde_json::to_string(&value).unwrap(),
                        "1".repeat(64),
                        value.len()
                    )
                } else {
                    format!(r#"{{"value":{value}}}"#)
                }
            };
            let old = record("old", 4, "a");
            let new = record("next", -190, "a");
            let bytes = encode(&path, old.as_bytes(), new.as_bytes()).unwrap();
            assert!(bytes.len() < 300);
            let (lo, hi) = body(old.as_bytes()).unwrap();
            let at = 68 + u32::from_be_bytes(bytes[64..68].try_into().unwrap()) as usize;
            assert_eq!(
                [&bytes[68..at], &old.as_bytes()[lo..hi], &bytes[at..]].concat(),
                new.as_bytes()
            );
            assert!(encode(&path, old.as_bytes(), record("old", 4, "b").as_bytes()).is_none());
        }
    }
}
