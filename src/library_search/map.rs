//! A temporary lens over the workspace. Highlighting is separate from selection:
//! Delete, drag and grouping must never act on search results by accident.
use super::destination::Destination;
use super::*;
use std::collections::{HashMap, HashSet};
use videron_map::{Camera, directory::Directory};

mod bar;
mod bench;
mod camera;
pub(super) mod refresh;

struct Origin {
    tasks: Option<workspace_tasks::ReturnPoint>,
    page: usize,
    floating: bool,
    list: bool,
    scope: crate::collection::Scope,
    note: Option<String>,
    list_focus: Option<Tab>,
    list_scroll: UniformListScrollHandle,
    tree_scroll: UniformListScrollHandle,
    collapsed: HashSet<usize>,
    cameras: Vec<(Camera, bool)>,
}

#[derive(Default)]
struct Marks {
    hits: Arc<Vec<Hit>>,
    nodes: HashMap<(usize, usize), usize>,
    /// Valid notes in the entire subtree, including the folder itself.
    folders: HashMap<usize, usize>,
    common: usize,
}

impl Marks {
    fn new(hits: Arc<Vec<Hit>>, maps: &[FolderMap], directory: &Directory) -> Self {
        let mut nodes = HashMap::with_capacity(hits.len());
        let mut folders = HashMap::new();
        let mut order = Vec::new();
        for (i, hit) in hits.iter().enumerate() {
            if hit.page < FOLDERS
                || !directory.contains(hit.page - FOLDERS)
                || maps
                    .get(hit.page)
                    .and_then(|m| m.scene.nodes.get(hit.index))
                    .is_none_or(|n| n.locked || n.id != hit.id)
            {
                continue;
            }
            if nodes.insert((hit.page, hit.index), i).is_some() {
                continue;
            }
            // Record each newly discovered path parent-first. The first
            // shared ancestor and everything above it are already in order.
            let start = order.len();
            for page in directory.ancestors(hit.page - FOLDERS) {
                let page = page + FOLDERS;
                let std::collections::hash_map::Entry::Vacant(slot) = folders.entry(page) else {
                    break;
                };
                slot.insert(0);
                order.push(page);
            }
            order[start..].reverse();
            *folders.get_mut(&hit.page).unwrap() += 1;
        }
        // Accumulate once per branch, never per repaint or per hit path.
        // The first complete count is the deepest common folder.
        let mut common = FOLDERS;
        for &page in order.iter().rev() {
            let count = folders[&page];
            if count == nodes.len() && common == FOLDERS {
                common = page;
            }
            if let Some(parent) = directory.ancestors(page - FOLDERS).nth(1) {
                *folders.get_mut(&(parent + FOLDERS)).unwrap() += count;
            }
        }
        Self {
            hits,
            nodes,
            folders,
            common,
        }
    }

    fn hit(&self, page: usize, index: usize) -> Option<&Hit> {
        self.hits.get(*self.nodes.get(&(page, index))?)
    }
}

struct Snapshot {
    rows: Arc<Vec<(usize, usize, String)>>,
    hits: Arc<Vec<Hit>>,
    stamp: videron_map::storage::SearchStamp,
}

struct QueryState {
    previous: Option<Arc<Snapshot>>,
    saved: Resume,
    chosen: Option<Destination>,
    only: Option<String>,
}

enum Source {
    Query(Box<QueryState>),
    Tasks(workspace_tasks::Filter),
}

pub(crate) struct MapSearch {
    origin: Origin,
    source: Source,
    marks: Marks,
    revision: (u64, u64),
    refresh: Option<Running>,
    #[cfg(feature = "screenshots")]
    scanned: Option<usize>,
    #[cfg(feature = "screenshots")]
    foreground_limit: Option<usize>,
    #[cfg(feature = "screenshots")]
    yields: usize,
    refresh_on_return: bool,
    error: Option<&'static str>,
    last_preview: Option<(usize, usize)>,
    focus: Option<usize>,
    restore_focus: Option<String>,
}

