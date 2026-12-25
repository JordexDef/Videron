//! Per-project navigation and map cameras share one quiet-period timer.
//! Keep temporary projections, unfinished gestures and the initial camera fit
//! out of the saved view. No workspace edits, history or synchronization.
use super::*;
use crate::collection::Scope;
use std::time::Duration;
use videron_map::{
    Camera,
    storage::{CameraWrite, Navigation, NavigationMode, NavigationWrite},
};

const DELAY: Duration = Duration::from_millis(400);

#[derive(Default, Clone)]
struct Pending {
    camera: Option<CameraWrite>,
    navigation: Option<NavigationWrite>,
}

impl Pending {
    // finish() joins or completes a previously posted write. No old worker
    // can put the view back after the project has been detached or secured.
    fn finish(self) {
        if let Some(write) = self.camera {
            let _ = write.finish();
        }
        if let Some(write) = self.navigation {
            let _ = write.finish();
        }
    }
}

#[derive(Default)]
pub(super) struct Memory {
    observed: Vec<Option<Camera>>,
    saved: Vec<Option<Camera>>,
    remembered: Vec<bool>,
    view: Option<Navigation>,
    saved_view: Option<Navigation>,
    deadline: Option<Instant>,
    timer: Option<Task<()>>,
    pending: Option<Pending>,
}

impl Memory {
    fn camera_changed(&mut self, page: usize, count: usize, camera: Camera) -> bool {
        if page >= self.observed.len() {
            // Folder indices are append-only for the lifetime of a workspace.
            self.observed.resize(count, None);
            self.saved.resize(count, None);
            self.remembered.resize(count, false);
        }
        let last = &mut self.observed[page];
        if *last == Some(camera) {
            return false;
        }
        if last.replace(camera).is_none() {
            self.saved[page] = Some(camera);
            return false;
        }
        true
    }
}

impl MapView {
    // The full-size preferred width is in logical pixels. sidebar(w) can be
    // zero or temporarily clamped on a narrow monitor.
    pub(super) fn browsing_view(&self) -> Navigation {
        let nav = &self.explorer;
        let mode = if nav.list {
            match nav.scope {
                Scope::Folder => NavigationMode::List,
                Scope::All => NavigationMode::All,
                Scope::Pinned => NavigationMode::Pinned,
            }
        } else {
            // FolderView remains the sole owner of map vs tiles, tile size
            // and sort order, including automatic choices for new folders.
            NavigationMode::Map
        };
        Navigation {
            width: nav.resizing.unwrap_or(nav.width),
            tree: nav.tree,
            page: self.idx - FOLDERS,
            mode,
            floating: nav.pane.open,
            free_layout: self.free_layout,
            hide_links: !self.links,
        }
    }

    pub(super) fn apply_browsing_view(&mut self, mut view: Navigation, preview: Option<usize>) {
        let nav = &mut self.explorer;
        if !nav.index.contains(view.page) {
            view.page = 0;
            view.mode = NavigationMode::Map;
        }
        self.free_layout = view.free_layout;
        self.links = !view.hide_links;
        nav.tree = view.tree;
        nav.width = view.width;
        nav.scope = match view.mode {
            NavigationMode::All => Scope::All,
            NavigationMode::Pinned => Scope::Pinned,
            _ => Scope::Folder,
        };
        nav.list = view.mode != NavigationMode::Map;
        let floating = view.floating && !nav.scope.global();
        self.navigate_in(FOLDERS + view.page, preview, floating);
        self.rebuild_path();
    }

    // View records are path-bound, so seal them again with the destination
    // store before the new projection is installed.
    pub(super) fn copy_views_to(&self, dest: &videron_map::storage::Store) {
        let Some(profile) = &self.library.profile else {
            return;
        };
        let maps = &self.maps[FOLDERS..];
        if let Some(view) = self.cameras.view
            && let Ok(write) = dest.prepare_navigation(profile, maps, view)
        {
            let _ = write.finish();
        }
        if let Ok(write) = dest.prepare_cameras(profile, maps, &self.cameras.remembered) {
            let _ = write.finish();
        }
    }

    pub(super) fn lines_visible(&self, idx: usize) -> bool {
        self.links && (idx < FOLDERS || !self.free_layout)
    }

