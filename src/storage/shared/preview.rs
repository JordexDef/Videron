//! Unlock just one side of the current comparison. Never construct a NoteAccess,
//! store session keys or rely on the cached 'plain' field of a rich note.
use super::*;
use crate::shared_merge::Conflict;
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone)]
pub(crate) struct LockedVersions([Option<Arc<str>>; 2]);

pub(crate) fn capture(c: &Conflict) -> Option<LockedVersions> {
    let id = c.key.strip_prefix("note:").filter(|s| !s.is_empty())?;
    let sides = [c.local.as_ref(), c.remote.as_ref()].map(|side| {
        let v = side?;
        if v["id"].as_str()? != id || crate::locked_note::validate(v).is_err() {
            return None;
        }
        Some(Arc::from(v["sealed"].as_str()?))
    });
    sides
        .iter()
        .any(Option::is_some)
        .then_some(LockedVersions(sides))
}

impl SharedConflict {
    pub fn can_preview(&self, remote: bool) -> bool {
        self.preview
            .as_ref()
            .is_some_and(|p| p.0[remote as usize].is_some())
    }

    pub fn unlock_preview(&self, remote: bool, password: &str) -> Result<Zeroizing<String>> {
        let selected = self.preview.as_ref().ok_or(BAD_NOTE)?;
        let id = self.key.strip_prefix("note:").ok_or(BAD_NOTE)?;
        selected.read(id, remote, password)
    }
}

impl LockedVersions {
    fn read(&self, id: &str, remote: bool, password: &str) -> Result<Zeroizing<String>> {
        let sealed = self.0[remote as usize].as_deref().ok_or(BAD_NOTE)?;
        let (_, bytes) = Envelope::parse(sealed.as_bytes(), NOTE)?.unlock(password, id)?;
        let mut note = parse(&bytes)?;
        let result = project(&note, id);
        clear(&mut note);
        result
    }
}

fn clear(v: &mut Value) {
    match v {
        Value::Array(values) => values.iter_mut().for_each(clear),
        Value::Object(map) => map.values_mut().for_each(clear),
        Value::String(s) => s.zeroize(),
        _ => {}
    }
}

fn project(note: &Value, id: &str) -> Result<Zeroizing<String>> {
    if note["id"] != id
        || legacy_note::private_note(note)
        || ["body", "tags", "links"]
            .iter()
            .any(|k| !note[k].is_array())
    {
        return Err(BAD_NOTE);
    }
    let mut out = Zeroizing::new(String::new());
    let title = note["title"].as_str().ok_or(BAD_NOTE)?.trim();
    if !title.is_empty() {
        out.extend(title.chars().take(180));
        out.push_str("\n\n");
    }
    let body = note["body"].as_array().ok_or(BAD_NOTE)?;
    let owned;
    let text = match note["type"].as_str() {
        Some("data") => note["dataText"].as_str().unwrap_or_default(),
        Some("canvas") => {
            owned = Zeroizing::new(legacy_note::parse(note, 0)?.plain);
            owned.as_str()
        }
        None | Some("text" | "quick") => {
            owned = Zeroizing::new(editor_plain(body));
            owned.as_str()
        }
        _ => return Err(BAD_NOTE),
    };
    let mut visible = text.chars();
    out.extend(visible.by_ref().take(8192));
    if visible.next().is_some() {
        out.push('…');
    }
    if body.iter().any(legacy_note::private) {
        out.push_str("\n•••");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_side_has_its_own_password_and_omits_private_blocks() {
        let wrap = |title: &str, word: &str| {
            crate::locked_note::protect(
                &json!({
                    "id":"a","title":title,"links":[],"tags":[],"plain":"do-not-show",
                    "body":[{"type":"paragraph","runs":[{"text":"Visible"}]},
                    {"type":"credentials","entries":[{"password":"do-not-show"}]}]
                }),
                word,
            )
            .unwrap()
        };
        let mut c = Conflict {
            key: "note:a".into(),
            local: Some(wrap("L", "left-fixture")),
            remote: Some(wrap("R", "right-fixture")),
        };
        let both = capture(&c).unwrap();
        for (remote, pass, expected) in [(false, "left-fixture", "L"), (true, "right-fixture", "R")]
        {
            let text = both.read("a", remote, pass).unwrap();
            assert!(
                text.starts_with(expected)
                    && text.contains("Visible")
                    && !text.contains("do-not-show")
            );
            assert!(both.read("a", !remote, pass).is_err());
        }
        c.key = "note:b".into();
        assert!(capture(&c).is_none());
        c.key = "note:a".into();
        c.remote = None;
        assert!(
            capture(&c)
                .unwrap()
                .read("a", true, "right-fixture")
                .is_err()
        );
    }

    #[test]
    fn large_data_preview_is_bounded_and_never_uses_hidden_mirrors() {
        let note = json!({"id":"a","title":"","body":[],"links":[],"tags":[],"type":"data","dataText":"📌".repeat(90_000),"plain":"secret"});
        let preview = project(&note, "a").unwrap();
        assert_eq!(preview.chars().count(), 8193);
        assert!(preview.ends_with('…'));
        assert!(project(&note, "b").is_err());
    }
}
