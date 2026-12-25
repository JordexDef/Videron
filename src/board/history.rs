//! An undo step is removed only after successful replay or explicit skip.
//! A drop and the resulting layout animation share one reversible change.
use super::{
    Appearance, Board, Change, FolderMap, HISTORY_LIMIT, Outcome, Page, Result, STALE, Step,
    UndoConflict, attached, owners,
};

// A style edit follows the note ID within its folder, independent of paint
// order, selection and any content edits made since the original change.
pub(super) struct AppearanceEdit {
    page: usize,
    folder: String,
    id: String,
    from: Appearance,
    to: Appearance,
}
impl AppearanceEdit {
    fn target(maps: &[FolderMap], page: usize, id: &str) -> Result<usize> {
        if page != 0 && !attached(&owners(maps)?, page) {
            return Err(STALE);
        }
        let map = maps.get(page).ok_or(STALE)?;
        if map.scene.active() {
            return Err(STALE);
        }
        let mut matches = map
            .scene
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.id == id);
        let (index, _) = matches.next().ok_or(STALE)?;
        if matches.next().is_some() {
            return Err(STALE);
        }
        Ok(index)
    }

    fn apply(&mut self, maps: &mut [FolderMap]) -> Result<Outcome> {
        let index = Self::target(maps, self.page, &self.id)?;
        let map = &mut maps[self.page];
        if self.folder != map.id
            || map.scene.settling()
            || map.scene.nodes[index].appearance != self.from
        {
            return Err(STALE);
        }
        map.scene.nodes[index].set_appearance(self.to);
        std::mem::swap(&mut self.from, &mut self.to);
        Ok(Outcome::page(self.page))
    }
}

