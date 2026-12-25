//! Logical deletion in the active session. Records keep their original slots
//! in Store, including links between two deleted notes. Only incoming links
//! from surviving notes need sparse inverse edits.
use super::*;

impl Store {
    pub(crate) fn deleted_count(&self) -> usize {
        self.removed.len()
    }

    pub(crate) fn live_count(&self) -> usize {
        self.original.index.len() - self.removed.len()
    }

    pub(crate) fn set_deleted(&mut self, ids: &[String], deleted: bool) -> Result<()> {
        let targets: HashSet<_> = ids.iter().map(String::as_str).collect();
        if ids.is_empty()
            || targets.len() != ids.len()
            || ids.iter().any(|id| {
                !self.original.index.contains_key(id) || self.removed.contains(id) == deleted
            })
        {
            return Err(BAD_NOTE);
        }
        if deleted {
            let mut incoming = HashMap::<String, Vec<(usize, usize)>>::new();
            let mut changes = Vec::new();
            for record in self.live_notes() {
                let id = record["id"].as_str().ok_or(BAD_NOTE)?;
                if targets.contains(id) {
                    continue;
                }
                let Some(links) = record["links"].as_array() else {
                    continue;
                };
                let index = self.original.index[id];
                let mut changed = false;
                for (pos, link) in links.iter().enumerate() {
                    let target = link.as_str().ok_or(BAD_NOTE)?;
                    if targets.contains(target) {
                        incoming
                            .entry(target.into())
                            .or_default()
                            .push((index, pos));
                        changed = true;
                    }
                }
                if changed {
                    crate::locked_note::validate(record)?;
                    let mut next = record.clone();
                    next["links"]
                        .as_array_mut()
                        .ok_or(BAD_NOTE)?
                        .retain(|v| !targets.contains(v.as_str().unwrap_or_default()));
                    changes.push((index, Arc::new(next)));
                }
            }
            Arc::make_mut(&mut self.edits).extend(changes);
            Arc::make_mut(&mut self.incoming).extend(incoming);
            Arc::make_mut(&mut self.removed).extend(ids.iter().cloned());
        } else {
            // Merge with the latest survivor. It may have acquired a new
            // title, body, sealed payload or unrelated link after Delete.
            let mut by_source = HashMap::<usize, Vec<(usize, &str)>>::new();
            for id in ids {
                if let Some(positions) = self.incoming.get(id) {
                    for &(index, pos) in positions {
                        by_source.entry(index).or_default().push((pos, id));
                    }
                }
            }
            let mut changes = Vec::with_capacity(by_source.len());
            for (index, mut add) in by_source {
                // The source may have been deleted independently. Keep the
                // edge on its hidden record without making that source live.
                // New notes can exist only in the overlay.
                let record = self
                    .edits
                    .get(&index)
                    .map(Arc::as_ref)
                    .unwrap_or_else(|| self.original_note(index));
                crate::locked_note::validate(record)?;
                let mut next = record.clone();
                let links = next["links"].as_array_mut().ok_or(BAD_NOTE)?;
                add.sort_unstable_by_key(|(pos, _)| *pos);
                let mut live = std::mem::take(links).into_iter();
                links.reserve(live.len() + add.len());
                for (pos, target) in add {
                    links.extend(live.by_ref().take(pos.saturating_sub(links.len())));
                    links.push(target.into());
                }
                links.extend(live);
                changes.push((index, Arc::new(next)));
            }
            // Deleting another target while this source was hidden did not
            // visit its outgoing links. Move just those edges to the other
            // deletion's inverse patch. They must not leak into a live note
            // or its file, even if the other deletion is never undone.
            let mut deferred = Vec::new();
            if self.removed.len() > targets.len() {
                for id in ids {
                    let index = self.original.index[id];
                    let record = self
                        .edits
                        .get(&index)
                        .map(Arc::as_ref)
                        .unwrap_or_else(|| self.original_note(index));
                    let Some(links) = record["links"].as_array() else {
                        continue;
                    };
                    let start = deferred.len();
                    for (pos, link) in links.iter().enumerate() {
                        let target = link.as_str().ok_or(BAD_NOTE)?;
                        if self.removed.contains(target) && !targets.contains(target) {
                            deferred.push((target.to_owned(), (index, pos)));
                        }
                    }
                    if deferred.len() != start {
                        crate::locked_note::validate(record)?;
                        let mut next = record.clone();
                        next["links"]
                            .as_array_mut()
                            .ok_or(BAD_NOTE)?
                            .retain(|link| {
                                let target = link.as_str().unwrap_or_default();
                                !self.removed.contains(target) || targets.contains(target)
                            });
                        changes.push((index, Arc::new(next)));
                    }
                }
            }
            Arc::make_mut(&mut self.edits).extend(changes);
            let incoming = Arc::make_mut(&mut self.incoming);
            for (target, edge) in deferred {
                incoming.entry(target).or_default().push(edge);
            }
            let removed = Arc::make_mut(&mut self.removed);
            for id in ids {
                incoming.remove(id);
                removed.remove(id);
            }
        }
        self.metrics.invalidate();
        self.pending = true;
        Ok(())
    }
}
