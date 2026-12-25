//! Crash checkpoints for *unsubmitted* captures. Local to the profile, never
//! part of the document, history, sync payload, or map search index.
use super::{
    camera::{digest, file_id},
    *,
};
use crate::{
    legacy_history::{Directory, MISSING},
    profile::Profile,
    vault::QUICK_DRAFT,
};
use serde::Serialize;
use std::sync::Mutex;

const FILE: &str = "quick-drafts-v1.json";
const MAX: usize = 16 * 1024 * 1024;
const ERR: &str = "Не удалось восстановить или обновить черновик быстрой записи";
static WRITE: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    file: String,
    space: String,
    note: String,
    binding: String,
    private: bool,
    encrypted: bool,
    payload: String,
}
impl Drop for Row {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.payload.zeroize();
    }
}

fn read(root: &Path) -> Result<(Vec<Row>, Option<[u8; 32]>)> {
    let dir = Directory::root(root).map_err(|_| ERR)?;
    match dir.bytes(FILE.as_ref(), MAX) {
        Ok(data) => {
            let bytes = Zeroizing::new(data);
            let rows = serde_json::from_slice(&bytes).map_err(|_| ERR)?;
            Ok((rows, Some(Sha256::digest(&*bytes).into())))
        }
        Err(MISSING) => Ok((vec![], None)),
        Err(_) => Err(ERR),
    }
}

fn update(root: &Path, remove: impl Fn(&Row) -> bool, add: Option<Row>) -> Result<()> {
    let _guard = WRITE.lock().map_err(|_| ERR)?;
    let (mut rows, expected) = read(root)?;
    let before = rows.len();
    rows.retain(|row| !remove(row));
    if let Some(row) = add {
        rows.push(row);
    } else if rows.len() == before {
        return Ok(());
    }
    let bytes = Zeroizing::new(serde_json::to_vec(&rows).map_err(|_| ERR)?);
    atomic_file::write_limited(&root.join(FILE), &bytes, expected, MAX).map_err(|_| ERR)
}

pub(super) fn forget(profile: &Profile, file: &str, space: Option<&str>) -> Result<()> {
    update(
        profile.personal().parent().ok_or(ERR)?,
        |r| r.file == file && space.is_none_or(|s| s == r.space),
        None,
    )
}

#[derive(Clone)]
pub struct DraftLog {
    root: PathBuf,
    file: String,
    space: String,
    context: String,
}

#[derive(Default)]
pub struct DraftRecovery {
    pub public: Vec<(String, Zeroizing<String>)>,
    pub private: HashSet<String>,
}

