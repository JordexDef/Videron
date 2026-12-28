//! A background write owns a snapshot, never the editor. On completion we
//! advance only the on-disk base so a newer change cannot be overwritten.
use super::*;
use std::time::Duration;
use videron_map::{
    save_layout::Layout,
    storage::{Archive, Checkpoint, Store},
};

const QUIET: Duration = Duration::from_millis(320);
const MAX_WAIT: Duration = Duration::from_millis(1400);
// Staging replaces the local recovery journal immediately. Only the creation
// of immutable shared history waits for a pause in a burst of edits.
const HISTORY_QUIET: Duration = Duration::from_millis(1500);
const HISTORY_MAX_WAIT: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(10);

pub(super) enum AfterWrite {
    Save(bool),
    RequestClose,
    Protect,
    Extension(extension_ui::CatalogEdit),
    Switch(session::Target),
    Relocate(std::path::PathBuf, std::path::PathBuf),
    Confirm,
    Discard,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Feedback {
    Idle,
    Queued,
    Writing,
    Saved,
    Failed,
}

impl Feedback {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Idle => "Сохранить",
            Self::Queued => "Изменено",
            Self::Writing => "Сохраняю…",
            Self::Saved => "Сохранено",
            Self::Failed => "Повторить сохранение",
        }
    }
}

#[derive(Default)]
pub(super) struct Queue {
    board: u64,
    pub(super) seq: u64,
    staged_seq: Option<u64>,
    first: Option<Instant>,
    last: Option<Instant>,
    timer: Option<Task<()>>,
    retry: Option<Instant>,
    cached: Option<Layout>,
    pub after: Option<AfterWrite>,
    pub running: bool,
    pub error: Option<&'static str>,
    saved: bool,
    published_at: Option<Instant>,
}
impl Queue {
    fn touch(&mut self, now: Instant) {
        self.seq = self.seq.wrapping_add(1);
        self.first.get_or_insert(now);
        self.last = Some(now);
        self.retry = None;
        self.timer = None;
        self.saved = false;
        self.published_at = None;
    }
    fn due(&self, shared: bool) -> Option<Instant> {
        let (quiet, cap) = if shared {
            (HISTORY_QUIET, HISTORY_MAX_WAIT)
        } else {
            (QUIET, MAX_WAIT)
        };
        Some((self.first? + cap).min(self.last? + quiet))
    }

    fn retry_write(&mut self, now: Instant) {
        // A failed explicit save may have no queued editor change. It still
        // needs to verify the disk base before the exchange can start.
        if !self.dirty() {
            self.touch(now);
        }
        self.timer = None;
        self.retry = None;
    }
    pub fn staged(&self) -> bool {
        self.staged_seq == Some(self.seq)
    }
    pub fn saved(&self) -> bool {
        self.saved && self.first.is_none() && self.error.is_none()
    }
    // A cached clean state is not a new disk acknowledgement.
    pub fn published_at(&self) -> Option<Instant> {
        self.published_at.filter(|_| self.saved() && !self.running)
    }
    pub fn dirty(&self) -> bool {
        self.first.is_some() || self.running
    }
    // A staged draft can wait for the user indefinitely. Only an active
    // write gets a progress indicator, and only a clean save gets a check.
    pub(super) fn feedback(&self) -> Feedback {
        // Retain a previous failure until the retry commits, but display
        // progress while that retry is actually writing.
        if self.running {
            Feedback::Writing
        } else if self.error.is_some() {
            Feedback::Failed
        } else if self.first.is_some() {
            Feedback::Queued
        } else if self.saved() {
            Feedback::Saved
        } else {
            Feedback::Idle
        }
    }
    pub fn label(&self) -> &'static str {
        match self.feedback() {
            Feedback::Failed => "Повторить попытку",
            Feedback::Queued => "Сохранить",
            other => other.label(),
        }
    }
    pub fn reset(&mut self, board: u64, saved: bool) {
        *self = Self {
            board,
            saved,
            ..Self::default()
        };
    }
}

enum Done {
    Staged(Checkpoint),
    Saved(Store, Archive),
}

