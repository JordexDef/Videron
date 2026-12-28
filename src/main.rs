#![cfg_attr(windows, windows_subsystem = "windows")]
mod acp_ui;
mod activity;
mod ai_ui;
mod archive_ui;
mod assignment;
mod autosave;
mod backup_ui;
mod batch_bar;
mod board_paint;
mod client_launch;
mod collection;
mod color_picker;
mod creation;
mod data_editor;
mod desktop_bench;
mod device_ui;
mod display;
mod document_paint;
mod document_view;
mod draw;
mod editor;
mod editor_code;
mod editor_doc;
mod editor_host;
mod editor_links;
mod editor_location;
mod editor_sessions;
mod editor_widgets;
mod export_ui;
mod extension_ui;
mod find_history;
mod focus_mode;
mod folder_actions;
mod folder_keys;
mod folder_sync;
mod grid_picker;
mod grid_ui;
mod idea_panel;
mod import_ui;
#[cfg(feature = "screenshots")]
mod ink_checks;
mod ink_paint;
mod ink_text;
mod language_ui;
#[cfg(feature = "screenshots")]
mod library_checks;
mod library_panel;
mod library_search;
mod library_sidebar;
mod library_start;
mod library_tools;
mod library_ui;
#[cfg(target_os = "macos")]
mod mac_menu;
mod mcp_ui;
use language_ui::{tr, tr_format, tr_owned};
mod map_links;
mod map_metrics_ui;
mod map_motion;
mod map_reading;
mod map_routes;
mod map_transition;
mod map_views;
#[cfg(any(test, target_os = "linux", target_os = "macos"))]
mod native_clipboard;
mod note_copy;
mod note_delete;
mod note_style;
mod paired_hover;
mod pen_input;
mod persist_ui;
mod quick;
mod quick_look;
mod reading_jump;
mod rotation;
mod row_selection;
mod search_scope;
mod server_projects;
mod server_ui;
mod session;
mod session_checks;
mod session_panel;
mod settings;
#[cfg(windows)]
mod update_ui;
#[cfg(windows)]
mod updater;
mod shell;
mod shortcuts;
mod sketch;
mod space_protection;
mod speech_ui;
mod stage_panel;
mod track_tree;
mod tree_keys;
use library_panel::voice_ui;
mod windows_session;
mod workspace_file;
mod workspace_tasks;
use sketch::InkAction;
mod workspace;
use videron_map::board::{self, Board};
use workspace::Edit;
mod block_transfer;
mod docking;
mod explorer;
mod labels;
mod lines;
mod navigation;
mod protected_title;
mod tab_icon;
mod tab_session;
mod tab_transfer;
mod tabs;
mod tile_preview;
mod tiles;
use explorer::{Browse, Explorer};
use navigation::{auto_button, quantity};
use tabs::Tab;
mod checks;
use labels::LabelHits;
use std::{cell::RefCell, rc::Rc, time::Instant};
use videron_map::folders::{self, FolderMap};
const FOLDERS: usize = 2;
use draw::{DARK, Frame, LIGHT, Palette, pos};
use gpui::{prelude::*, *};
use videron_map::{Pos, Scene, p};

mod surfaces;
mod typography;
use typography::ui_font;