// Preparation borrows the live session on the UI thread. Only an encoded
// snapshot can escape to the writer. Waiting for finish() fences discard/lock.
#[derive(Clone)]
pub struct DraftCheckpoint(Arc<Mutex<Option<Write>>>);
struct Write {
    log: DraftLog,
    note: String,
    row: Option<Row>,
}
impl DraftCheckpoint {
    pub fn finish(&self) -> Result<()> {
        let mut pending = self.0.lock().map_err(|_| ERR)?;
        if let Some(Write { log, note, row }) = pending.take() {
            update(&log.root, |r| log.owns(r) && r.note == note, row)?;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct Capture {
    text: String,
    // If a committed entry is already on disk or in the autosave journal
    // we must not present a duplicate, even if its text was later changed.
    receipt: Option<String>,
}

impl DraftLog {
    pub fn new(profile: &Profile, store: &Store) -> Option<Self> {
        let (file, space, context) = store.view_key();
        Some(Self {
            root: profile.personal().parent()?.to_owned(),
            file,
            space,
            context,
        })
    }
    fn owns(&self, r: &Row) -> bool {
        self.file == r.file && self.space == r.space
    }
    pub fn for_file(&self, path: &Path) -> bool {
        self.file == file_id(path)
    }
    pub fn has_file(&self, path: &Path) -> Result<bool> {
        let key = file_id(path);
        Ok(read(&self.root)?.0.iter().any(|r| r.file == key))
    }
    pub fn discard<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> Result<()> {
        let ids: HashSet<_> = ids.into_iter().map(digest).collect();
        if ids.is_empty() {
            return Ok(());
        }
        update(&self.root, |r| self.owns(r) && ids.contains(&r.note), None)
    }
    fn binding(&self, n: &Value) -> String {
        let created = n["created"].as_u64().unwrap_or_default();
        digest(format!(
            "{}:{}:{created}",
            self.context,
            digest(n["id"].as_str().unwrap_or_default())
        ))
    }
    fn original<'a>(
        &self,
        store: &'a Store,
        id: &str,
        private: Option<&'a PrivateNote>,
    ) -> Result<&'a Value> {
        if store.view_key().2 != self.context {
            return Err(ERR);
        }
        let wrapper = store.note(id).map_err(|_| ERR)?;
        if let Some(n) = private {
            let sealed = wrapper["sealed"].as_str().ok_or(ERR)?;
            if !n.access.matches(store, id, sealed) || n.id() != id {
                return Err(ERR);
            }
            n.editor_note().filter(|n| quick::supported(n)).ok_or(ERR)
        } else {
            quick::supported(wrapper).then_some(wrapper).ok_or(ERR)
        }
    }

    pub fn checkpoint(
        &self,
        store: &Store,
        id: &str,
        private: Option<&PrivateNote>,
        text: &str,
        submitted: bool,
    ) -> Result<DraftCheckpoint> {
        let record = self.original(store, id, private)?;
        let note = digest(id);
        let row = if text.trim().is_empty() {
            None
        } else {
            if text.contains('\0') || text.encode_utf16().count() > 256 * 1024 {
                return Err(ERR);
            }
            let binding = self.binding(store.note(id).map_err(|_| ERR)?);
            let receipt = if submitted {
                Some(
                    record["body"][0]["id"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .ok_or(ERR)?,
                )
            } else {
                None
            };
            #[derive(Serialize)]
            struct Snapshot<'a> {
                text: &'a str,
                receipt: Option<&'a str>,
            }
            let mut payload = Zeroizing::new(
                serde_json::to_string(&Snapshot { text, receipt }).map_err(|_| ERR)?,
            );
            if let Some(n) = private {
                payload = Zeroizing::new(
                    n.access
                        .key
                        .seal(QUICK_DRAFT, &format!("note:{binding}"), payload.as_bytes())
                        .map_err(|_| ERR)?,
                );
            }
            if let Some(k) = &store.key {
                payload = Zeroizing::new(
                    k.seal(QUICK_DRAFT, &format!("space:{binding}"), payload.as_bytes())
                        .map_err(|_| ERR)?,
                );
            }
            Some(Row {
                file: self.file.clone(),
                space: self.space.clone(),
                note: note.clone(),
                binding,
                private: private.is_some(),
                encrypted: store.encrypted(),
                payload: std::mem::take(&mut *payload),
            })
        };
        Ok(DraftCheckpoint(Arc::new(Mutex::new(Some(Write {
            log: self.clone(),
            note,
            row,
        })))))
    }

    fn decode(
        &self,
        store: &Store,
        row: &Row,
        id: &str,
        private: Option<&PrivateNote>,
    ) -> Result<Option<Zeroizing<String>>> {
        let n = self.original(store, id, private)?;
        let binding = self.binding(store.note(id).map_err(|_| ERR)?);
        if !self.owns(row)
            || row.note != digest(id)
            || row.binding != binding
            || row.private != private.is_some()
            || row.encrypted != store.encrypted()
        {
            return Err(ERR);
        }
        let mut bytes = Zeroizing::new(row.payload.as_bytes().to_vec());
        if let Some(k) = &store.key {
            bytes = Envelope::parse(&bytes, QUICK_DRAFT)
                .and_then(|env| env.open(k, &format!("space:{binding}")))
                .map_err(|_| ERR)?;
        }
        if let Some(p) = private {
            bytes = Envelope::parse(&bytes, QUICK_DRAFT)
                .and_then(|env| env.open(&p.access.key, &format!("note:{binding}")))
                .map_err(|_| ERR)?;
        }
        let Capture { text, receipt } = serde_json::from_slice(&bytes).map_err(|_| ERR)?;
        let text = Zeroizing::new(text);
        if text.trim().is_empty() || text.contains('\0') || text.encode_utf16().count() > 256 * 1024
        {
            return Err(ERR);
        }
        if let Some(receipt) = receipt
            && n["body"]
                .as_array()
                .is_some_and(|body| body.iter().any(|b| b["id"] == receipt))
        {
            return Ok(None);
        }
        Ok(Some(text))
    }

    pub fn restore(&self, store: &Store) -> Result<DraftRecovery> {
        let mut restored = DraftRecovery::default();
        let rows: Vec<_> = read(&self.root)?
            .0
            .into_iter()
            .rev()
            .filter(|r| self.owns(r))
            .collect();
        if rows.is_empty() {
            return Ok(restored);
        }
        if store.view_key().2 != self.context {
            return Err(ERR);
        }
        let mut by_id: HashMap<_, _> = rows.iter().map(|r| (r.note.as_str(), r)).collect();
        if by_id.len() != rows.len() {
            return Err(ERR);
        }
        let mut expired = HashSet::new();
        for n in store.live_notes() {
            if by_id.is_empty() {
                break;
            }
            let Some(id) = n["id"].as_str() else {
                continue;
            };
            let key = digest(id);
            let Some(row) = by_id.remove(key.as_str()) else {
                continue;
            };
            if row.binding != self.binding(n)
                || row.encrypted != store.encrypted()
                || row.private != store.protected(id)
                || !row.private && !quick::supported(n)
            {
                expired.insert(key);
            } else if row.private {
                restored.private.insert(id.to_owned());
            } else if let Some(text) = self.decode(store, row, id, None)? {
                restored.public.push((id.to_owned(), text));
            } else {
                expired.insert(key);
            }
        }
        expired.extend(by_id.into_keys().map(str::to_owned));
        if !expired.is_empty() {
            update(
                &self.root,
                |r| self.owns(r) && expired.contains(&r.note),
                None,
            )?;
        }
        Ok(restored)
    }

    pub fn private_text(
        &self,
        store: &Store,
        n: &PrivateNote,
    ) -> Result<Option<Zeroizing<String>>> {
        let id = n.id();
        let key = digest(id);
        let rows = read(&self.root)?.0;
        let Some(row) = rows.iter().find(|r| self.owns(r) && r.note == key) else {
            return Ok(None);
        };
        let text = self.decode(store, row, id, Some(n))?;
        if text.is_none() {
            self.discard([id])?;
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn note(id: &str) -> Value {
        json!({"id":id,"type":"quick","title":"Log","body":[],"bodyVersion":1,"links":[],"tags":[],"created":42})
    }

    #[test]
    fn quick_draft_survives_exit_without_a_save_and_cannot_cross_projects() {
        let temp = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(temp.path()).unwrap();
        let file = profile.personal();
        let source = json!({"version":3,"active":"personal","spaces":{
            "personal":{"areas":[],"notes":[note("q"),note("z")]},
            "other":{"areas":[],"notes":[note("q")]}
        }});
        fs::write(file, source.to_string()).unwrap();
        let store = Store::open(file, None).unwrap().store;
        let log = DraftLog::new(&profile, &store).unwrap();
        let job = log
            .checkpoint(&store, "q", None, "line one\nline two", false)
            .unwrap();
        job.finish().unwrap();
        drop(store);
        assert_eq!(fs::read_to_string(file).unwrap(), source.to_string());
        let next = Store::open(file, None).unwrap().store;
        assert_eq!(
            log.restore(&next).unwrap().public[0].1.as_str(),
            "line one\nline two"
        );
        let other = next.switch("other").unwrap().store;
        let second = DraftLog::new(&profile, &other).unwrap();
        assert!(second.restore(&other).unwrap().public.is_empty());
        assert!(log.checkpoint(&other, "q", None, "wrong", false).is_err());
        second
            .checkpoint(&other, "q", None, "other", false)
            .unwrap()
            .finish()
            .unwrap();
        profile.forget_camera_project(file, "other");
        assert!(second.restore(&other).unwrap().public.is_empty());
        let mut next = other.switch("personal").unwrap().store;
        assert_eq!(log.restore(&next).unwrap().public.len(), 1);
        log.discard(["q"]).unwrap();
        job.finish().unwrap();
        assert!(log.restore(&next).unwrap().public.is_empty());
        log.checkpoint(&next, "z", None, "deleted", false)
            .unwrap()
            .finish()
            .unwrap();
        next.set_deleted(&["z".to_owned()], true).unwrap();
        assert!(log.restore(&next).unwrap().public.is_empty());
        assert!(!log.has_file(file).unwrap());
    }

    #[test]
    fn quick_draft_submission_receipt_prevents_duplicates_but_preserves_uncommitted_text() {
        let temp = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(temp.path()).unwrap();
        let file = profile.personal();
        fs::write(file, json!({"areas":[],"notes":[note("q")]}).to_string()).unwrap();
        let mut opened = Store::open(file, None).unwrap();
        let layout = Layout::capture(&opened.file.maps);
        let store = &mut opened.store;
        let log = DraftLog::new(&profile, store).unwrap();
        store.add_quick_entry("q", "repeat").unwrap();
        store.save(&layout).unwrap();
        // Another identical line is intentional. Only the ID can deduplicate it.
        store.add_quick_entry("q", "repeat").unwrap();
        log.checkpoint(store, "q", None, "repeat", true)
            .unwrap()
            .finish()
            .unwrap();
        let disk = Store::open(file, None).unwrap();
        assert_eq!(log.restore(&disk.store).unwrap().public.len(), 1);
        drop(disk);
        store.save(&layout).unwrap();
        drop(opened);
        let disk = Store::open(file, None).unwrap();
        assert!(log.restore(&disk.store).unwrap().public.is_empty());
        assert!(!log.has_file(file).unwrap());
    }

    #[test]
    fn quick_draft_sealed_by_workspace_and_note_requires_fresh_authorization() {
        let temp = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(temp.path()).unwrap();
        let file = profile.personal();
        let private = crate::locked_note::protect(&note("hidden"), "draft-note-password").unwrap();
        let document = json!({"version":3,"active":"personal","spaces":{
            "personal":{"areas":[],"notes":[note("q"),private]}
        }});
        let password = "draft-space-password";
        let encrypted = Key::new(password)
            .unwrap()
            .seal(PROJECT, "", document.to_string().as_bytes())
            .unwrap();
        fs::write(file, encrypted).unwrap();
        let store = Store::open(file, Some(password)).unwrap().store;
        let secret = store.unlock("hidden", "draft-note-password").unwrap();
        let log = DraftLog::new(&profile, &store).unwrap();
        assert!(
            log.checkpoint(&store, "hidden", None, "wrong", false)
                .is_err()
        );
        assert!(
            log.checkpoint(&store, "q", Some(&secret), "wrong", false)
                .is_err()
        );
        let pending = log
            .checkpoint(&store, "hidden", Some(&secret), "private-123", false)
            .unwrap();
        let file_key = Arc::downgrade(store.key.as_ref().unwrap());
        let note_key = Arc::downgrade(&secret.access.key);
        log.checkpoint(&store, "q", None, "workspace-456", false)
            .unwrap()
            .finish()
            .unwrap();
        drop(secret);
        drop(store);
        assert!(file_key.upgrade().is_none() && note_key.upgrade().is_none());
        pending.finish().unwrap();
        let raw = fs::read_to_string(temp.path().join(FILE)).unwrap();
        assert!(!raw.contains("private-123") && !raw.contains("workspace-456"));
        assert!(!raw.contains("hidden") && !raw.contains(password));
        let next = Store::open(file, Some(password)).unwrap().store;
        let staged = log.restore(&next).unwrap();
        assert_eq!(staged.public.len(), 1);
        assert_eq!(staged.public[0].1.as_str(), "workspace-456");
        assert!(staged.private.contains("hidden"));
        let private = next.unlock("hidden", "draft-note-password").unwrap();
        assert_eq!(
            log.private_text(&next, &private).unwrap().unwrap().as_str(),
            "private-123"
        );
        let mut data: Value = serde_json::from_str(&raw).unwrap();
        data[1]["payload"] = data[0]["payload"].clone();
        fs::write(temp.path().join(FILE), data.to_string()).unwrap();
        assert!(log.private_text(&next, &private).is_err());
        log.discard(["hidden"]).unwrap();
        assert!(log.private_text(&next, &private).unwrap().is_none());
        profile.forget_cameras(file);
        assert!(!log.has_file(file).unwrap());
    }

    #[test]
    fn quick_draft_refuses_to_replace_an_unknown_or_corrupted_journal() {
        let temp = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(temp.path()).unwrap();
        let file = profile.personal();
        fs::write(file, json!({"areas":[],"notes":[note("q")]}).to_string()).unwrap();
        let opened = Store::open(file, None).unwrap();
        let log = DraftLog::new(&profile, &opened.store).unwrap();
        let journal = temp.path().join(FILE);
        fs::write(&journal, b"{corrupted").unwrap();
        assert!(log.restore(&opened.store).is_err());
        assert!(
            log.checkpoint(&opened.store, "q", None, "unchanged", false)
                .unwrap()
                .finish()
                .is_err()
        );
        assert_eq!(fs::read(journal).unwrap(), b"{corrupted");
    }
}
