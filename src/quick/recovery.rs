//! At most one timer and one in-flight write per input. The timer only
//! retains an entity ID and a weak view. No key crosses to a worker.
use super::*;
use std::time::Duration;
use videron_map::{
    profile::Profile,
    storage::{DraftCheckpoint, DraftLog},
};

const ERROR: &str = "Не удалось восстановить или обновить черновик быстрой записи";

#[derive(Default)]
pub(super) struct Recovery {
    log: Option<DraftLog>,
    private: HashSet<String>,
    staged: HashSet<String>,
    writing: Option<DraftCheckpoint>,
    // Only parked drafts explicitly present in this session are discarded
    // by "Discard and quit". Unvisited projects remain untouched.
    parked: HashMap<UndoSpace, DraftLog>,
}

impl QuickCapture {
    #[cfg(feature = "screenshots")]
    pub fn checkpoint_ready(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| !a.timer && !a.saved.is_empty())
            && self
                .recovery
                .writing
                .as_ref()
                .is_some_and(|job| job.finish().is_ok())
    }
    pub fn private_draft(&self, id: &str) -> bool {
        self.recovery.private.contains(id)
    }
    pub fn needs_draft_consent(&self, path: &Path) -> Result<bool, &'static str> {
        // The on-disk log also covers projects not opened since the last restart.
        if self.drafts_for_file(path) {
            return Ok(true);
        }
        self.has_disk_drafts(path)
    }
    pub fn has_disk_drafts(&self, path: &Path) -> Result<bool, &'static str> {
        match &self.recovery.log {
            Some(log) => log.has_file(path),
            None => Ok(false),
        }
    }
    fn finish_writing(&mut self) -> Result<(), &'static str> {
        if let Some(job) = self.recovery.writing.take() {
            job.finish()?;
        }
        Ok(())
    }
    pub(super) fn restore_drafts(
        &mut self,
        profile: Option<&Profile>,
        store: &Store,
    ) -> Result<(), &'static str> {
        self.recovery.private.clear();
        self.recovery.staged.clear();
        self.recovery.log = profile.and_then(|p| DraftLog::new(p, store));
        let Some(log) = &self.recovery.log else {
            return Ok(());
        };
        let restored = log.restore(store)?;
        self.recovery.private = restored.private;
        for (id, text) in restored.public {
            if !self.has_draft(&id) {
                self.drafts.push(Draft { id, text });
            }
        }
        Ok(())
    }
    pub fn published(&mut self) -> Result<(), &'static str> {
        if self.recovery.staged.is_empty() {
            return Ok(());
        }
        if let Some(log) = &self.recovery.log {
            log.discard(self.recovery.staged.iter().map(String::as_str))?;
        }
        self.recovery.staged.clear();
        Ok(())
    }
    pub(super) fn discard_drafts(&mut self) -> Result<(), &'static str> {
        self.finish_writing()?;
        if let Some(log) = &self.recovery.log {
            log.discard(
                self.drafts
                    .iter()
                    .map(|d| d.id.as_str())
                    .chain(self.active.iter().map(|a| a.id.as_str())),
            )?;
        }
        for (key, parked) in &self.other {
            if let Some(log) = self.recovery.parked.get(key) {
                log.discard(parked.iter().map(|d| d.id.as_str()))?;
            }
        }
        Ok(())
    }
    pub(super) fn forget_parked(&mut self, removed: impl Fn(&UndoSpace) -> bool) {
        self.other.retain(|key, _| !removed(key));
        self.recovery.parked.retain(|key, _| !removed(key));
    }

    pub(super) fn clear_unregistered_capture(&mut self) {
        // Preserve the draft owners of every other file. This also invalidates
        // a pending debounce callback, which looks up the active input by ID.
        let other = std::mem::take(&mut self.other);
        let parked = std::mem::take(&mut self.recovery.parked);
        *self = Self::default();
        self.other = other;
        self.recovery.parked = parked;
    }

    pub(super) fn park_log(&mut self, key: &UndoSpace) {
        if let Some(log) = self.recovery.log.clone() {
            self.recovery.parked.insert(key.clone(), log);
        }
    }
    pub(super) fn forget_deleted(&mut self, ids: &HashSet<&str>) -> Result<(), &'static str> {
        self.finish_writing()?;
        self.recovery
            .private
            .retain(|id| !ids.contains(id.as_str()));
        self.recovery.staged.retain(|id| !ids.contains(id.as_str()));
        if let Some(log) = &self.recovery.log {
            log.discard(ids.iter().copied())?;
        }
        Ok(())
    }
}