impl Board {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() || self.settling.is_some()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty() && self.settling.is_none()
    }

    pub fn undo_conflict(&self) -> Option<UndoConflict> {
        self.undo_conflict
    }

    /// Only an explicit skip drops the rejected step. Nothing was undone, so
    /// there is no corresponding redo and no layout change to save.
    pub fn skip_stale_undo(&mut self, conflict: UndoConflict) -> bool {
        if self.undo_conflict != Some(conflict) {
            return false;
        }
        self.undo_conflict = None;
        self.undo.pop_back().is_some()
    }

    /// Local serial for committed layout edits. Selection, camera movement,
    /// preview gestures and animation frames do not require a disk snapshot.
    /// Compare only within the same loaded board, separately from note edits.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
    pub(super) fn settle(&mut self, maps: &mut [FolderMap], change: Change) {
        self.undo_conflict = None;
        // Checkpoint the user's drop or pin before physics runs. The whole
        // gesture still counts as a single undo step after settling.
        if change.changed() {
            self.bump_revision();
        }
        let running = maps[change.after.page].scene.settling();
        self.settling = Some(change);
        if !running {
            self.finish(maps);
        }
    }
    pub(super) fn push(&mut self, step: Step) {
        self.bump_revision();
        self.remember(step);
    }
    fn remember(&mut self, step: Step) {
        self.undo_conflict = None;
        self.undo.push_back(step);
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.pop_front();
        }
        self.redo.clear();
    }
    pub fn finish(&mut self, maps: &mut [FolderMap]) {
        if let Some(mut pending) = self.settling.take() {
            let i = pending.after.page;
            let Some(map) = maps.get_mut(i) else {
                return;
            };
            let scene = &mut map.scene;
            let invalid = std::mem::take(&mut scene.layout_interrupted)
                || scene
                    .settling
                    .as_ref()
                    .is_some_and(|s| !s.is_current(&scene.nodes));
            scene.finish_layout();
            scene.history = Default::default();
            if invalid {
                return;
            }
            // Only neighbours' positions may change while a move settles.
            // Never adopt a simultaneous regroup or a remote ink movement.
            let follow_arrangement = self.redo.is_empty()
                && matches!(self.undo.back(), Some(Step::Arrange(_)))
                && !pending.changed();
            let mut moved = false;
            for (note, live) in pending.to[0].nodes.iter_mut().zip(&scene.nodes) {
                moved |= note.pos != live.pos;
                note.pos = live.pos;
            }
            if pending.to[0].matches_live(maps) {
                if moved {
                    self.bump_revision();
                    if follow_arrangement
                        && let Some(Step::Arrange(edit)) = self.undo.back_mut()
                        && edit.follow_physics(&pending.from[0], &pending.to[0])
                    {
                        return;
                    }
                }
                if pending.changed() {
                    pending.swap();
                    self.remember(Step::Layout(pending));
                }
            }
        }
    }
    pub fn auto_or_pin(&mut self, maps: &mut [FolderMap], index: usize, pin: bool) {
        self.finish(maps);
        // Pausing physics only changes a view preference. There is no
        // new layout to compare or remember, even on a very large map.
        if !pin && maps[index].scene.automatic() {
            maps[index].scene.set_automatic(false);
            return;
        }
        let from = Page::read(maps, index);
        let scene = &mut maps[index].scene;
        if pin {
            scene.toggle_pins()
        } else {
            scene.set_automatic(!scene.automatic())
        }
        let at = Outcome::page(index);
        let change = Change {
            from: vec![from],
            to: vec![Page::read(maps, index)],
            before: at,
            after: at,
        };
        self.settle(maps, change);
    }
    /// Apply all public appearance fields to one note in a single undo step.
    /// An unchanged style preserves both the revision and the redo stack.
    pub fn change_appearance(
        &mut self,
        maps: &mut [FolderMap],
        page: usize,
        id: &str,
        style: Appearance,
    ) -> Result<bool> {
        if !style.valid() {
            return Err("Некорректное оформление заметки");
        }
        let index = AppearanceEdit::target(maps, page, id)?;
        let previous = maps[page].scene.nodes[index].appearance;
        if previous == style {
            return Ok(false);
        }
        // Only a real edit should stop the previous layout animation. Finishing
        // a layout commits positions without changing note membership or order.
        self.finish(maps);
        let map = &mut maps[page];
        if map.scene.settling() {
            return Err(STALE);
        }
        map.scene.nodes[index].set_appearance(style);
        self.push(Step::Appearance(AppearanceEdit {
            page,
            folder: map.id.clone(),
            id: id.into(),
            from: style,
            to: previous,
        }));
        Ok(true)
    }

    /// Only a successful change on the map or in a preview gets a step. Editor changes
    /// belong to that note's own history. No note body is held by the board.
    pub fn record_link(&mut self, from: &str, to: &str, page: usize, added: bool) {
        self.push(Step::Link {
            added,
            from: from.into(),
            to: to.into(),
            page,
        });
    }

    /// Once the same directed pair is edited in another history, an older
    /// board step must not take ownership of the replacement link.
    pub fn forget_link(&mut self, from: &str, to: &str) {
        let keep = |step: &Step| !matches!(step, Step::Link { from: a, to: b, .. } if a == from && b == to);
        if self.undo.back().is_some_and(|step| !keep(step)) {
            self.undo_conflict = None;
        }
        self.undo.retain(keep);
        self.redo.retain(keep);
    }

    pub fn history(&mut self, maps: &mut [FolderMap], redo: bool) -> Result<Outcome> {
        self.apply_history(maps, redo, None)
    }

    pub fn history_with_store(
        &mut self,
        maps: &mut [FolderMap],
        redo: bool,
        store: &mut crate::storage::Store,
    ) -> Result<Outcome> {
        self.apply_history(maps, redo, Some(store))
    }

    fn apply_history(
        &mut self,
        maps: &mut [FolderMap],
        redo: bool,
        store: Option<&mut crate::storage::Store>,
    ) -> Result<Outcome> {
        self.undo_conflict = None;
        self.finish(maps);
        // A caller without the note store cannot replay links or deletions.
        // That is not evidence that the underlying edit is obsolete.
        let can_skip = !redo
            && (store.is_some()
                || self.history_deleted_ids(false).is_none()
                    && !matches!(self.undo.back(), Some(Step::Link { .. })));
        let mut cmd = if redo {
            self.redo.pop()
        } else {
            self.undo.pop_back()
        }
        .ok_or("Нет действий")?;
        // Keep fallible operations in replay. An early return there must never
        // silently discard this step and expose an older action to Ctrl+Z.
        let result = match self.replay(&mut cmd, maps, redo, store) {
            Ok(outcome) => outcome,
            Err(msg) => {
                if redo {
                    self.redo.push(cmd);
                } else {
                    self.undo.push_back(cmd);
                    if can_skip && msg == STALE {
                        use std::sync::atomic::{AtomicU64, Ordering};
                        static SERIAL: AtomicU64 = AtomicU64::new(1);
                        self.undo_conflict =
                            Some(UndoConflict(SERIAL.fetch_add(1, Ordering::Relaxed)));
                    }
                }
                return Err(msg);
            }
        };
        if redo {
            self.undo.push_back(cmd);
        } else {
            self.redo.push(cmd);
        }
        self.bump_revision();
        Ok(result)
    }

    fn replay(
        &mut self,
        cmd: &mut Step,
        maps: &mut [FolderMap],
        redo: bool,
        store: Option<&mut crate::storage::Store>,
    ) -> Result<Outcome> {
        match cmd {
            Step::Delete { deletion, .. } => store
                .ok_or(STALE)
                .and_then(|store| deletion.apply(maps, &mut self.graph, store, redo)),
            Step::Batch(batch) => batch.apply(maps, &mut self.graph, store, redo),
            Step::Pins(edit) => edit.apply(maps, redo),
            Step::Appearance(edit) => edit.apply(maps),
            Step::Arrange(edit) => edit.apply(maps, redo),
            Step::Layout(change) | Step::Placement { change, .. } => {
                let result = change.replay(maps, &self.graph)?;
                change.swap();
                Ok(result)
            }
            Step::Rename(rename) => rename.apply(maps),
            Step::Stage(edit) => Ok(edit.apply(maps)?.0),
            Step::Link {
                from,
                to,
                page,
                added,
            } => {
                let store = store.ok_or(STALE)?;
                let nodes = &maps.get(*page).ok_or(STALE)?.scene.nodes;
                if !nodes.iter().any(|n| n.id == *from)
                    || !maps
                        .iter()
                        .any(|map| map.scene.nodes.iter().any(|n| n.id == *to))
                {
                    return Err(STALE);
                }
                let mut next = store.clone();
                if !next.set_link(from, to, redo == *added)? {
                    return Err(STALE);
                }
                next.refresh_connections(self, maps)?;
                *store = next;
                Ok(Outcome::page(*page))
            }
        }
    }
}
