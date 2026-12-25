//! Open from the demo in a file window, then switch workspaces within it.
//! Never resolve filenames or other references from inside a document.
use super::{
    FOLDERS, MapView, Palette, creation, device_ui::Status, import_ui, library_ui, session,
    window_options, workspace,
};
use gpui::{
    App, AppContext, Context, Div, DragMoveEvent, ExternalPaths, Styled, Window, div, px, rgb,
};
use std::path::{Path, PathBuf};
use videron_map::{
    Pos,
    legacy_history::History,
    legacy_workspace::Loaded,
    storage::{LOCKED, Store},
};
use zeroize::Zeroizing;
const EXPECTED: &str = "Перетащите один локальный файл .json или .space";
const READING: &str = "Открываю пространство…";

#[derive(Clone, Copy)]
struct FolderDrop {
    page: usize,
    point: Option<Pos>,
}

impl FolderDrop {
    fn marker(id: usize) -> Self {
        Self {
            page: FOLDERS + id,
            point: None,
        }
    }
}

fn dropped_json(paths: &[PathBuf]) -> Option<&Path> {
    let [path] = paths else { return None };
    let ext = path.extension()?;
    if !path.is_absolute()
        || !(ext.eq_ignore_ascii_case("json") || ext.eq_ignore_ascii_case("space"))
    {
        return None;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let mut parts = path.components();
        let Component::Prefix(prefix) = parts.next()? else {
            return None;
        };
        // Exclude UNC and device paths, including alternate data streams.
        if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
            || parts.any(|part| part.as_os_str().as_encoded_bytes().contains(&b':'))
        {
            return None;
        }
    }
    Some(path)
}

pub(super) struct Opened {
    pub file: Loaded,
    pub history: Option<Result<History, &'static str>>,
    pub revision: Option<String>,
    pub store: Option<Store>,
}
pub(super) fn load(path: &Path) -> Result<Opened, &'static str> {
    load_file(path, None)
}
pub(super) fn load_file(path: &Path, password: Option<&str>) -> Result<Opened, &'static str> {
    let opened = Store::open(path, password)?;
    Ok(Opened {
        file: opened.file,
        history: opened.history,
        revision: None,
        store: Some(opened.store),
    })
}

impl MapView {
    pub(super) fn show_revision_note(&mut self, id: &str) {
        let found = self
            .maps
            .iter()
            .enumerate()
            .skip(FOLDERS)
            .find_map(|(i, m)| {
                m.scene
                    .nodes
                    .iter()
                    .position(|n| n.id == id)
                    .map(|j| (i, j))
            });
        if let Some((page, index)) = found {
            self.navigate(page, Some(index))
        } else {
            self.notice = Some("Заметки нет в этой версии")
        }
    }

