//! Refresh a temporary search projection across local edits and replacement
//! stores. Reuse depends on public record identity, never just a timestamp.
use super::*;
use std::{sync::Mutex, time::Instant};
use videron_map::storage::{SearchSource, Store};

pub(crate) struct Rebased {
    original: std::sync::Weak<Snapshot>,
    retained: Arc<Snapshot>,
}

impl Rebased {
    pub(super) fn for_snapshot(self, snapshot: &Arc<Snapshot>) -> Option<Arc<Snapshot>> {
        std::ptr::eq(self.original.as_ptr(), Arc::as_ptr(snapshot)).then_some(self.retained)
    }
}

impl MapView {
    // Called before committing a shared revision. Compare on the commit worker,
    // while both public sources are available. No old store survives that task.
    pub(crate) fn prepare_shared_map(&self) -> Option<impl FnOnce(&Store) -> Rebased + use<>> {
        let Source::Query(query) = &self.map_search.as_ref()?.source else {
            return None;
        };
        let previous = query.previous.clone()?;
        let before = self.io.store.as_ref()?.search_source();
        Some(move |store: &Store| {
            let after = store.search_source();
            let mut retained = HashSet::new();
            let rows = previous
                .rows
                .iter()
                .filter(|(_, _, id)| {
                    previous.stamp.unchanged(&before, id)
                        && before
                            .public_note(id)
                            .is_some_and(|note| Some(note) == after.public_note(id))
                        && retained.insert(id.as_str())
                })
                .cloned()
                .collect();
            let hits = previous
                .hits
                .iter()
                .filter(|hit| retained.contains(hit.id.as_str()))
                .cloned()
                .collect();
            Rebased {
                original: Arc::downgrade(&previous),
                retained: Arc::new(Snapshot {
                    rows: Arc::new(rows),
                    hits: Arc::new(hits),
                    stamp: after.stamp(),
                }),
            }
        })
    }
}

pub(super) struct Request {
    pub(super) source: SearchSource,
    pub(super) rows: Vec<(usize, usize, String)>,
    pub(super) previous: Option<Arc<Snapshot>>,
    pub(super) query: String,
    pub(super) options: full_text::Options,
    pub(super) cancel: Arc<AtomicBool>,
}

type Response = Result<(Arc<Snapshot>, usize, usize), &'static str>;

impl Request {
    // The dispatcher has no fallible spawn. If no worker has taken the job
    // by the next frame, the window claims it and processes short batches.
    // The job is never cloned or awaited while holding the mutex.
    pub(super) fn schedule(
        self,
        w: &Window,
        cx: &App,
        foreground_limit: Option<usize>,
    ) -> impl Future<Output = Response> + use<> {
        let pending = Arc::new(Mutex::new(Some(self)));
        let (wake, ready) = async_channel::bounded(1);
        let worker = if foreground_limit.is_none() {
            let waiting = pending.clone();
            let started = wake.clone();
            w.on_next_frame(move |_, _| {
                let _ = wake.try_send(());
            });
            Some(cx.background_spawn(async move {
                let job = waiting.lock().unwrap().take()?;
                let _ = started.try_send(());
                Some(job.run(None).await)
            }))
        } else {
            None
        };
        async move {
            if worker.is_some() {
                let _ = ready.recv().await;
            }
            let local = pending.lock().unwrap().take();
            if let Some(job) = local {
                job.run(Some(foreground_limit.unwrap_or(128))).await
            } else {
                worker.unwrap().await.unwrap()
            }
        }
    }

    async fn run(self, limit: Option<usize>) -> Response {
        // A single regexp on a large field cannot yield. As in the original
        // watcher, only literal and metadata queries can run on the UI thread.
        if limit.is_some() && self.options.regex && !self.query.is_empty() {
            return Err("Поиск отменён");
        }
        let mut batch = Batch::new(limit);
        let mut known = HashMap::new();
        if let Some(old) = &self.previous {
            known.reserve(old.rows.len());
            for (_, _, id) in old.rows.iter() {
                known.insert(id.as_str(), None);
                batch.advance(&self.cancel).await?;
            }
            for hit in old.hits.iter() {
                known.insert(hit.id.as_str(), Some(hit));
                batch.advance(&self.cancel).await?;
            }
        }
        let mut scanned = 0;
        let mut search = full_text::Refresh::new(&self.query, self.options, &self.cancel)?;
        for (page, index, id) in &self.rows {
            if let Some(note) = self.source.public_note(id) {
                search.extend([(*page, *index, note)], |id| {
                    let reuse = known.get(id).copied().filter(|_| {
                        self.previous
                            .as_ref()
                            .is_some_and(|old| old.stamp.unchanged(&self.source, id))
                    });
                    if reuse.is_none() {
                        scanned += 1;
                    }
                    reuse
                })?;
            }
            batch.advance(&self.cancel).await?;
        }
        let hits = search.finish()?;
        let snapshot = Snapshot {
            rows: Arc::new(self.rows),
            stamp: self.source.stamp(),
            hits: Arc::new(hits),
        };
        Ok((Arc::new(snapshot), scanned, batch.yields))
    }
}

struct Batch {
    limit: Option<usize>,
    start: Instant,
    count: usize,
    yields: usize,
}

impl Batch {
    fn new(limit: Option<usize>) -> Self {
        Self {
            limit,
            start: Instant::now(),
            count: 0,
            yields: 0,
        }
    }

    async fn advance(&mut self, cancel: &AtomicBool) -> Result<(), &'static str> {
        if cancel.load(Ordering::Relaxed) {
            return Err(full_text::TIMEOUT);
        }
        let Some(limit) = self.limit else {
            return Ok(());
        };
        self.count += 1;
        if self.count < limit && self.start.elapsed() < Duration::from_millis(3) {
            return Ok(());
        }
        // Return control to the GPUI foreground queue without scheduling
        // a timer on the very worker pool that may be unavailable.
        let mut yielded = false;
        std::future::poll_fn(|poll| {
            if std::mem::replace(&mut yielded, true) {
                std::task::Poll::Ready(())
            } else {
                poll.waker().wake_by_ref();
                std::task::Poll::Pending
            }
        })
        .await;
        self.yields += 1;
        self.count = 0;
        self.start = Instant::now();
        Ok(())
    }
}