// Keep the original text metrics inside authored documents and drawings.
const FONT: &str = if cfg!(windows) {
    "Segoe UI"
} else {
    ".SystemUIFont"
};
const HEADER: f32 = 56.;
const FOOTER: f32 = 48.;
#[derive(Clone, Copy)]
enum Action {
    Ink(InkAction),
    Browse(Browse),
    Edit(Edit),
    Scene(usize),
    Grids,
    OpenFile,
    UnlockNote,
    LockNote,
    SessionMenu,
    NewNote,
    NewQuick,
    NewData(&'static str),
    DeleteNotes,
    RemoveFrame,
    NewCanvas,
    DraftNote,
    AddFiles,
    ProtectNote,
    LibraryPassword(bool),
    RenameNote,
    SaveFile,
    CopyFile,
    DialogOk,
    DialogCancel,
    Discard,
    Versions,
    Export(usize),
    Wider,
    ActualSize,
    NewTrack,
    AppendStage,
    NameGrid,
    EnterFolder(usize),
    Arrange(videron_map::folder_layout::Mode),
    Follow(usize, usize),
    Back,
    Automatic,
    Pin,
    ReleaseSeats,
    Hand(bool),
    Undo(bool),
    SkipStaleUndo(board::UndoConflict),
    Zoom(f32),
    Reset,
    Fit,
    Links,
    Connect,
    Labels,
    ReadOnZoom,
    Grid,
    Theme,
    Close,
}
struct MapView {
    pen: pen_input::Bridge,
    maps: Vec<FolderMap>,
    board: Board,
    explorer: Explorer,
    drawing: sketch::Drawing,
    color_edit: Option<color_picker::ColorEdit>,
    draft: Option<workspace::Draft>,
    selected_grid: Option<u64>,
    grid_hover: Option<grid_ui::Hover>,
    grid_drag: Option<grid_ui::Drag>,
    stage_popup: Option<stage_panel::Popup>,
    assignment: Option<assignment::Picker>,
    note_style: Option<note_style::Dialog>,
    metrics: map_metrics_ui::Metrics,
    transition: map_transition::Transition,
    stage_drop: Option<assignment::Drop>,
    grids_open: bool,
    imported: bool,
    editors: editor_host::Editors,
    focus_mode: focus_mode::State,
    undo_sessions: editor_sessions::Sessions,
    cameras: map_views::Memory,
    links_panel: bool,
    location: Option<editor_location::Picker>,
    tasks: workspace_tasks::Tasks,
    idea: idea_panel::Plan,
    connect: Option<map_links::Connect>,
    reader: document_view::Reader,
    io: persist_ui::Session,
    access: session::Access,
    library: library_ui::Library,
    #[cfg(windows)]
    updates: update_ui::State,
    tools: Option<library_tools::ToolsMenu>,
    quick: quick::QuickCapture,
    search: library_search::Search,
    map_search: Option<library_search::MapSearch>,
    search_return: library_search::SearchReturn,
    archive: archive_ui::Archive,
    other_workspace: Option<grid_ui::Workspace>,
    ai_job: Option<ai_ui::Job>,
    #[cfg(feature = "screenshots")]
    ai_test: Option<Vec<videron_map::ai_copy::Copy>>,
    notice: Option<&'static str>,
    trail: Vec<(usize, Option<usize>)>,
    label_hits: Rc<RefCell<LabelHits>>,
    layers: lines::Layers,
    zoom_frame: shell::ZoomFrame,
    note_dock: Option<workspace::NoteDock>,
    last_frame: Option<Instant>,
    skipped: usize,
    frames: u64,
    idx: usize,
    seen: Vec<bool>,
    focus: FocusHandle,
    tab_focus: FocusHandle,
    tab_return: Option<WeakFocusHandle>,
    tool_cursor: Option<usize>,
    folder_cursor: Option<folder_keys::Cursor>,
    space: bool,
    hand: bool,
    grid: bool,
    links: bool,
    free_layout: bool,
    labels: bool,
    read_on_zoom: bool,
    dark: Option<bool>,
    system_dark: bool,
    display: Rc<display::Scale>,
    initial_display: Option<videron_map::profile::DisplayOptions>,
    window_file: Option<videron_map::profile::WindowFile>,
    preview: Option<usize>,
}
fn viewport(window: &Window) -> Pos {
    let s = window.viewport_size();
    p(s.width.into(), f32::from(s.height) - HEADER - FOOTER)
}
// Only stable, public control IDs belong in the automation tree. GPUI
// registers AccessKit Click for on_click and dispatches through the normal
// hit test, so assistive clients get the same guards as pointer activation.
fn accessible_button<T: StatefulInteractiveElement>(
    button: T,
    id: &'static str,
    label: SharedString,
) -> T {
    button
        .role(accesskit::Role::Button)
        .accessibility_id(id)
        .aria_label(label)
}

fn button(
    id: &'static str,
    label: &'static str,
    action: Action,
    active: bool,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> Stateful<Div> {
    button_frame(id, label, action, active, pal, cx)
        .hover(move |b| b.bg(rgb(if active { pal.active } else { pal.hover() })))
        .active(move |b| b.bg(rgb(pal.active)))
}

// GPUI accepts only one hover and active style per control. Callers with
// custom interaction colours start from the unstyled interaction states.
fn button_frame(
    id: &'static str,
    label: &'static str,
    action: Action,
    active: bool,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> Stateful<Div> {
    let label = crate::tr(label);
    let name = match id {
        "minus" => crate::tr("Отдалить · −"),
        "plus" => crate::tr("Приблизить · +"),
        _ => label.clone(),
    };
    let toggle = matches!(
        action,
        Action::Hand(_)
            | Action::Scene(_)
            | Action::Grids
            | Action::Grid
            | Action::Links
            | Action::Labels
            | Action::Versions
            | Action::ActualSize
    );
    let button = accessible_button(div().id(id), id, name);
    #[cfg(feature = "screenshots")]
    let button = if matches!(id, "skip-stale-undo" | "grid-size" | "name-ok") {
        library_checks::watch_filter(button.relative(), id)
    } else {
        button
    };
    button
        .when(toggle, |b| b.aria_toggled(active.into()))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .h(px(30.))
        .px(px(11.))
        .rounded_md()
        .text_size(px(13.))
        .text_color(rgb(if active { pal.highlight } else { pal.text }))
        .when(active, |b| b.bg(rgb(pal.active)))
        .on_click(cx.listener(move |v, _, w, cx| v.act(action, w, cx)))
        .child(label)
}
fn split(pal: Palette) -> Div {
    div().mx_2().h(px(18.)).w(px(1.)).bg(rgb(pal.line))
}
impl MapView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::initial(window, cx, None)
    }
    fn initial(
        window: &mut Window,
        cx: &mut Context<Self>,
        file: Option<workspace_file::Opened>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // Some platforms repeat deactivation notifications for hidden windows.
        let mut active = window.is_window_active();
        cx.observe_window_activation(window, move |v, w, cx| {
            if std::mem::replace(&mut active, w.is_window_active()) != w.is_window_active() {
                if !w.is_window_active() {
                    v.cancel_tab_copy(cx);
                }
                // Pause compositor-only title sprites while the app is inactive.
                cx.notify();
            }
            if !w.is_window_active() {
                pen_input::abort(v, w, cx);
            }
            if session::pending(cx) || v.shielded() {
                return;
            }
            v.expire_notes(w, cx);
            if !w.is_window_active() {
                v.explorer.look.cancel_tap();
            }
            if !w.is_window_active()
                && (v.explorer.ancestors.take().is_some()
                    || v.explorer.row_menu.take().is_some()
                    || v.assignment.take().is_some()
                    || v.explorer.picker.take().is_some()
                    || v.color_edit.take().is_some()
                    || v.stage_popup
                        .take_if(|popup| popup.input.is_none())
                        .is_some())
            {
                v.focus.focus(w, cx);
                cx.notify();
            }
            if !w.is_window_active()
                && (v.space
                    || v.scene().active()
                    || v.draft.is_some()
                    || v.grid_drag.is_some()
                    || v.drawing.active()
                    || v.explorer.pane.drag.is_some()
                    || v.explorer.resizing.is_some()
                    || v.explorer.press.is_some())
            {
                v.space = false;
                v.cancel_drag();
                cx.notify()
            }
        })
        .detach();
        cx.observe_window_appearance(window, |v, w, cx| v.system_theme_changed(w, cx))
            .detach();
        cx.observe_window_visibility(window, |v, visibility, _, cx| {
            v.last_frame = None;
            if visibility.is_visible() {
                cx.notify()
            } else {
                v.transition.interrupt(cx);
                v.explorer.look.cancel_tap();
                v.space = false;
                v.flush_cameras(cx);
            }
        })
        .detach();
        // A file window contains no demo notes or background stress scene.
        let mut maps: Vec<_> = (0..FOLDERS).map(|_| FolderMap::default()).collect();
        let home = file.is_none() && session::library_window(cx);
        let imported = file.is_some() || home;
        let mut reader = document_view::Reader::default();
        cx.on_release(|v, cx| {
            v.flush_cameras(cx);
            v.reader.release(cx);
        })
        .detach();
        let mut archive = archive_ui::Archive::default();
        let mut io = persist_ui::Session::default();
        let board = if let Some(opened) = file {
            io.store = opened.store;
            archive.source = opened.history;
            archive.version = opened.revision;
            let file = opened.file;
            reader.sources = file.documents;
            maps.extend(file.maps);
            file.board
        } else if home {
            maps.push(FolderMap::default());
            Board::default()
        } else {
            maps[0].scene = Scene::demo();
            maps[1].scene = Scene::stress(10000);
            maps.extend(folders::demo());
            let mut board = Board::demo();
            board.seed_demo(&mut maps[FOLDERS..]);
            board
        };
        let mut view = Self {
            pen: pen_input::Bridge::install(window, cx),
            seen: vec![false; maps.len()],
            explorer: Explorer::new(&maps[FOLDERS..]),
            maps,
            board,
            draft: None,
            drawing: Default::default(),
            color_edit: None,
            selected_grid: None,
            grid_hover: None,
            grid_drag: None,
            stage_popup: None,
            assignment: None,
            note_style: None,
            metrics: Default::default(),
            transition: Default::default(),
            stage_drop: None,
            grids_open: false,
            imported,
            editors: Default::default(),
            focus_mode: Default::default(),
            undo_sessions: Default::default(),
            cameras: Default::default(),
            links_panel: false,
            location: None,
            tasks: Default::default(),
            idea: Default::default(),
            connect: None,
            reader,
            io,
            access: Default::default(),
            library: Default::default(),
            #[cfg(windows)]
            updates: Default::default(),
            tools: None,
            quick: Default::default(),
            search: Default::default(),
            search_return: Default::default(),
            map_search: None,
            archive,
            other_workspace: None,
            ai_job: None,
            #[cfg(feature = "screenshots")]
            ai_test: None,
            notice: None,
            idx: 0,
            trail: vec![],
            label_hits: Rc::default(),
            layers: Rc::default(),
            zoom_frame: Default::default(),
            note_dock: None,
            last_frame: None,
            skipped: 0,
            frames: 0,
            focus,
            tab_focus: cx.focus_handle(),
            tab_return: None,
            tool_cursor: None,
            folder_cursor: None,
            space: false,
            grid: true,
            hand: false,
            links: true,
            free_layout: false,
            labels: true,
            read_on_zoom: true,
            dark: None,
            system_dark: display::Display::system_dark(window, cx),
            display: display::Display::window(window, cx),
            initial_display: None,
            window_file: None,
            preview: None,
        };
        view.access.window = Some(window.window_handle());
        cx.on_app_quit(|v, _| {
            v.stop_mcp();
            std::future::ready(())
        })
        .detach();
        if home || view.io.store.is_some() {
            view.guard_close(window, cx);
        }
        if imported {
            view.explorer.tree = true;
            view.navigate(FOLDERS, None);
        }
        view.loaded_for_saving(cx);
        view
    }
    fn scene(&self) -> &Scene {
        &self.maps[self.idx].scene
    }
    fn scene_mut(&mut self) -> &mut Scene {
        &mut self.maps[self.idx].scene
    }
    fn dark(&self, _window: &Window) -> bool {
        self.dark.unwrap_or(self.system_dark)
    }
    fn system_theme_changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let current = display::Display::system_dark(w, cx);
        if self.system_dark != current {
            self.system_dark = current;
            if self.dark.is_none() {
                w.refresh();
                cx.notify();
            }
        }
    }
}