impl MapView {
    pub(crate) fn suspend_private_capture(&mut self, cx: &mut Context<Self>) {
        if self.quick.active.as_ref().is_some_and(|a| a.private) {
            self.flush_quick_draft(cx);
            if let Some(a) = self.quick.active.take()
                && !a.saved.trim().is_empty()
            {
                self.quick.recovery.private.insert(a.id);
            }
        }
    }

    pub(crate) fn checkpoint_before_removal(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        self.quick_snapshot(false, false, cx)
    }

    pub(crate) fn flush_quick_draft(&mut self, cx: &mut Context<Self>) {
        if let Err(message) = self.quick_snapshot(false, false, cx) {
            self.notice = Some(message);
        }
    }

    fn prepare_quick_checkpoint(
        &self,
        submitted: bool,
        cx: &App,
    ) -> Result<Option<DraftCheckpoint>, &'static str> {
        let Some(a) = self.quick.active.as_ref() else {
            return Ok(None);
        };
        let Some(log) = &self.quick.recovery.log else {
            return Ok(None);
        };
        let text = a.input.read(cx).as_str();
        if !submitted && text == a.saved.as_str() {
            return Ok(None);
        }
        let private = if a.private {
            Some(
                self.io
                    .private
                    .as_ref()
                    .filter(|n| n.id() == a.id)
                    .ok_or(ERROR)?,
            )
        } else {
            None
        };
        log.checkpoint(
            self.io.store.as_ref().ok_or(ERROR)?,
            &a.id,
            private,
            text,
            submitted,
        )
        .map(Some)
    }

    // Private payloads are already sealed with their note and/or space key.
    // Finish them in order even if the earlier writer is still queued.
    pub(crate) fn shutdown_captures(&self, cx: &App) -> [Option<DraftCheckpoint>; 2] {
        [
            self.quick.recovery.writing.clone(),
            self.prepare_quick_checkpoint(false, cx).ok().flatten(),
        ]
    }

    fn quick_snapshot(
        &mut self,
        background: bool,
        submitted: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        self.quick.finish_writing()?;
        let Some(job) = self.prepare_quick_checkpoint(submitted, cx)? else {
            return Ok(());
        };
        let a = self.quick.active.as_mut().expect("prepared capture");
        let text = a.input.read(cx).as_str();
        if submitted {
            self.quick.recovery.staged.insert(a.id.clone());
        } else {
            self.quick.recovery.staged.remove(&a.id);
        }
        let saved = Zeroizing::new(text.to_owned());
        let entity = a.input.entity_id();
        if background {
            self.quick.recovery.writing = Some(job.clone());
            let task = cx.background_spawn(async move { job.finish() });
            cx.spawn(async move |view, cx| {
                if let Err(message) = task.await {
                    let _ = view.update(cx, |v, cx| {
                        if let Some(a) = v
                            .quick
                            .active
                            .as_mut()
                            .filter(|a| a.input.entity_id() == entity)
                        {
                            a.error = Some(message);
                            a.saved = Zeroizing::new(String::new());
                        } else {
                            v.notice = Some(message);
                        }
                        cx.notify();
                    });
                }
            })
            .detach();
        } else {
            job.finish()?;
        }
        a.saved = saved;
        Ok(())
    }

    pub(super) fn schedule_quick_draft(&mut self, cx: &mut Context<Self>) {
        let Some(a) = self.quick.active.as_mut() else {
            return;
        };
        let field = a.input.read(cx);
        if a.timer || field.composing() || field.as_str() == a.saved.as_str() {
            return;
        }
        a.timer = true;
        let entity = a.input.entity_id();
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
            let _ = view.update(cx, |v, cx| {
                let Some(a) = v
                    .quick
                    .active
                    .as_mut()
                    .filter(|a| a.input.entity_id() == entity)
                else {
                    return;
                };
                a.timer = false;
                if !a.input.read(cx).composing()
                    && let Err(message) = v.quick_snapshot(true, false, cx)
                {
                    if let Some(a) = &mut v.quick.active {
                        a.error = Some(message);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn open_private_draft(&mut self, id: &str) -> Result<String, &'static str> {
        if !self.quick.private_draft(id) {
            return Ok(String::new());
        }
        let log = self.quick.recovery.log.as_ref().ok_or(ERROR)?;
        let store = self.io.store.as_ref().ok_or(ERROR)?;
        let private = self
            .io
            .private
            .as_ref()
            .filter(|p| p.id() == id)
            .ok_or(ERROR)?;
        let text = log.private_text(store, private)?;
        self.quick.recovery.private.remove(id);
        Ok(text
            .map(|mut s| std::mem::take(&mut *s))
            .unwrap_or_default())
    }
    pub(super) fn discard_quick_draft(&mut self) -> Result<(), &'static str> {
        self.quick.finish_writing()?;
        if let Some(a) = &self.quick.active
            && let Some(log) = &self.quick.recovery.log
        {
            log.discard([a.id.as_str()])?;
            self.quick.recovery.private.remove(&a.id);
        }
        Ok(())
    }

    pub(super) fn quick_submitted(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // Keep a receipt until the normal save is acknowledged. On restart
        // the recovered document, including its autosave journal, wins.
        if let Err(message) = self.quick_snapshot(false, true, cx) {
            self.notice = Some(message);
        }
        self.quick.active = None;
        self.quick.menu = false;
        self.focus.focus(w, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{DraftLog, Profile, QuickCapture, Store};
    use std::fs;

    #[test]
    fn forget_workspace_removes_active_and_parked_drafts_only_for_that_file() {
        let temp = tempfile::tempdir().unwrap();
        let mut profile = Profile::load_in(&temp.path().join("profile")).unwrap();
        let spaces = ["first", "second", "third"].map(|name| {
            let dir = temp.path().join(name);
            fs::create_dir(&dir).unwrap();
            let path = dir.join("Videron.space");
            // Intentionally reuse the note ID across three independent files.
            let source = serde_json::json!({"name":name, "areas":[], "notes":[{
                "id":"q", "type":"quick", "title":"Log", "body":[],
                "bodyVersion":1,"links":[],"tags":[],"created":42
            }]});
            fs::write(&path, source.to_string()).unwrap();
            let f = Store::open(&path, None).unwrap();
            profile.activate(f.store.path(), false).unwrap();
            DraftLog::new(&profile, &f.store)
                .unwrap()
                .checkpoint(&f.store, "q", None, name, false)
                .unwrap()
                .finish()
                .unwrap();
            f
        });
        let mut quick = QuickCapture::default();
        quick
            .install(&spaces[2].store, &spaces[2].file.maps, Some(&profile))
            .unwrap();
        assert!(!quick.drafts_for_file(spaces[0].store.path()));
        assert!(quick.needs_draft_consent(spaces[0].store.path()).unwrap());
        assert!(!quick.needs_draft_consent(profile.personal()).unwrap());
        for f in &spaces {
            quick
                .install(&f.store, &f.file.maps, Some(&profile))
                .unwrap();
            assert!(quick.has_draft("q"));
        }
        let [first, second, current] = &spaces;
        // A failed catalog write must not remove the last checkpoint,
        // even for the project that the stale profile treats as active.
        let mut stale = profile.clone();
        profile.activate(second.store.path(), false).unwrap();
        assert!(stale.forget(current.store.path()).is_err());
        assert_eq!(quick.drafts[0].text.as_str(), "third");
        let mut restart = QuickCapture::default();
        restart
            .install(&current.store, &current.file.maps, Some(&profile))
            .unwrap();
        assert_eq!(restart.drafts[0].text.as_str(), "third");
        profile.activate(current.store.path(), false).unwrap();

        let path = first.store.path();
        profile.forget(path).unwrap();
        quick.unregister_file(path);
        assert!(!quick.drafts_for_file(path));
        assert!(!quick.needs_draft_consent(path).unwrap());
        assert!(quick.recovery.parked.keys().all(|k| !k.for_file(path)));
        assert_eq!(quick.drafts[0].text.as_str(), "third");

        let path = current.store.path();
        profile.forget(path).unwrap();
        quick.unregister_file(path);
        quick
            .install(&second.store, &second.file.maps, Some(&profile))
            .unwrap();
        assert_eq!(quick.drafts[0].text.as_str(), "second");
        assert!(!quick.drafts_for_file(path));
        assert_eq!(quick.total(), 1);
        for f in [first, current] {
            profile.activate(f.store.path(), false).unwrap();
            quick
                .install(&f.store, &f.file.maps, Some(&profile))
                .unwrap();
            assert!(!quick.has_draft("q"));
            assert!(f.store.path().is_file());
        }
    }
}
