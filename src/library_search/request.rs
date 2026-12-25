//! A workspace query owns its worker, debounce, independent deadline and
//! deferred Enter action. Neither timeouts nor results can affect a newer job.
use super::*;

impl Search {
    fn owns_request(&self, token: &Arc<AtomicBool>) -> bool {
        self.running
            .as_ref()
            .is_some_and(|job| Arc::ptr_eq(&job.cancel, token))
    }
}
impl MapView {
    // The modal keeps the scene stable. Share only map addresses across
    // keystrokes, never a second copy of the note bodies or any vault key.
    pub(super) fn request_search(
        &mut self,
        query: String,
        defer: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search.refresh = false;
        // Preserve the seat when the name or type is corrected, including
        // several cancelled requests. A new scope always drops cached rows.
        if self.search.rows.is_none() || query.is_empty() {
            self.search.pending_slot = None;
        } else if self.search.running.is_none() {
            self.search.pending_slot = self
                .search
                .creation
                .as_ref()
                .and_then(creation::Offer::selected_slot);
        }
        self.search.creation = None;
        let Some(store) = self.io.store.as_ref().filter(|_| self.workspace_query()) else {
            // Link and tag pickers start empty. sync_search case-folds their
            // input once before checking it against the current query.
            self.filter_notes(query);
            return;
        };
        let search = &mut self.search;
        search.running = None;
        search.details = None;
        if search.resume.is_some() && (!search.query.is_empty() || defer) {
            search.resume = None;
        }
        search.error = None;
        search.query = query.clone();
        search.cursor = 0;
        search.scroll = UniformListScrollHandle::default();
        let options = search.filters.options;
        let unfiltered = !search.filters.restricts_notes();
        if query.is_empty()
            && unfiltered
            && let Some(recent) = &search.recent
        {
            search.matches = recent.clone();
            return;
        }
        let rows = if let Some(rows) = &search.rows {
            rows.clone()
        } else {
            let Some(rows) = search_scope::rows(
                &self.maps[FOLDERS..],
                &self.explorer.index,
                &search.filters.scope,
                search.filters.pinned,
            ) else {
                search.matches = Arc::default();
                search.error = Some(filters::MISSING);
                return;
            };
            search.rows.insert(Arc::new(rows)).clone()
        };
        let source = store.search_source();
        let token = Arc::new(AtomicBool::new(false));
        // A single call to Regex::find on a large field may outlast the
        // engine's cooperative checks. Keep the UI deadline independent.
        let deadline = (options.regex && !query.is_empty()).then(|| {
            let current = token.clone();
            let timeout = full_text::REGEX_TIMEOUT
                + if defer {
                    SEARCH_DEBOUNCE
                } else {
                    Duration::ZERO
                };
            let timer = cx.background_executor().timer(timeout);
            cx.spawn(async move |view, cx| {
                timer.await;
                let _ = view.update(cx, |v, cx| {
                    let s = &mut v.search;
                    if s.owns_request(&current) {
                        s.running = None;
                        s.matches = Arc::default();
                        s.error = Some(full_text::TIMEOUT);
                        cx.notify();
                    }
                });
            })
        });
        let current = token.clone();
        let task = cx.spawn_in(w, async move |view, cx| {
            if defer && !query.is_empty() {
                cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            }
            if current.load(Ordering::Relaxed) {
                return;
            }
            let cancel = current.clone();
            let response = cx
                .background_spawn(async move {
                    let records = rows
                        .iter()
                        .take_while(|_| !cancel.load(Ordering::Relaxed))
                        .filter_map(|(p, i, id)| source.public_note(id).map(|note| (*p, *i, note)));
                    full_text::find_with(records, &query, options, &cancel)
                })
                .await;
            let _ = view.update_in(cx, |v, w, cx| {
                if v.search.open
                    && !v.shielded()
                    && !session::pending(cx)
                    && v.search.owns_request(&current)
                {
                    v.finish_search(response, w, cx);
                }
            });
        });
        search.running = Some(Running {
            cancel: token,
            _task: task,
            _deadline: deadline,
            submit: None,
        });
    }

    fn finish_search(
        &mut self,
        response: Result<Vec<Hit>, &'static str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let submit = self.search.running.take().and_then(|job| job.submit);
        match response {
            Ok(matches) => {
                self.search.matches = Arc::new(matches);
                if self.search.matches.is_empty() {
                    self.search.creation = self.offer_creation();
                }
                self.search.pending_slot = None;
                if self.search.query.is_empty() && !self.search.filters.restricts_notes() {
                    self.search.recent = Some(self.search.matches.clone());
                }
                self.resume_result(w, cx);
                if let Some(action) = submit {
                    self.submit_search(action, w, cx);
                }
            }
            Err(error) => {
                self.search.matches = Arc::default();
                self.search.error = Some(error);
            }
        }
        cx.notify();
    }
}