impl MapSearch {
    pub(super) fn rebase(
        &mut self,
        old: &[FolderMap],
        next: &[FolderMap],
        rebased: Option<refresh::Rebased>,
    ) {
        let by_id: HashMap<_, _> = next
            .iter()
            .enumerate()
            .map(|(i, m)| (m.id.as_str(), i))
            .collect();
        let remap = |page: usize| by_id.get(old.get(page + FOLDERS)?.id.as_str()).copied();
        let origin = &mut self.origin;
        origin.page = FOLDERS + remap(origin.page - FOLDERS).unwrap_or_default();
        origin.collapsed = origin.collapsed.drain().filter_map(remap).collect();
        if let Some(Tab::Folder(page)) = &origin.list_focus {
            origin.list_focus = remap(*page).map(Tab::Folder);
        }
        let previous = std::mem::take(&mut origin.cameras);
        origin.cameras = previous[..FOLDERS].to_vec();
        origin
            .cameras
            .resize(next.len() + FOLDERS, (Camera::default(), false));
        for (page, camera) in previous.into_iter().skip(FOLDERS).enumerate() {
            if let Some(i) = remap(page) {
                origin.cameras[i + FOLDERS] = camera;
            }
        }
        self.restore_focus = self
            .focus
            .take()
            .and_then(|i| self.marks.hits.get(i))
            .map(|hit| hit.id.clone());
        self.refresh = None;
        self.marks = Marks::default();
        self.refresh_on_return = true;
        self.last_preview = None;
        if let Source::Query(query) = &mut self.source {
            // A different query could have replaced the projection during
            // the commit. Reuse only the exact snapshot compared by the worker.
            query.previous = query
                .previous
                .take()
                .and_then(|old| rebased?.for_snapshot(&old));
            query.chosen = None;
            query.saved.selected = None;
        }
    }

    fn restore_selection(&mut self) {
        if let Some(id) = self.restore_focus.take() {
            self.focus = self.marks.hits.iter().position(|hit| hit.id == id);
        }
    }
}