fn window_options(smoke: bool, cx: &mut App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1220.), px(840.)), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(display::MIN_WIDTH), px(display::MIN_HEIGHT))),
        titlebar: Some(TitlebarOptions {
            title: Some("Videron".into()),
            ..Default::default()
        }),
        focus: !smoke,
        show: !smoke,
        ..Default::default()
    }
}
fn main() {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new(videron_map::extensions::webkit::ARG))
    {
        std::process::exit(videron_map::extensions::webkit::run_child());
    }
    let client_launch::Options {
        measure,
        desktop,
        smoke,
        #[cfg(windows)]
        note,
    } = match client_launch::parse(std::env::args_os().skip(1)) {
        Ok(client_launch::Launch::Client(options)) => options,
        Ok(client_launch::Launch::TemporaryMcp) => {
            if client_launch::legacy_mcp::run().is_err() {
                std::process::exit(1);
            }
            return;
        }
        Ok(client_launch::Launch::Mcp) => {
            if videron_map::mcp::stdio().is_err() {
                std::process::exit(1);
            }
            return;
        }
        Err(code) => std::process::exit(code),
    };
    // Cargo can replace the debug executable between two subprocesses
    // of a restart test. Never fall back to the full visual suite with the
    // recovery writer enabled if this build lacks the requested harness.
    #[cfg(not(feature = "screenshots"))]
    if smoke
        && std::env::args().any(|arg| {
            arg.starts_with("--recovery-check=")
                || arg.starts_with("--library-check=")
                || arg.starts_with("--device-check=")
                || arg == "--ink-check"
        })
    {
        eprintln!("This test requires the screenshots feature.");
        std::process::exit(2);
    }
    #[cfg(windows)]
    let instance = if smoke {
        None
    } else {
        match client_launch::Instance::claim(note.as_deref()) {
            Ok(Some(owner)) => Some(owner),
            Ok(None) => return,
            Err(_) => std::process::exit(1),
        }
    };
    let display = display::Display::default();
    let platform = display.platform(gpui_platform::current_platform(false));
    let fonts = platform.text_system();
    Application::with_platform(platform).run(move |cx: &mut App| {
        cx.set_global(display);
        rotation::install(fonts, cx);
        typography::install(cx);
        #[cfg(windows)]
        cx.set_text_rendering_mode(gpui::TextRenderingMode::Grayscale);
        // Register locally for canvas labels, without installing a system font.
        // Missing glyphs still use the platform's fallback fonts.
        if cx
            .text_system()
            .add_fonts(vec![std::borrow::Cow::Borrowed(
                include_bytes!("../assets/excalifont/Excalifont-Regular.ttf").as_slice(),
            )])
            .is_err()
        {
            eprintln!("Excalifont could not be loaded. Using the system font.");
        }
        session::install(smoke, cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let mut options = window_options(smoke, cx);
        #[cfg(all(feature = "screenshots", target_os = "linux"))]
        if smoke && std::env::var("VD_TEST_XCLIP").as_deref() == Ok("isolated") {
            options.show = true;
        }
        let file = display::placement::prepare(smoke, &mut options, cx);
        #[cfg(windows)]
        {
            display::placement::observe(cx);
            // Defer native presentation until the first themed frame.
            options.show = false;
        }
        #[cfg(all(feature = "screenshots", windows))]
        let test_geometry = smoke && file.is_some();
        #[cfg(all(feature = "screenshots", windows))]
        let test_bounds = options.window_bounds;
        let handle = cx.open_window(options, move |w, cx| {
            cx.new(|cx| {
                let mut view = MapView::new(w, cx);
                view.window_file = file;
                view
            })
        });
        cx.spawn(async move |cx| {
            let handle = handle.await.expect("create GPUI window");
            #[cfg(target_os = "macos")]
            if !smoke {
                cx.update(mac_menu::install);
            }
            if smoke {
                #[cfg(all(feature = "screenshots", windows))]
                if test_geometry {
                    display::placement::apply_hidden(handle, cx, test_bounds.unwrap());
                }
                #[cfg(not(all(feature = "screenshots", windows)))]
                let test_geometry = false;
                if !test_geometry {
                    handle
                        .update(cx, |_, w, _| w.resize(size(px(1220.), px(840.))))
                        .unwrap();
                }
                for _ in 0..50 {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(20))
                        .await;
                    if handle.update(cx, |_, w, _| viewport(w).x > 0.).unwrap() {
                        break;
                    }
                }
                if desktop {
                    desktop_bench::run(handle, cx).await;
                    cx.update(|cx| cx.quit());
                    return;
                }
                #[cfg(feature = "screenshots")]
                if std::env::args().any(|a| a == "--ink-check") {
                    ink_checks::run(handle, cx, true);
                    cx.update(|cx| cx.quit());
                    return;
                }
                #[cfg(feature = "screenshots")]
                if let Some(stage) = std::env::args()
                    .find_map(|s| s.strip_prefix("--library-check=").map(str::to_owned))
                {
                    let root = std::path::PathBuf::from(
                        std::env::var_os("VIDERON_LIBRARY_FIXTURE").unwrap(),
                    );
                    assert!(
                        root.file_name()
                            .unwrap()
                            .to_string_lossy()
                            .starts_with("vd-library-test-")
                    );
                    if stage == "password-device" {
                        assert_eq!(
                            std::fs::read(root.join("library.json")).unwrap(),
                            include_bytes!("../fixtures/protected/library.json")
                        );
                        cx.update(|cx| session::set_test_profile(&root, cx));
                    }
                    handle
                        .update(cx, |v, _, cx| v.start_library(Some(root), cx))
                        .unwrap();
                    library_checks::run(handle, cx, &stage).await;
                    cx.update(|cx| cx.quit());
                    return;
                }
                #[cfg(feature = "screenshots")]
                if let Some(stage) = std::env::args()
                    .find_map(|s| s.strip_prefix("--recovery-check=").map(str::to_owned))
                {
                    session_checks::recovery_stage(handle, cx, &stage).await;
                    cx.update(|cx| cx.quit());
                    return;
                }
                #[cfg(feature = "screenshots")]
                if let Some(stage) = std::env::args()
                    .find_map(|s| s.strip_prefix("--device-check=").map(str::to_owned))
                {
                    session_checks::device_stage(handle, cx, &stage).await;
                    cx.update(|cx| cx.quit());
                    return;
                }
                if measure {
                    checks::measure(handle, cx).await;
                    cx.update(|cx| cx.quit());
                    return;
                }
                if !std::env::args().any(|a| a == "--sessions-only") {
                    cx.update(|cx| checks::check(handle, cx));
                    checks::journal(handle, cx).await;
                }
                session_checks::sessions(handle, cx).await;
                #[cfg(feature = "screenshots")]
                if !std::env::args().any(|a| a == "--sessions-only") {
                    ink_checks::run(handle, cx, false);
                }
                cx.update(|cx| cx.quit());
            } else {
                let _ = handle.update(cx, |v, _, cx| {
                    #[cfg(windows)]
                    { v.library.startup.note = note; }
                    v.start_library(None, cx)
                });
                #[cfg(windows)]
                if let Some(owner) = instance {
                    owner.listen(handle, cx).await;
                }
                #[cfg(not(windows))]
                cx.update(|cx| cx.activate(true));
            }
        })
        .detach();
    })
}