    pub(super) fn restore_views(&mut self) {
        (self.free_layout, self.links) = self
            .io
            .store
            .as_ref()
            .map_or((false, true), |store| store.initial_map_layout());
        let (Some(store), Some(profile)) = (&self.io.store, &self.library.profile) else {
            for map in &mut self.maps[FOLDERS..] {
                map.scene.restore_automatic(!self.free_layout);
            }
            self.navigate(FOLDERS, None);
            return;
        };
        let maps = &mut self.maps[FOLDERS..];
        let seen = &mut self.seen[FOLDERS..];
        store.restore_cameras(profile, maps, seen);
        let saved: Vec<_> = maps
            .iter()
            .zip(seen.iter())
            .map(|(m, &s)| s.then_some(m.scene.camera))
            .collect();
        let state = store.restore_navigation(profile, maps);
        let free = state
            .map(|v| v.free_layout)
            .or_else(|| store.library_layout(profile))
            .unwrap_or(self.free_layout);
        self.free_layout = free;
        for map in maps {
            map.scene.restore_automatic(!free);
        }
        self.cameras = Memory {
            observed: saved.clone(),
            saved,
            remembered: seen.to_vec(),
            ..Default::default()
        };
        self.apply_browsing_view(state.unwrap_or_else(|| self.browsing_view()), None);
        // First launch, invalid preferences and removed folders are all clean
        // baselines. Opening a space alone must never write the profile.
        let view = self.browsing_view();
        self.cameras.view = Some(view);
        self.cameras.saved_view = Some(view);
    }

    pub(super) fn temporary_origin(&self) -> Option<Navigation> {
        self.cameras
            .view
            .filter(|_| self.map_search.is_some() || self.explorer.routes.playing())
    }

    pub(super) fn sample_views(&mut self) -> bool {
        if self.idx < FOLDERS
            || self.grids_open
            || self.archive.version.is_some()
            || self.io.busy.is_some()
            || self.library.profile.is_none()
            || self.cameras.view.is_none()
            || self.map_search.is_some()
            || self.explorer.routes.playing()
        {
            return false;
        }
        let mut view = self.browsing_view();
        let page = view.page;
        let m = &mut self.cameras;
        if self.preview.is_some() || self.tasks.open {
            // Keep the last browsing location while editing, even if a link
            // opens a note elsewhere. Still remember sidebar changes.
            if let Some(previous) = m.view.filter(|old| self.explorer.index.contains(old.page)) {
                view = Navigation {
                    width: view.width,
                    tree: view.tree,
                    free_layout: view.free_layout,
                    hide_links: view.hide_links,
                    ..previous
                };
            }
        }
        let camera_changed = self.seen[self.idx]
            && m.camera_changed(
                page,
                self.maps.len() - FOLDERS,
                self.maps[self.idx].scene.camera,
            );
        if m.view == Some(view) && !camera_changed {
            return false;
        }
        m.view = Some(view);
        m.deadline = Some(Instant::now() + DELAY);
        true
    }

    pub(super) fn observe_views(&mut self, cx: &mut Context<Self>) {
        if !self.sample_views() {
            return;
        }
        let m = &mut self.cameras;
        if m.timer.is_some() {
            return;
        }
        // One timer for the entire gesture, not a task per frame.
        m.timer = Some(cx.spawn(async move |view, cx| {
            let mut delay = DELAY;
            loop {
                cx.background_executor().timer(delay).await;
                let Ok(Some(wait)) = view.update(cx, |v, cx| {
                    let until = v.cameras.deadline?;
                    if let Some(wait) = until.checked_duration_since(Instant::now()) {
                        return Some(wait);
                    }
                    v.publish_views(cx, true);
                    None
                }) else {
                    break;
                };
                delay = wait;
            }
        }));
    }

    // A close or switch can precede the next frame, e.g. after a keyboard
    // resize. Only sample at the beginning of a transition, never after the
    // backing file, protection key or active project has been replaced.
    pub(super) fn flush_current_view(&mut self, cx: &mut Context<Self>) {
        self.sample_views();
        self.flush_cameras(cx);
    }

    pub(super) fn flush_cameras(&mut self, cx: &mut App) {
        self.publish_views(cx, false);
    }

    fn publish_views(&mut self, cx: &mut App, background: bool) {
        let m = &mut self.cameras;
        m.timer = None;
        if let Some(previous) = m.pending.take() {
            previous.finish();
        }
        if m.deadline.take().is_none() {
            return;
        }
        let (Some(store), Some(profile)) = (&self.io.store, &self.library.profile) else {
            return;
        };
        let maps = &self.maps[FOLDERS..];
        let mut pending = Pending::default();
        if m.view != m.saved_view
            && let Some(view) = m.view
        {
            pending.navigation = store.prepare_navigation(profile, maps, view).ok();
            m.saved_view = m.view;
        }
        if m.observed != m.saved {
            for (i, (now, before)) in m.observed.iter().zip(&m.saved).enumerate() {
                if now != before {
                    m.remembered[i] = true;
                }
            }
            pending.camera = store.prepare_cameras(profile, maps, &m.remembered).ok();
            m.saved.clone_from(&m.observed);
        }
        // Navigation is optional. A read-only profile cannot hold up edits,
        // closing or immediate lock with a save dialog.
        if pending.camera.is_none() && pending.navigation.is_none() {
            return;
        }
        if background {
            m.pending = Some(pending.clone());
            cx.background_executor()
                .spawn(async move { pending.finish() })
                .detach();
        } else {
            pending.finish();
        }
    }
}
