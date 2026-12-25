//! The preview is scoped to one menu and session. Discarding it cancels
//! background enumeration and makes delayed picker results harmless.
use super::*;
use library_ui::Page;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use videron_map::note_import::{Batch, ImportSession, Mode};

pub(super) mod picker;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Open,
    Pick(Option<Mode>),
    Submit,
}

#[derive(Clone, Copy)]
pub(super) enum Source {
    Picker(Option<Mode>),
    Folder(Pos),
    MainJson(Pos),
}

enum Read {
    Preview(Batch),
    Project(PathBuf),
}

#[derive(Default)]
pub(super) struct Panel {
    cancel: Arc<AtomicBool>,
    origin: Option<DropOrigin>,
    picking: bool,
    pub busy: bool,
    pub batch: Option<Batch>,
    pub target: String,
}
#[cfg(feature = "screenshots")]
impl Panel {
    pub(super) fn check_worker(&self) -> std::sync::Weak<AtomicBool> {
        Arc::downgrade(&self.cancel)
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

struct DropOrigin {
    ticket: u64,
    session: ImportSession,
    source: usize,
    source_id: String,
    target: usize,
    parent: String,
}

impl DropOrigin {
    fn current(&self, v: &MapView, cx: &App) -> bool {
        session::valid(self.ticket, cx)
            && !v.shielded()
            && v.access.menu
            && matches!(v.library.page, Page::Import)
            && v.archive.version.is_none()
            && v.idx == self.source
            && v.maps
                .get(self.source)
                .is_some_and(|m| m.id == self.source_id)
            && v.maps.get(self.target).is_some_and(|m| m.id == self.parent)
            && v.io
                .store
                .as_ref()
                .is_some_and(|s| s.accepts_import(&self.session))
    }
}

fn placement(map: &FolderMap) -> Pos {
    let center = map.scene.camera.center;
    let edge = map
        .scene
        .nodes
        .iter()
        .map(|n| n.pos.x + n.r)
        .chain(map.markers.iter().map(|m| m.pos.x + 72.))
        .chain(
            map.grids
                .iter()
                .map(|g| g.center.x + g.cols as f32 * g.step.x * 0.5),
        )
        .chain(map.ink.iter().map(|i| i.bounds().1.x))
        .reduce(f32::max);
    p(edge.map_or(center.x, |x| x + 150.), center.y)
}

impl MapView {
    pub(super) fn cancel_folder_import(&mut self) {
        if self
            .library
            .importing
            .as_ref()
            .is_some_and(|p| p.origin.is_some())
        {
            self.library.clear_form();
            self.access.menu = false;
            self.io.error = None;
        }
    }

    fn stale_folder_import(&self, cx: &App) -> bool {
        self.library
            .importing
            .as_ref()
            .and_then(|p| p.origin.as_ref())
            .is_some_and(|origin| !origin.current(self, cx))
    }

    pub(super) fn can_undo_import(&self) -> bool {
        !self.io.auto.dirty()
            && self.library.import_undo.as_ref().is_some_and(|undo| {
                self.io
                    .store
                    .as_ref()
                    .is_some_and(|store| store.can_undo_import(undo))
            })
    }

    pub(super) fn import_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.idx < FOLDERS || self.archive.version.is_some() {
            return;
        }
        match action {
            Action::Open => {
                self.open_catalog(cx);
                self.library.page = Page::Import;
                self.library.importing = Some(Panel::default());
                self.focus.focus(w, cx);
            }
            Action::Pick(mode) => {
                let Some(panel) = self.library.importing.as_mut() else {
                    return;
                };
                if panel.busy || panel.picking {
                    return;
                }
                let token = panel.cancel.clone();
                let page = self.idx;
                let ticket = session::epoch(cx);
                panel.picking = true;
                let picker = picker::import(mode, w, cx);
                cx.spawn(async move |view, cx| {
                    let result = picker.await;
                    let _ = view.update(cx, |v, cx| {
                        if !session::valid(ticket, cx)
                            || token.load(Ordering::Relaxed)
                            || v.shielded()
                        {
                            return;
                        }
                        let Some(panel) = v.library.importing.as_mut() else {
                            return;
                        };
                        panel.picking = false;
                        match result {
                            Ok(Some(paths)) if !paths.is_empty() => {
                                v.read_import(paths, mode, page, cx)
                            }
                            Ok(_) => {}
                            Err(error) => v.io.error = Some(error),
                        }
                        cx.notify()
                    });
                })
                .detach();
            }
            Action::Submit => {
                if self.stale_folder_import(cx) {
                    self.cancel_folder_import();
                    cx.notify();
                    return;
                }
                if let Some(batch) = self
                    .library
                    .importing
                    .as_mut()
                    .and_then(|panel| panel.batch.take())
                {
                    self.switch_to(session::Target::Import(Box::new(batch)), cx);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn read_import(
        &mut self,
        paths: Vec<PathBuf>,
        mode: Option<Mode>,
        page: usize,
        cx: &mut Context<Self>,
    ) {
        self.read_import_at(paths, Source::Picker(mode), page, cx)
    }

    pub(super) fn read_import_at(
        &mut self,
        paths: Vec<PathBuf>,
        source: Source,
        page: usize,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.library.page, Page::Import)
            || self.io.blocked()
            || self.shielded()
            || session::pending(cx)
            || self.library.importing.as_ref().is_none_or(|p| p.busy)
        {
            return;
        }
        let page = if matches!(source, Source::Picker(Some(_)) | Source::MainJson(_)) {
            FOLDERS
        } else {
            page
        };
        let Some(map) = self.maps.get(page) else {
            return;
        };
        let parent = map.id.clone();
        let at = match source {
            Source::Picker(_) => placement(map),
            Source::Folder(point) | Source::MainJson(point) => point,
        };
        let ticket = session::epoch(cx);
        let mut panel = Panel::default();
        let mut drop_session = None;
        if !matches!(source, Source::Picker(_)) {
            let Some(store) = self.io.store.as_ref() else {
                return;
            };
            let session = store.import_session();
            panel.origin = Some(DropOrigin {
                ticket,
                session: session.clone(),
                source: self.idx,
                source_id: self.maps[self.idx].id.clone(),
                target: page,
                parent: parent.clone(),
            });
            drop_session = Some(session);
        }
        panel.busy = true;
        panel.target = if page == FOLDERS {
            crate::tr_owned("Основная карта")
        } else {
            map.title.clone()
        };
        let token = panel.cancel.clone();
        self.library.importing = Some(panel);
        self.io.error = None;
        let worker = token.clone();
        let epoch = session::clock(cx);
        let language = crate::language_ui::output_language();
        let task = cx.background_spawn(async move {
            let cancel =
                || worker.load(Ordering::Relaxed) || epoch.load(Ordering::SeqCst) != ticket;
            match source {
                Source::Picker(Some(mode)) => {
                    Batch::read_localized(&paths, mode, at, &language, &cancel)
                }
                Source::Picker(None) => Batch::add_files(&paths, &parent, at, &cancel),
                Source::Folder(_) => Batch::dropped_files(
                    &paths,
                    &parent,
                    at,
                    drop_session.ok_or("Импорт отменён")?,
                    &cancel,
                ),
                Source::MainJson(_) => {
                    let [path] = paths.as_slice() else {
                        return Err("Импорт отменён");
                    };
                    return Ok(
                        match Batch::dropped_json(
                            path,
                            at,
                            drop_session.ok_or("Импорт отменён")?,
                            &cancel,
                        )? {
                            Some(batch) => Read::Preview(batch),
                            None => Read::Project(path.clone()),
                        },
                    );
                }
            }
            .map(Read::Preview)
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |v, cx| {
                if token.load(Ordering::Relaxed) {
                    return;
                }
                if v.stale_folder_import(cx) {
                    v.cancel_folder_import();
                    cx.notify();
                    return;
                }
                if !session::valid(ticket, cx) || v.shielded() {
                    return;
                }
                let Some(panel) = v.library.importing.as_mut() else {
                    return;
                };
                panel.busy = false;
                match result {
                    Ok(Read::Preview(batch)) => panel.batch = Some(batch),
                    Ok(Read::Project(path)) => {
                        v.cancel_folder_import();
                        v.open_paths(&[path], cx);
                    }
                    Err(message) => v.io.error = Some(message),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
}