    pub(super) fn choose_workspace(&mut self, cx: &mut Context<Self>) {
        let ticket = session::epoch(cx);
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::tr("Открыть файл Videron (.space, .json)")),
        });
        cx.spawn(async move |view, cx| {
            let response = prompt.await;
            if !cx.update(|cx| session::valid(ticket, cx)) {
                return;
            }
            let _ = view.update(cx, |v, cx| match response {
                Ok(Ok(Some(paths))) => v.open_paths(&paths, cx),
                Ok(Ok(None)) => {}
                _ => {
                    v.notice = Some("Не удалось открыть окно выбора файла");
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn accepts_files(&self, cx: &App) -> bool {
        self.editors.current.is_none()
            && !self.io.blocked()
            && !self.access.menu
            && !self.shielded()
            && !session::pending(cx)
    }

    // Both hover and release use the same hit test. In particular the
    // backdrop and title of a floating folder are outside its content.
    fn folder_under_pointer(&self, w: &Window) -> Option<FolderDrop> {
        if self.idx < FOLDERS {
            return None;
        }
        let at = super::pos(w.mouse_position());
        if at.x < self.sidebar(w) {
            return self
                .explorer
                .target_row(at.y - self.tree_origin(), self.tree_height(w))
                .map(FolderDrop::marker);
        }
        let local = self.relative(w.mouse_position(), w);
        let half = self.extent(w) * 0.5;
        if local.x.abs() >= half.x || local.y.abs() >= half.y {
            if let Some(panel) = self.panel(w) {
                let offset = at - self.map_origin(w);
                let inside = offset - panel.origin;
                let size = self.map_size(w);
                if offset.x >= 0.
                    && offset.y >= 0.
                    && offset.x < size.x
                    && offset.y < size.y
                    && !(inside.x >= 0.
                        && inside.x < panel.size.x
                        && inside.y >= 0.
                        && inside.y < panel.size.y)
                {
                    return workspace::marker_at(&self.maps[FOLDERS], offset - size * 0.5, None)
                        .map(FolderDrop::marker);
                }
            }
            return None;
        }
        if self.show_tiles() {
            return self.tile_target(at, w, true).map(FolderDrop::marker);
        }
        if self.explorer.list {
            return self
                .explorer
                .list_item(at)
                .filter(|r| r.is_folder())
                .map(|r| FolderDrop::marker(r.page))
                .or_else(|| {
                    (self.idx > FOLDERS).then_some(FolderDrop {
                        page: self.idx,
                        point: None,
                    })
                });
        }
        let map = &self.maps[self.idx];
        if let Some(id) = workspace::marker_at(map, local, None) {
            return Some(FolderDrop::marker(id));
        }
        (self.idx > FOLDERS).then_some(FolderDrop {
            page: self.idx,
            point: Some(map.scene.camera.world(local)),
        })
    }

    fn folder_drop_point(&self, target: FolderDrop) -> Pos {
        if let Some(point) = target.point {
            return point;
        }
        let map = &self.maps[target.page];
        // An unopened empty folder has no useful camera yet. Start at its
        // marker as in the original map. Otherwise prefer a vacant point.
        let page = target.page - FOLDERS;
        if map.scene.nodes.is_empty()
            && map.markers.is_empty()
            && map.ink.is_empty()
            && map.grids.is_empty()
            && let Some(parent) = self.explorer.index.ancestors(page).nth(1)
            && let Some(marker) = self.maps[FOLDERS + parent]
                .markers
                .iter()
                .find(|m| m.target == page)
        {
            return marker.pos;
        }
        creation::vacancy(map)
    }

    fn can_drop_folder_files(&self, cx: &App) -> bool {
        self.io.store.is_some()
            && self.archive.version.is_none()
            && self.preview.is_none()
            && self.accepts_files(cx)
    }

    pub(super) fn move_workspace_file(
        &mut self,
        drag: &DragMoveEvent<ExternalPaths>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // GPUI 0.3 updates input modality before translating FileDrop
        // into a mouse move. After a keypress this suppresses every drop
        // hitbox. Forward the real drag move once, after dispatch returns.
        if w.last_input_was_keyboard() {
            let motion = drag.event.clone();
            w.defer(cx, move |w, cx| {
                if w.last_input_was_keyboard()
                    && cx.has_active_drag()
                    && motion.position == w.mouse_position()
                {
                    w.dispatch_event(gpui::PlatformInput::MouseMove(motion), cx);
                }
            });
        }
        let page = self
            .can_drop_folder_files(cx)
            .then(|| self.folder_under_pointer(w))
            .flatten()
            .map(|t| t.page);
        if self.library.drop_folder != page {
            self.library.drop_folder = page;
            cx.notify();
        }
    }

    pub(super) fn refresh_file_drop(&mut self, w: &Window, cx: &App) {
        // FileDropEvent::Exited causes a refresh without a regular mouse exit.
        if self.library.drop_folder.is_some()
            && (!cx.has_active_drag()
                || !self.can_drop_folder_files(cx)
                || self.folder_under_pointer(w).map(|t| t.page) != self.library.drop_folder)
        {
            self.library.drop_folder = None;
        }
    }

    #[cfg(feature = "screenshots")]
    pub(super) fn check_file_drop_target(&self) -> Option<usize> {
        self.library.drop_folder
    }

    pub(super) fn file_drop_frame(&self, w: &Window, pal: Palette) -> Option<Div> {
        if self.library.drop_folder != Some(self.idx) {
            return None;
        }
        let size = self.extent(w);
        let origin = self.center(w) - size * 0.5;
        Some(
            div()
                .absolute()
                .left(px(origin.x))
                .top(px(origin.y))
                .w(px(size.x))
                .h(px(size.y))
                .rounded_lg()
                .border_2()
                .border_color(rgb(pal.highlight)),
        )
    }

    pub(super) fn drop_workspace_file(
        &mut self,
        paths: &ExternalPaths,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hovered = self.library.drop_folder.take();
        if hovered.is_some() {
            cx.notify();
        }
        let files = paths.paths();
        if files.is_empty() || !self.accepts_files(cx) {
            return;
        }
        let target = self.folder_under_pointer(w);
        if hovered.is_some() && hovered != target.map(|t| t.page) {
            return;
        }
        if let Some(target) = target {
            if self.can_drop_folder_files(cx) {
                let at = self.folder_drop_point(target);
                self.catalog_action(library_ui::Command::Import(import_ui::Action::Open), w, cx);
                self.read_import_at(
                    files.to_vec(),
                    import_ui::Source::Folder(at),
                    target.page,
                    cx,
                );
            }
            return;
        }
        if self.idx > FOLDERS && self.io.store.is_some() {
            // Outside the folder body a drop must not switch projects.
            return;
        }
        if self.io.store.is_some() && self.idx == FOLDERS && self.archive.version.is_none() {
            if dropped_json(files)
                .and_then(Path::extension)
                .is_some_and(|ext| ext.eq_ignore_ascii_case("space"))
            {
                self.open_paths(files, cx);
                return;
            }
            // A mixed drop is always one import. In particular a Python or
            // Markdown companion cannot turn a project into a text note.
            let candidate = files.iter().any(|f| {
                f.extension().is_some_and(|e| {
                    e.eq_ignore_ascii_case("json") || e.eq_ignore_ascii_case("space")
                })
            });
            let source = if candidate {
                let at = self
                    .scene()
                    .camera
                    .world(self.relative(w.mouse_position(), w));
                if dropped_json(files).is_some() {
                    import_ui::Source::MainJson(at)
                } else {
                    import_ui::Source::Folder(at)
                }
            } else if files.iter().any(|f| {
                f.extension().is_none_or(|e| {
                    ["md", "markdown", "excalidraw", "csv", "tsv", "zip"]
                        .iter()
                        .any(|s| e.eq_ignore_ascii_case(s))
                })
            }) {
                import_ui::Source::Picker(Some(videron_map::note_import::Mode::Files))
            } else {
                let at = self
                    .scene()
                    .camera
                    .world(self.relative(w.mouse_position(), w));
                import_ui::Source::Folder(at)
            };
            self.catalog_action(library_ui::Command::Import(import_ui::Action::Open), w, cx);
            self.read_import_at(files.to_vec(), source, FOLDERS, cx);
        } else {
            self.open_paths(files, cx);
        }
    }
    pub(super) fn open_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let Some(path) = dropped_json(paths).map(Path::to_owned) else {
            self.notice = Some(EXPECTED);
            cx.notify();
            return;
        };
        if self.io.store.is_some() {
            self.switch_file(path, None, cx);
        } else if self.library.profile.is_some() {
            self.open_first(path, None, cx);
        } else {
            self.load_path(path, None, cx);
        }
    }
    pub(super) fn load_path(
        &mut self,
        path: PathBuf,
        password: Option<Zeroizing<String>>,
        cx: &mut Context<Self>,
    ) {
        let pending = path.clone();
        let device = self.io.enrollment_device(cx);
        let remember = self.io.remember();
        self.open_source(
            move |status| {
                let opened = status.open(
                    &path,
                    password.as_ref().map(|p| p.as_str()),
                    remember,
                    device.as_ref(),
                )?;
                Ok(Opened {
                    file: opened.file,
                    history: opened.history,
                    revision: None,
                    store: Some(opened.store),
                })
            },
            None,
            Some(pending),
            cx,
        );
    }
    pub(super) fn open_source(
        &mut self,
        work: impl FnOnce(&mut Status) -> Result<Opened, &'static str> + Send + 'static,
        focus_note: Option<String>,
        unlock_path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.io.busy.is_some() {
            return;
        }
        self.io.busy = Some(READING);
        let dark = self.dark;
        self.notice = Some(READING);
        cx.notify();
        let ticket = session::epoch(cx);
        let manual = self.io.dialog.is_some();
        let owner = self.access.window;
        let loaded = cx.background_spawn(async move {
            let mut status = Status::default();
            let result = work(&mut status);
            (result, status)
        });
        cx.spawn(async move |source, cx| {
            let (result, status) = loaded.await;
            if source.upgrade().is_none() || !cx.update(|cx| session::valid(ticket, cx)) {
                return;
            }
            let result = if result.is_ok() && !manual && !cx.update(|cx| status.allowed(cx)) {
                Err(LOCKED)
            } else {
                result
            };
            let error = match result {
                Err(message) => Some(message),
                Ok(file) => {
                    let status = status.clone();
                    let hidden = std::env::args().any(|a| a == "--smoke");
                    let mut options = cx.update(|cx| window_options(hidden, cx));
                    if !hidden && let Some(owner) = owner {
                        let _ = owner.update(cx, |_, w, cx| {
                            crate::display::placement::secondary(w, cx, &mut options)
                        });
                    }
                    if let Some(titlebar) = &mut options.titlebar {
                        titlebar.title = Some(
                            format!(
                                "Videron  ·  {}",
                                file.revision
                                    .as_deref()
                                    .unwrap_or(&crate::tr("Пространство"))
                            )
                            .into(),
                        );
                    }
                    cx.open_window(options, move |w, cx| {
                        cx.new(move |cx| {
                            if !session::valid(ticket, cx) || (!manual && !status.allowed(cx)) {
                                w.remove_window();
                                return MapView::new(w, cx);
                            }
                            let mut view = MapView::initial(w, cx, Some(file));
                            view.dark = dark;
                            view.file_ready(status, manual, cx);
                            if let Some(id) = focus_note {
                                view.show_revision_note(&id)
                            }
                            view
                        })
                    })
                    .await
                    .err()
                    .map(|_| "Не удалось открыть пространство")
                }
            };
            let _ = source.update(cx, |view, cx| {
                if !session::valid(ticket, cx) {
                    return;
                }
                view.io.busy = None;
                if error == Some(LOCKED) {
                    view.io.device.prompt = status;
                    view.io.pending_path = unlock_path;
                } else if let Some(message) = error
                    && view.io.dialog.is_some()
                {
                    view.io.error = Some(message);
                    view.io.refocus = true;
                } else if error.is_none() {
                    view.io.dismiss();
                }
                cx.notify();
                if error.is_some() || view.notice == Some(READING) {
                    view.notice = error.filter(|e| *e != LOCKED && view.io.dialog.is_none());
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_absolute_json_path_is_required() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Мои сетки.JSON");
        assert_eq!(
            dropped_json(std::slice::from_ref(&path)),
            Some(path.as_path())
        );
        assert!(dropped_json(&[path.with_extension("space")]).is_some());
        assert!(dropped_json(&[]).is_none());
        assert!(dropped_json(&[path.clone(), path.clone()]).is_none());
        assert!(dropped_json(&[path.with_extension("json.bak")]).is_none());
        assert!(dropped_json(&[PathBuf::from("relative.json")]).is_none());
        #[cfg(windows)]
        for foreign in [
            r"\\host\share\x.json",
            r"\\.\pipe\x.json",
            r"C:\test:ads.json",
        ] {
            assert!(dropped_json(&[PathBuf::from(foreign)]).is_none());
        }
    }

    #[test]
    fn fixture_loads_from_disk_without_falling_back_on_invalid_input() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(matches!(load(root), Err(EXPECTED)));
        assert!(load(&root.join("Cargo.toml")).is_err());
        let workspace = load(&root.join("fixtures/grids.json")).unwrap();
        let map = &workspace.file.maps[0];
        assert_eq!(map.grids.len(), 2);
        assert!(map.grids.iter().any(|g| !g.stages.is_empty()));
    }
}