impl MapView {
    #[cfg(feature = "screenshots")]
    pub(crate) fn map_search_scanned(&self) -> Option<usize> {
        self.map_search.as_ref()?.scanned
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_map_without_worker(&mut self) {
        self.map_search.as_mut().unwrap().foreground_limit = Some(1);
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_map_yields(&self) -> usize {
        self.map_search.as_ref().unwrap().yields
    }

    pub(crate) fn map_search_match(&self, page: usize, index: usize) -> bool {
        self.map_search
            .as_ref()
            .is_some_and(|s| s.marks.nodes.contains_key(&(page, index)))
    }

    pub(crate) fn map_search_folder(&self, page: usize) -> bool {
        self.map_search
            .as_ref()
            .is_some_and(|s| s.marks.folders.contains_key(&page))
    }

    pub(crate) fn map_search_count(&self) -> usize {
        self.map_search.as_ref().map_or(0, |s| s.marks.nodes.len())
    }

    fn map_search_here(&self) -> usize {
        self.map_search
            .as_ref()
            .and_then(|s| s.marks.folders.get(&self.idx).copied())
            .unwrap_or_default()
    }

    pub(crate) fn map_returns_to_tasks(&self) -> bool {
        self.map_search
            .as_ref()
            .is_some_and(|s| s.origin.tasks.is_some())
    }

    pub(crate) fn task_map_active(&self) -> bool {
        self.map_search
            .as_ref()
            .is_some_and(|s| matches!(s.source, Source::Tasks(_)))
    }

    pub(super) fn map_resume(&self) -> Option<Resume> {
        let s = self.map_search.as_ref()?;
        let Source::Query(query) = &s.source else {
            return None;
        };
        let mut saved = query.saved.duplicate();
        if let Some(hit) = s.focus.and_then(|i| s.marks.hits.get(i))
            && saved.id != hit.id
        {
            saved.id.clone_from(&hit.id);
            saved.selected = None;
            saved.modified = self.io.store.as_ref()?.public_note(&hit.id)?["modified"].as_u64();
        }
        Some(saved)
    }

    pub(super) fn project_search_on_map(
        &mut self,
        only: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.idx < FOLDERS
            || !self.search.open
            || self.search.running.is_some()
            || self.search.refresh
            || self.search.error.is_some()
            || self.io.blocked()
            || self.shielded()
            || session::pending(cx)
            || self.archive.version.is_some()
            || !matches!(self.search.purpose, Purpose::Search)
        {
            return;
        }
        let i = only.unwrap_or(self.search.cursor);
        let Some(saved) = self.capture_map_resume(i, cx) else {
            return;
        };
        let chosen = saved
            .selected
            .as_ref()
            .and_then(|_| self.capture_destination(i, cx));
        let hits = if only.is_some() {
            Arc::new(vec![self.search.matches[i].clone()])
        } else {
            self.search.matches.clone()
        };
        let marks = Marks::new(hits, &self.maps, &self.explorer.index);
        if marks.nodes.is_empty() {
            return;
        }
        let source =
            Source::Query(Box::new(QueryState {
                previous: self.search.rows.clone().zip(self.io.store.as_ref()).map(
                    |(rows, store)| {
                        Arc::new(Snapshot {
                            rows,
                            hits: marks.hits.clone(),
                            stamp: store.search_source().stamp(),
                        })
                    },
                ),
                only: only.map(|_| saved.id.clone()),
                saved,
                chosen,
            }));
        let tasks = self.search.tasks.take();
        self.close_search(w, cx);
        self.start_projection(marks, source, tasks, w, cx);
    }

    pub(crate) fn start_task_map(
        &mut self,
        hits: Vec<Hit>,
        filter: workspace_tasks::Filter,
        point: workspace_tasks::ReturnPoint,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let marks = Marks::new(Arc::new(hits), &self.maps, &self.explorer.index);
        self.start_projection(marks, Source::Tasks(filter), Some(point), w, cx);
    }

    fn start_projection(
        &mut self,
        marks: Marks,
        source: Source,
        tasks: Option<workspace_tasks::ReturnPoint>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let revision = (
            self.board.revision(),
            self.io.store.as_ref().unwrap().metrics_revision(),
        );
        self.clear_routes();
        let origin = if let Some(old) = self.map_search.take() {
            let mut origin = old.origin;
            if tasks.is_some() {
                origin.tasks = tasks;
            }
            origin
        } else {
            self.flush_cameras(cx);
            Origin {
                tasks,
                page: self.idx,
                floating: self.explorer.pane.open,
                list: self.listing(),
                scope: self.explorer.scope,
                note: self.preview_id().map(String::from),
                list_focus: self.explorer.selection.list_focus(),
                list_scroll: self.explorer.list_scroll.clone(),
                tree_scroll: std::mem::take(&mut self.explorer.scroll),
                collapsed: self.explorer.collapsed.clone(),
                cameras: self
                    .maps
                    .iter()
                    .zip(&self.seen)
                    .map(|(m, &s)| (m.scene.camera, s))
                    .collect(),
            }
        };
        self.search_return = Default::default();
        self.map_search = Some(MapSearch {
            origin,
            source,
            marks,
            revision,
            refresh: None,
            #[cfg(feature = "screenshots")]
            scanned: None,
            #[cfg(feature = "screenshots")]
            foreground_limit: None,
            #[cfg(feature = "screenshots")]
            yields: 0,
            refresh_on_return: false,
            error: None,
            last_preview: None,
            focus: None,
            restore_focus: None,
        });
        self.focus_search_map(None, w, cx);
    }

    // A temporary camera change on the same map doesn't reorder the tree.
    // Membership changes still go through sync_explorer at their mutation site.
    fn show_search_page(
        &mut self,
        page: usize,
        preview: Option<usize>,
        floating: bool,
        restore_tree: Option<HashSet<usize>>,
    ) {
        let focus = restore_tree.is_none();
        let tree_changed = restore_tree.is_some_and(|collapsed| {
            let changed = self.explorer.collapsed != collapsed;
            self.explorer.collapsed = collapsed;
            changed
        });
        let pane = floating
            && page > FOLDERS
            && !self.explorer.tabs.contains(&Tab::Folder(page - FOLDERS));
        if self.idx == page
            && !self.listing()
            && !tree_changed
            && self.preview.is_none()
            && preview.is_none()
            && self.explorer.pane.open == pane
            && (!focus
                || !self
                    .explorer
                    .index
                    .ancestors(page - FOLDERS)
                    .any(|p| self.explorer.collapsed.contains(&p)))
        {
            self.set_view(page, None, pane);
            self.explorer.hover = None;
            self.explorer.tiles.invalidate();
            if focus {
                self.reveal_current_folder();
            }
        } else {
            self.set_view(page, preview, floating);
            // Returning restores the exact collapsed branches and scroll handle.
            self.sync_explorer(focus);
        }
        self.rebuild_path();
    }

    fn focus_search_map(&mut self, focus: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.map_search.as_mut() else {
            return;
        };
        let focus = focus.or_else(|| {
            if s.marks.nodes.len() == 1 {
                s.marks.nodes.values().next().copied()
            } else {
                None
            }
        });
        let (page, index) = if let Some(i) = focus {
            let Some(hit) = s.marks.hits.get(i) else {
                return;
            };
            if !s.marks.nodes.contains_key(&(hit.page, hit.index)) {
                return;
            }
            (hit.page, Some(hit.index))
        } else {
            (s.marks.common, None)
        };
        if s.marks.nodes.is_empty() || !self.explorer.index.contains(page - FOLDERS) {
            return;
        }
        s.focus = focus;
        self.explorer.list = false;
        self.tools = None;
        self.notice = None;
        self.show_search_page(page, None, page > FOLDERS, None);
        self.sync_tiles();
        self.frame_search_page(index, w);
        if let Some(i) = index {
            self.cue_map_note(i);
        }
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(crate) fn frame_search_page(&mut self, index: Option<usize>, w: &Window) {
        let page = self.idx;
        let extent = self.extent(w);
        let Some(search) = &mut self.map_search else {
            return;
        };
        if index.is_none() {
            search.focus = None;
        }
        if let Some(camera) = search.marks.frame(page, &self.maps[page], index, extent) {
            self.scene_mut().camera = camera;
            self.seen[page] = true;
        }
    }

    // Workspaces have append-only page numbers. Never restore an address from
    // a previous workspace, or reuse an index vacated by a deleted note.
    fn pop_map_search(&mut self) -> Option<Origin> {
        let mut origin = self.map_search.take()?.origin;
        for ((m, seen), (camera, was_seen)) in self
            .maps
            .iter_mut()
            .zip(&mut self.seen)
            .zip(origin.cameras.drain(..))
        {
            m.scene.camera = camera;
            *seen = was_seen;
        }
        Some(origin)
    }

    pub(crate) fn discard_map_search(&mut self) {
        self.pop_map_search();
    }

    pub(crate) fn end_map_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(origin) = self.pop_map_search() else {
            return;
        };
        let original_page = if self.explorer.index.contains(origin.page - FOLDERS) {
            origin.page
        } else {
            FOLDERS
        };
        let note = origin.note.as_deref().and_then(|id| {
            self.explorer.locations.get(id).copied().filter(|&(p, i)| {
                self.explorer.index.contains(p)
                    && self.maps[p + FOLDERS]
                        .scene
                        .nodes
                        .get(i)
                        .is_some_and(|n| n.id == id && !n.locked)
            })
        });
        let (page, preview) = note.map_or((original_page, None), |(p, i)| (p + FOLDERS, Some(i)));
        self.explorer.list = origin.list;
        self.explorer.scope = origin.scope;
        self.show_search_page(page, preview, origin.floating, Some(origin.collapsed));
        self.explorer.list_scroll = origin.list_scroll;
        self.explorer.scroll = origin.tree_scroll;
        self.search_return = Default::default();
        if let Some(point) = origin.tasks {
            self.resume_tasks(point, w, cx);
            return;
        }
        if origin.list
            && preview.is_none()
            && original_page == origin.page
            && let Some(cursor) = origin.list_focus
        {
            let nav = &mut self.explorer;
            nav.selection
                .restore_list_focus(cursor, &nav.entries, &self.maps[FOLDERS..]);
            self.project_selection();
        }
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(crate) fn map_search_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.preview.is_some()
            || self.explorer.naming.is_some()
            || self.drawing.editing()
            || self.draft.is_some()
            || self.grid_drag.is_some()
            || self.explorer.pane.drag.is_some()
            || self.explorer.picker.is_some()
            || self.scene().active()
            || self.drawing.active()
            || self.explorer.routes.open()
        {
            return false;
        }
        if k.key == "escape" {
            self.end_map_search(w, cx);
            return true;
        }
        if k.key == "enter"
            && !k.modifiers.control
            && !k.modifiers.platform
            && !self.listing()
            && self.scene().count() == 0
            && self.selected_grid.is_none()
            && self.maps[self.idx].selected_ink.is_empty()
            && let Some(search) = &self.map_search
            && let Some(i) = search
                .focus
                .or_else(|| (search.marks.nodes.len() == 1).then_some(0))
            && let Some(hit) = search.marks.hits.get(i)
            && hit.page == self.idx
            && search.marks.nodes.contains_key(&(hit.page, hit.index))
        {
            let index = hit.index;
            self.preview = Some(index);
            self.start_map_visit(index);
            cx.notify();
            return true;
        }
        false
    }
}

impl MapView {
    // Match an opened node by current identity as well as coordinates. Rendering
    // repeatedly (caret blink, animation) must not reposition the editor.
    fn map_destination(&self, page: usize, index: usize) -> Option<Destination> {
        let s = self.map_search.as_ref()?;
        let Source::Query(query) = &s.source else {
            return None;
        };
        let hit = s.marks.hit(page, index)?;
        let n = &self.maps.get(page)?.scene.nodes.get(index)?;
        if n.id != hit.id || n.locked {
            return None;
        }
        let record = self.io.store.as_ref()?.public_note(&hit.id)?;
        let modified = record["modified"].as_u64();
        if let Some(chosen) = query
            .chosen
            .as_ref()
            .filter(|d| d.saved.id == hit.id && d.saved.modified == modified)
        {
            return Some(Destination {
                saved: chosen.saved.duplicate(),
                location: chosen.location.clone(),
                snippet: chosen.snippet.clone(),
                line: chosen.line,
            });
        }
        let location = hit.first.clone()?;
        let snippet = hit.excerpt.clone().unwrap_or_else(|| Snippet {
            text: n.title.clone(),
            highlight: hit.title.clone().unwrap_or_default(),
        });
        let mut saved = query.saved.duplicate();
        saved.id.clone_from(&hit.id);
        saved.modified = modified;
        saved.selected = None;
        Some(Destination {
            saved,
            location,
            snippet,
            line: hit.first_line,
        })
    }

    pub(crate) fn sync_map_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = self.map_search.as_mut() else {
            return;
        };
        if self.idx < FOLDERS || self.archive.version.is_some() || self.io.store.is_none() {
            self.map_search = None;
            return;
        }
        let revision = (
            self.board.revision(),
            self.io.store.as_ref().unwrap().metrics_revision(),
        );
        if search.revision != revision {
            // Do not keep stale highlights over nodes whose indices got reused.
            // While the editor covers the map, coalesce typing into one refresh.
            search.revision = revision;
            if !search.refresh_on_return {
                search.refresh = None;
                search.marks = Marks::default();
                search.focus = None;
                search.refresh_on_return = true;
            }
        }
        if search.refresh_on_return {
            search.last_preview = self.preview.map(|i| (self.idx, i));
            if self.preview.is_some() {
                return;
            }
            search.refresh_on_return = false;
            self.refresh_map_hits(w, cx);
            return;
        }
        let preview = self.preview.map(|i| (self.idx, i));
        if search.last_preview == preview {
            return;
        }
        search.last_preview = preview;
        if let Some((page, index)) = preview
            && !self.can_return_search()
            && !self.search.open
            && !self.tasks.open
            && let Some(d) = self.map_destination(page, index)
        {
            self.show_destination(Some(d), w, cx);
        }
    }

    fn refresh_map_hits(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(s) = self.map_search.as_mut() else {
            return;
        };
        let query = match &mut s.source {
            Source::Query(query) => query,
            Source::Tasks(filter) => {
                let filter = *filter;
                let hits = self.refresh_task_sources(filter);
                let marks = Marks::new(Arc::new(hits), &self.maps, &self.explorer.index);
                let search = self.map_search.as_mut().unwrap();
                search.marks = marks;
                search.restore_selection();
                cx.notify();
                return;
            }
        };
        let filters = &query.saved.filters;
        let Some(mut rows) = search_scope::rows(
            &self.maps[FOLDERS..],
            &self.explorer.index,
            &filters.scope,
            filters.pinned,
        ) else {
            query.previous = None;
            query.chosen = None;
            s.error = Some(filters::MISSING);
            return;
        };
        if let Some(id) = &query.only {
            rows.retain(|(_, _, key)| key == id);
        }
        let Some(store) = &self.io.store else { return };
        if store
            .public_note(&query.saved.id)
            .is_none_or(|record| record["modified"].as_u64() != query.saved.modified)
        {
            query.chosen = None;
            query.saved.selected = None;
        }
        let source = store.search_source();
        let previous = query.previous.take();
        if previous
            .as_ref()
            .is_none_or(|old| !old.stamp.unchanged(&source, &query.saved.id))
        {
            query.chosen = None;
            query.saved.selected = None;
        }
        let query = query.saved.text.clone();
        let options = filters.options;
        let cancel = Arc::new(AtomicBool::new(false));
        let current = cancel.clone();
        s.error = None;
        let request = refresh::Request {
            source,
            rows,
            previous,
            query,
            options,
            cancel: current.clone(),
        };
        #[cfg(feature = "screenshots")]
        let foreground_limit = s.foreground_limit;
        #[cfg(not(feature = "screenshots"))]
        let foreground_limit = None;
        let response = request.schedule(w, cx, foreground_limit);
        let task = cx.spawn(async move |view, cx| {
            let response = response.await;
            let _ = view.update(cx, |v, cx| {
                if v.shielded() || session::pending(cx) {
                    return;
                }
                let Some(s) = v.map_search.as_mut() else {
                    return;
                };
                if !s
                    .refresh
                    .as_ref()
                    .is_some_and(|job| Arc::ptr_eq(&job.cancel, &current))
                {
                    return;
                }
                s.refresh = None;
                match response {
                    Ok((snapshot, _scanned, _yields)) => {
                        s.marks = Marks::new(snapshot.hits.clone(), &v.maps, &v.explorer.index);
                        s.restore_selection();
                        if let Source::Query(query) = &mut s.source {
                            query.previous = Some(snapshot);
                        }
                        #[cfg(feature = "screenshots")]
                        {
                            s.scanned = Some(_scanned);
                            s.yields = _yields;
                        }
                    }
                    Err(msg) => {
                        s.marks = Marks::default();
                        s.focus = None;
                        s.error = Some(msg);
                    }
                }
                cx.notify();
            });
        });
        s.refresh = Some(Running {
            cancel,
            _task: task,
            _deadline: None,
            submit: None,
        });
    }
}