impl MapView {
    pub(super) fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if self.io.store.is_none() || !session::autosaves(cx) {
            return;
        }
        self.io.auto.touch(Instant::now());
        self.autosave(cx);
        cx.notify();
    }

    pub(super) fn loaded_for_saving(&mut self, cx: &mut Context<Self>) {
        self.io.auto.reset(self.board.revision(), false);
        self.io.shared = Default::default();
        if let Some(store) = self.io.store.as_ref().filter(|s| s.shared_folder()) {
            self.io.shared.deferred = self
                .library
                .profile
                .as_ref()
                .and_then(|profile| store.deferred_revision(profile));
            self.io.shared.draft = store
                .undo_space()
                .and_then(|space| self.access.comparisons.remove(&space));
        }
        self.reset_project_watch();
        self.watch_folder(cx);
        self.check_cleanup(cx);
        if let Some(store) = &self.io.store {
            if store.recovered() {
                self.notice = Some("Правки после сбоя восстановлены");
                self.io.auto.touch(Instant::now());
                self.io.auto.staged_seq = Some(self.io.auto.seq);
            } else if let Some(warning) = store.recovery_warning() {
                self.notice = Some(warning);
            }
        }
        self.autosave(cx);
    }

    pub(super) fn after_write(&mut self, action: AfterWrite, cx: &mut Context<Self>) {
        self.io.auto.after = Some(action);
        self.io.busy = Some("Завершаю сохранение…");
        cx.notify();
    }

    // Keep requests with the working copy's watchers. Replacing the project,
    // pausing its link or locking the session drops the corresponding request.
    fn sync_requested(&self) -> bool {
        self.io.shared.requested || self.library.server.transfer.requested
    }

    pub(super) fn flush_for_sync(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.commit_data_cell(cx);
        if !self.io.auto.running && self.io.auto.error.is_some() {
            // Folder comparison can reconcile the local draft with another
            // writer's revision. Server delivery requires a checked save.
            if self.io.shared.requested {
                self.check_folder(true, None, cx);
                cx.notify();
                return;
            }
            if self.library.server.transfer.requested {
                self.io.auto.retry_write(Instant::now());
            }
        }
        self.io.auto.timer = None;
        self.sync_autosave(w, cx);
        cx.notify();
    }

    pub(super) fn resume_manual_sync(&mut self, cx: &mut Context<Self>) {
        if !self.sync_requested()
            || self.io.auto.dirty()
            || self.io.auto.error.is_some()
            || self.access.writing
            || self.io.blocked()
            || self.io.closing
            || self.shielded()
            || session::pending(cx)
            || self.library.server.transfer.busy
            || self.io.shared.busy
        {
            return;
        }
        if self.io.shared.requested {
            self.check_folder(true, None, cx);
        } else {
            self.poll_project(true, cx);
        }
    }

    pub(super) fn sync_autosave(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.io.store.is_none() || !session::autosaves(cx) {
            return;
        }
        if !self.io.auto.running
            && let Some(next) = self.io.auto.after.take()
        {
            self.io.busy = None;
            match next {
                AfterWrite::Protect => {
                    self.protection_action(space_protection::Action::Open, w, cx)
                }
                AfterWrite::Save(close) => self.save_file(close, cx),
                AfterWrite::RequestClose => self.resume_close(w, cx),
                AfterWrite::Switch(target) => self.switch_to(target, cx),
                AfterWrite::Relocate(source, folder) => self.relocate_workspace(source, folder, cx),
                AfterWrite::Extension(edit) => self.edit_extensions(edit, cx),
                AfterWrite::Confirm => self.dialog_action(Action::DialogOk, w, cx),
                AfterWrite::Discard => self.dialog_action(Action::Discard, w, cx),
            }
            return;
        }
        if self.io.auto.board != self.board.revision() && self.draft.is_none() {
            if let Some(store) = &self.io.store {
                store.refresh_tints(&mut self.maps[FOLDERS..]);
            }
            self.io.auto.cached = None;
            self.io.auto.board = self.board.revision();
            self.io.auto.touch(Instant::now());
        }
        self.autosave(cx);
        self.resume_manual_sync(cx);
    }

    pub(super) fn autosave(&mut self, cx: &mut Context<Self>) {
        if self.io.auto.first.is_none()
            || self.io.auto.running
            || self.io.auto.timer.is_some()
            || self.access.writing
            || self.io.busy.is_some()
            || self.io.closing
            || self.io.confirming_close()
            || self.shielded()
            || self.draft.is_some()
            || !session::autosaves(cx)
            || session::pending(cx)
        {
            return;
        }
        let Some(mut store) = self.io.store.clone() else {
            return;
        };
        let now = Instant::now();
        let draft = self.rename_draft(cx);
        let force = self.sync_requested() && draft.is_none();
        let q = &mut self.io.auto;
        let staged = q.staged();
        if staged && draft.is_some() && q.retry.is_none() {
            return;
        }
        let due = q.due(store.shared_folder()).unwrap();
        let next = q.retry.unwrap_or(if staged && !force { due } else { now });
        if next > now {
            let timer = cx.background_executor().timer(next - now);
            q.timer = Some(cx.spawn(async move |view, cx| {
                timer.await;
                let _ = view.update(cx, |v, cx| {
                    v.io.auto.timer = None;
                    v.autosave(cx);
                    cx.notify()
                });
            }));
            return;
        }
        let seq = q.seq;
        let publish = draft.is_none() && (force || now >= due);
        let layout = q
            .cached
            .get_or_insert_with(|| Layout::capture(&self.maps[FOLDERS..]))
            .clone();
        q.running = true;
        q.retry = None;
        self.access.writing = true;
        let work = cx.background_spawn(async move {
            if let Some((id, mut private, title)) = draft {
                store.rename(&id, private.as_mut(), &title)?;
            }
            if force && !staged && !store.changed(&layout) {
                // Undo may have made this snapshot clean after a failure.
                // Unlike a bare clean checkpoint, flush also checks the digest.
                store.flush(&layout)?;
                return Ok(Done::Staged(Checkpoint::Clean));
            }
            if !staged {
                let checkpoint = store.checkpoint(&layout)?;
                if !publish || checkpoint == Checkpoint::Clean {
                    return Ok(Done::Staged(checkpoint));
                }
            }
            let history = store.save(&layout)?;
            Ok::<_, &'static str>(Done::Saved(store, history))
        });
        let window = self.access.window.expect("file window");
        cx.spawn(async move |view, cx| {
            let result = work.await;
            // Do not wait for a paint to resume a queued Ctrl+S, switch or
            // close. A hidden or minimized window may never receive one.
            let _ = window.update(cx, |_, w, cx| {
                let _ = view.update(cx, |v, cx| {
                    let q = &mut v.io.auto;
                    q.running = false;
                    let current = q.seq == seq;
                    let result = result.and_then(|outcome| {
                        match outcome {
                            Done::Staged(Checkpoint::Staged) => {
                                q.staged_seq = Some(seq);
                                return Ok(());
                            }
                            Done::Staged(Checkpoint::Clean) => {}
                            Done::Saved(store, history) => {
                                v.io.store
                                    .as_mut()
                                    .expect("writer retains its window")
                                    .acknowledge(store)?;
                                v.archive.source = history;
                                v.archive.list = None;
                                if let Some(e) =
                                    v.io.store.as_ref().and_then(Store::recovery_warning)
                                {
                                    v.notice = Some(e);
                                }
                            }
                        }
                        q.staged_seq = None;
                        if current {
                            q.first = None;
                            q.last = None;
                            q.saved = true;
                            q.published_at = Some(Instant::now());
                        } else {
                            q.first = q.last;
                        }
                        Ok(())
                    });
                    if current
                        && publish
                        && result.is_ok()
                        && let Err(message) = v.quick.published()
                    {
                        v.notice = Some(message);
                    }
                    let previous = q.error;
                    q.error = result.err();
                    if current && let Some(error) = q.error {
                        q.retry = Some(Instant::now() + RETRY);
                        if v.sync_requested() {
                            v.io.shared.requested = false;
                            // Keep one server request on this binding through
                            // the retry delay. A failed write cannot send it.
                            v.io.error = Some(error);
                            v.notice = Some(error);
                        }
                    } else if current
                        && publish
                        && v.library.server.transfer.requested
                        && let Some(error) = previous
                    {
                        if v.io.error == Some(error) {
                            v.io.error = None;
                        }
                        if v.notice == Some(error) {
                            v.notice = None;
                        }
                    }
                    v.wrote(cx);
                    if !v.shielded() && !session::pending(cx) {
                        v.sync_autosave(w, cx);
                        if current
                            && publish
                            && result.is_ok()
                            && v.library.server.transfer.link.is_some()
                        {
                            v.poll_project(false, cx);
                        }
                    }
                });
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Instant, MAX_WAIT, QUIET, Queue};

    #[test]
    fn server_retry_skips_backoff_without_losing_a_staged_revision() {
        let now = Instant::now();
        let mut q = Queue::default();
        q.touch(now);
        q.staged_seq = Some(q.seq);
        q.error = Some("disk");
        q.retry = Some(now + super::RETRY);
        let seq = q.seq;
        q.retry_write(now);
        assert!(q.retry.is_none() && q.dirty() && q.staged());
        assert_eq!(q.seq, seq);
        assert_eq!(q.error, Some("disk"));
        q.reset(0, true);
        q.error = Some("changed");
        q.retry_write(now);
        assert!(q.dirty() && !q.staged() && !q.saved());
    }

    #[test]
    fn queued_drafts_do_not_spin_and_clean_loads_do_not_claim_a_new_save() {
        use super::Feedback;
        let mut q = Queue::default();
        q.reset(0, false);
        assert_eq!(q.feedback(), Feedback::Idle);
        q.touch(Instant::now());
        assert_eq!(q.feedback(), Feedback::Queued);
        q.running = true;
        assert_eq!(q.feedback(), Feedback::Writing);
        q.running = false;
        q.staged_seq = Some(q.seq);
        assert_eq!(q.feedback(), Feedback::Queued);
        q.error = Some("disk");
        assert_eq!(q.feedback(), Feedback::Failed);
        q.retry_write(Instant::now());
        q.running = true;
        assert_eq!(q.feedback(), Feedback::Writing);
        assert_eq!(q.error, Some("disk"));
        q.running = false;
        assert_eq!(q.feedback(), Feedback::Failed);
        q.reset(0, true);
        assert_eq!(q.feedback(), Feedback::Saved);
        q.touch(Instant::now());
        assert_eq!(q.feedback(), Feedback::Queued);
    }

    #[test]
    fn save_feedback_only_applies_to_the_current_successful_revision() {
        let now = Instant::now();
        let mut q = Queue::default();
        q.reset(0, true);
        assert!(q.published_at().is_none());
        q.published_at = Some(now);
        assert_eq!(q.published_at(), Some(now));
        q.error = Some("disk");
        assert!(q.published_at().is_none());
        q.error = None;
        q.touch(now);
        assert!(q.published_at().is_none());
    }

    #[test]
    fn shared_history_groups_short_pauses_but_checkpoints_every_new_edit() {
        let mut q = Queue::default();
        let start = Instant::now();
        q.touch(start);
        q.staged_seq = Some(q.seq);
        assert!(q.staged());
        for n in 1..=6 {
            let at = start + Duration::from_millis(800 * n);
            q.touch(at);
            assert!(!q.staged());
            q.staged_seq = Some(q.seq);
            assert_eq!(
                q.due(true),
                Some((start + Duration::from_secs(5)).min(at + Duration::from_millis(1500)))
            );
        }
        q.reset(0, true);
        assert_eq!(q.due(true), None);
        q.touch(start + Duration::from_secs(7));
        assert_eq!(q.due(true), Some(start + Duration::from_millis(8500)));
    }

    #[test]
    fn quiet_period_is_bounded_even_while_editing_and_resets_after_publication() {
        let mut q = Queue::default();
        let start = Instant::now();
        assert_eq!(q.due(false), None);
        q.touch(start);
        assert_eq!(q.due(false), Some(start + QUIET));
        for n in 1..=12 {
            q.touch(start + Duration::from_millis(n * 100));
        }
        assert_eq!(q.due(false), Some(start + MAX_WAIT));
        q.reset(0, true);
        assert!(q.saved() && !q.dirty());
    }
}
