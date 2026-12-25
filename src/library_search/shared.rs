//! A shared-folder commit replaces all map addresses, even if the new
//! board's revision happens to equal the old one.
use super::*;
use videron_map::storage::OpenFile;

pub(crate) struct SharedSearch {
    popup: Option<Search>,
    map: Option<MapSearch>,
    back: SearchReturn,
}

impl MapView {
    pub(crate) fn take_shared_search(
        &mut self,
        next: &OpenFile,
        rebased: Option<map::refresh::Rebased>,
        cx: &App,
    ) -> SharedSearch {
        let popup = (self.search.open && self.workspace_query()).then(|| {
            let mut resume = if self.search.running.is_none() {
                self.capture_map_resume(self.search.cursor, cx)
            } else {
                self.search.resume.take()
            };
            if let Some(saved) = &mut resume
                && saved.selected.is_some()
                && self
                    .io
                    .store
                    .as_ref()
                    .and_then(|s| s.public_note(&saved.id))
                    != next.store.public_note(&saved.id)
            {
                // Old occurrence continuations are byte offsets. Imported
                // records need not have distinct modification timestamps.
                saved.selected = Some(Default::default());
            }
            // Drop old workers, queued submissions, hits, grid seats and
            // recent rows now. Keep the actual input and its observer.
            let s = std::mem::take(&mut self.search);
            Search {
                open: true,
                restore: Some(self.focus.clone()),
                input: s.input,
                _watch: s._watch,
                tasks: s.tasks,
                filters: s.filters,
                resume,
                ..Default::default()
            }
        });
        let map = self.map_search.take().map(|mut map| {
            map.rebase(&self.maps, &next.file.maps, rebased);
            map
        });
        // The open note itself is excluded by the automatic sync guard.
        let back = if self.can_return_search()
            && self.preview_id().is_some_and(|id| {
                self.io.store.as_ref().and_then(|s| s.public_note(id)) == next.store.public_note(id)
            }) {
            std::mem::take(&mut self.search_return)
        } else {
            SearchReturn::default()
        };
        SharedSearch { popup, map, back }
    }

    pub(crate) fn restore_shared_search(
        &mut self,
        saved: SharedSearch,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_return = saved.back;
        if saved.map.is_some() {
            self.explorer.list = false;
            self.map_search = saved.map;
        }
        let Some(mut search) = saved.popup else {
            return;
        };
        let Some(input) = &search.input else { return };
        let text = input.read(cx).as_str();
        if search.resume.as_ref().is_some_and(|old| old.text != text) {
            search.resume = None;
        }
        let query = if search.filters.options.regex {
            text
        } else {
            text.trim()
        };
        search
            .filters
            .refresh_scope(&self.maps[FOLDERS..], &self.explorer.index);
        self.search = search;
        self.request_search(query.to_owned(), false, w, cx);
    }
}
