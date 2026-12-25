//! Routes are a workspace-level sequence of note ids. Cache the projection
//! only while a route is visible. Camera frames never scan all note bodies.
use super::*;
use crate::ink_text::CaptionInput;
use std::{collections::HashMap, time::Duration};
use videron_map::{
    Camera,
    reading_fragments::{self, Fragment},
    routes::{Route, Stop},
};

mod panel;
mod path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Cmd {
    List,
    New,
    Edit(usize),
    Save,
    Remove(usize),
    Delete(usize),
    CancelDelete,
    Change(usize, i32),
    Details,
    Choose(usize),
    Fragment(Option<usize>),
    Play(usize),
    Step(i32),
    First,
    Last,
    Exit,
    Folder(usize),
    Pick(usize, usize),
    Back,
}

#[derive(Default)]
pub(super) struct Routes {
    mode: Mode,
    choices: shell::KeyboardMenu<Cmd>,
    from_view: bool,
    catalog: Vec<Route>,
    revision: (u64, u64),
    places: HashMap<String, Place>,
    error: Option<&'static str>,
}

#[derive(Default)]
enum Mode {
    #[default]
    Off,
    List(Option<usize>),
    Edit(Draft),
    Play(Player),
    Return(Return, Flight),
}

struct Draft {
    route: Route,
    name: Entity<CaptionInput>,
    selected: usize,
    last_pick: Option<Instant>,
    details: bool,
    picker: Option<Picker>,
    labels: std::cell::RefCell<HashMap<usize, SharedString>>,
}

enum Picker {
    Fragments(usize, Vec<Fragment>),
    Folder(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Place {
    page: usize,
    node: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Visit {
    raw: usize,
    place: Place,
    // A folded folder is represented by its first visible ancestor.
    marker: Option<usize>,
}
struct Player {
    route: usize,
    stops: Vec<Visit>,
    current: usize,
    origin: Return,
    flight: Option<Flight>,
}
#[derive(Clone, Copy)]
struct Return {
    camera: Camera,
    page: usize,
    floating: bool,
}

// Keep only identities and the pre-playback view across a file reload.
// Neither catalog offsets nor Visit projections survive a peer's edits.
pub(super) struct Playback {
    current: Option<(String, usize)>,
    folder: String,
    origin: Return,
}

struct Flight {
    start: Instant,
    from: Camera,
    to: Camera,
}
impl Flight {
    fn new(from: Camera, to: Camera) -> Self {
        Self {
            start: Instant::now(),
            from,
            to,
        }
    }
    fn sample(&self, now: Instant, reduced: bool) -> (Camera, bool) {
        let t = now.saturating_duration_since(self.start).as_secs_f32() / 0.32;
        if reduced || t >= 1. || self.from == self.to {
            return (self.to, true);
        }
        let s = t * t * (3. - 2. * t);
        let zoom = self.from.zoom * (self.to.zoom / self.from.zoom).powf(s);
        (
            Camera {
                center: self.from.center * (1. - s) + self.to.center * s,
                zoom,
            },
            false,
        )
    }
}

fn closest(stops: &[Visit], raw: usize) -> Option<usize> {
    (!stops.is_empty()).then(|| stops.partition_point(|v| v.raw < raw).min(stops.len() - 1))
}

impl Routes {
    pub(super) fn open(&self) -> bool {
        !matches!(self.mode, Mode::Off)
    }
    pub(super) fn playing(&self) -> bool {
        matches!(self.mode, Mode::Play(..) | Mode::Return(..))
    }
    pub(super) fn flying(&self) -> bool {
        matches!(
            &self.mode,
            Mode::Return(..)
                | Mode::Play(Player {
                    flight: Some(_),
                    ..
                })
        )
    }
    pub(super) fn pending_exit(&mut self, cx: &App) -> bool {
        let Mode::Edit(d) = &self.mode else {
            return false;
        };
        let saved = self.catalog.iter().find(|r| r.id == d.route.id);
        let name = d.name.read(cx).as_str();
        let changed = saved.map_or_else(
            || !name.trim().is_empty() || !d.route.stops.is_empty(),
            |r| r.name != name || r.stops != d.route.stops,
        );
        if changed {
            self.error = Some("Сохраните маршрут или нажмите «Отмена» перед выходом.");
        }
        changed
    }

    pub(super) fn editing(&self) -> bool {
        matches!(self.mode, Mode::Edit(_))
    }
    fn refresh(
        &mut self,
        maps: &[FolderMap],
        directory: &videron_map::directory::Directory,
        store: &videron_map::storage::Store,
        revision: u64,
    ) {
        self.revision = (revision, store.routes_revision());
        self.catalog = store.routes();
        self.places.clear();
        for (page, map) in maps
            .iter()
            .enumerate()
            .filter(|(i, _)| directory.contains(*i))
        {
            for (node, n) in map.scene.nodes.iter().enumerate() {
                self.places.insert(
                    n.id.clone(),
                    Place {
                        page: page + FOLDERS,
                        node,
                    },
                );
            }
        }
    }
    fn count(&self, route: &Route, maps: &[FolderMap]) -> usize {
        route
            .stops
            .iter()
            .filter(|s| self.place(s, maps).is_some())
            .count()
    }
    fn place(&self, stop: &Stop, maps: &[FolderMap]) -> Option<Place> {
        let &p = self.places.get(&stop.note_id)?;
        let n = maps.get(p.page)?.scene.nodes.get(p.node)?;
        (!n.locked && n.id == stop.note_id).then_some(p)
    }
    fn project(&self, route: &Route, v: &MapView) -> Vec<Visit> {
        let markers: HashMap<_, _> = v.maps[v.idx]
            .markers
            .iter()
            .enumerate()
            .map(|(i, m)| (m.target, i))
            .collect();
        route
            .stops
            .iter()
            .enumerate()
            .filter_map(|(raw, s)| {
                let place = self.place(s, &v.maps)?;
                if v.io.store.as_ref()?.public_note(&s.note_id).is_none() {
                    return None;
                }
                let marker = if place.page == v.idx {
                    None
                } else {
                    let child = v
                        .explorer
                        .index
                        .ancestors(place.page - FOLDERS)
                        .find_map(|p| markers.get(&p).copied());
                    Some(child?)
                };
                Some(Visit { raw, place, marker })
            })
            .collect()
    }
    #[cfg(feature = "screenshots")]
    pub(super) fn status(&self) -> (&'static str, usize, usize) {
        match &self.mode {
            Mode::Off => ("off", 0, 0),
            Mode::List(_) => ("list", 0, self.catalog.len()),
            Mode::Edit(d) => ("edit", d.selected, d.route.stops.len()),
            Mode::Play(pl) => ("play", pl.stops[pl.current].raw, pl.stops.len()),
            Mode::Return(..) => ("return", 0, 0),
        }
    }
    pub(super) fn input(&self) -> Option<Entity<CaptionInput>> {
        if let Mode::Edit(d) = &self.mode {
            Some(d.name.clone())
        } else {
            None
        }
    }

    #[cfg(feature = "screenshots")]
    pub(super) fn selected_command(&self) -> Option<Cmd> {
        self.choices.current()
    }
}

impl Visit {
    fn location(self, map: &FolderMap) -> (usize, Pos, f32) {
        if let Some(i) = self.marker {
            let m = &map.markers[i];
            let radius = navigation::compact_tile(map.scene.camera, Pos::default(), m.pos)
                .map_or(35., |(_, side)| side * 0.5);
            (map.scene.nodes.len() + i, m.pos, radius)
        } else {
            let n = &map.scene.nodes[self.place.node];
            (
                self.place.node,
                n.pos,
                map.scene.radius(n) * map.scene.camera.zoom,
            )
        }
    }
}

impl MapView {
    pub(super) fn open_route_menu(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.route_cmd(Cmd::List, w, cx);
        if matches!(self.explorer.routes.mode, Mode::List(None)) {
            self.explorer.routes.from_view = true;
            self.explorer.routes.choices.focus(None);
        }
    }

    fn load_routes(&mut self) {
        if let Some(store) = &self.io.store {
            self.explorer.routes.refresh(
                &self.maps[FOLDERS..],
                &self.explorer.index,
                store,
                self.board.revision(),
            );
        }
    }
    fn route_list(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.tools = None;
        self.connect = None;
        self.hand = false;
        self.space = false;
        self.cancel_drag();
        self.drawing.close();
        self.stage_popup = None;
        self.links_panel = false;
        self.clear_selection();
        self.scene_mut().finish_layout();
        self.scene_mut().select_all(false);
        self.maps[self.idx].selected_ink.clear();
        self.selected_grid = None;
        self.explorer.reading.reset();
        self.explorer.routes = Routes::default();
        self.load_routes();
        self.explorer.routes.mode = Mode::List(None);
        self.focus.focus(w, cx);
    }
    fn edit_route(&mut self, route: Route, w: &mut Window, cx: &mut Context<Self>) {
        let dark = self.dark(w);
        let name = cx.new(|cx| {
            let mut field = CaptionInput::single_line(route.name.clone(), cx).compact(248.);
            field.dark = dark;
            field
        });
        name.update(cx, |field, cx| field.focus_and_select(w, cx));
        let len = route.stops.len();
        self.explorer.routes.mode = Mode::Edit(Draft {
            route,
            name,
            selected: len.saturating_sub(1),
            last_pick: None,
            details: len > 0,
            picker: None,
            labels: Default::default(),
        });
    }
    pub(super) fn route_cmd(&mut self, cmd: Cmd, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_connect()
            || session::pending(cx)
            || self.preview.is_some()
            || self.listing()
            || self.show_tiles()
        {
            return;
        }
        let state = &mut self.explorer.routes;
        state.error = None;
        self.focus.focus(w, cx);
        cx.notify();
        match cmd {
            Cmd::List => self.route_list(w, cx),
            Cmd::New if matches!(state.mode, Mode::List(_)) => {
                match self.io.store.as_ref().unwrap().new_route() {
                    Ok(route) => self.edit_route(route, w, cx),
                    Err(e) => state.error = Some(e),
                }
            }
            Cmd::Edit(i) if matches!(state.mode, Mode::List(_)) => {
                if let Some(route) = state.catalog.get(i).cloned() {
                    self.edit_route(route, w, cx)
                }
            }
            Cmd::Save | Cmd::Delete(_) => {
                let store = self.io.store.as_mut().unwrap();
                if state.revision.1 != store.routes_revision() {
                    state.error = Some("Маршруты изменились. Откройте список заново");
                    return;
                }
                let result = match (&mut state.mode, cmd) {
                    (Mode::Edit(d), Cmd::Save) if !d.route.stops.is_empty() => {
                        d.route.name = d.name.read(cx).value();
                        if d.route.name.trim().is_empty() {
                            // Match the store's numbering, including existing
                            // routes whose titles the user cleared.
                            let slot = state
                                .catalog
                                .iter()
                                .position(|r| r.id == d.route.id)
                                .unwrap_or(state.catalog.len())
                                + 1;
                            d.route.name =
                                crate::tr_format("Маршрут {slot}", &[("slot", &slot.to_string())]);
                        }
                        store.save_route(&d.route)
                    }
                    (Mode::List(Some(confirm)), Cmd::Delete(i))
                        if *confirm == i && i < state.catalog.len() =>
                    {
                        store.delete_route(&state.catalog[i].id)
                    }
                    _ => return,
                };
                match result {
                    Ok(()) => {
                        self.route_list(w, cx);
                        self.schedule_save(cx)
                    }
                    Err(e) => state.error = Some(e),
                }
            }
            Cmd::Remove(i) if matches!(state.mode, Mode::List(_)) => {
                state.choices.focus(Some(Cmd::CancelDelete));
                state.mode = Mode::List(Some(i))
            }
            Cmd::CancelDelete if matches!(state.mode, Mode::List(_)) => {
                if let Mode::List(Some(i)) = state.mode {
                    state.choices.focus(Some(Cmd::Remove(i)));
                }
                state.mode = Mode::List(None)
            }
            Cmd::Play(i) if matches!(state.mode, Mode::List(_)) => {
                self.flush_cameras(cx);
                self.start_route(i)
            }
            Cmd::Step(_) | Cmd::First | Cmd::Last => {
                let Mode::Play(pl) = &state.mode else { return };
                let index = match cmd {
                    Cmd::First => 0,
                    Cmd::Last => pl.stops.len() - 1,
                    Cmd::Step(delta) => pl.current.saturating_add_signed(delta as isize),
                    _ => return,
                };
                if index < pl.stops.len() && index != pl.current {
                    self.visit_stop(index)
                }
            }
            Cmd::Exit => self.exit_route(),
            _ => {
                let Mode::Edit(d) = &mut state.mode else {
                    return;
                };
                let len = d.route.stops.len();
                match cmd {
                    Cmd::Details => {
                        d.picker = None;
                        d.details = !d.details
                    }
                    Cmd::Change(i, delta) if i < len => {
                        let next = i.saturating_add_signed(delta as isize);
                        if next >= len {
                            return;
                        }
                        if delta == 0 {
                            d.route.stops.remove(i);
                            d.selected = i.min(len.saturating_sub(2));
                        } else {
                            d.route.stops.swap(i, next);
                            d.selected = next;
                        }
                        d.last_pick = None;
                        d.labels.get_mut().clear();
                        d.picker = None;
                    }
                    Cmd::Choose(i) if i < len => {
                        if let Some(n) = self
                            .io
                            .store
                            .as_ref()
                            .and_then(|s| s.public_note(&d.route.stops[i].note_id))
                        {
                            let fragments = reading_fragments::fragments(n);
                            d.picker = Some(Picker::Fragments(i, fragments));
                        }
                    }
                    Cmd::Fragment(index) => {
                        if let Some(Picker::Fragments(i, f)) = &d.picker {
                            if let Some(stop) = d.route.stops.get_mut(*i) {
                                stop.fragment =
                                    index.and_then(|idx| f.get(idx)).map(|f| f.key.clone());
                                d.selected = *i;
                                d.labels.get_mut().remove(i);
                            }
                            d.picker = None;
                        }
                    }
                    Cmd::Folder(page) => d.picker = Some(Picker::Folder(page)),
                    Cmd::Back => d.picker = None,
                    Cmd::Pick(page, node) => {
                        let Some(n) = self.maps.get(page).and_then(|m| m.scene.nodes.get(node))
                        else {
                            return;
                        };
                        if n.locked || self.io.store.as_ref().unwrap().public_note(&n.id).is_none()
                        {
                            state.error = Some("Выберите незашифрованную заметку");
                            return;
                        }
                        if d.route.stops.last().is_some_and(|s| s.note_id == n.id)
                            && d.last_pick
                                .is_some_and(|t| t.elapsed() < Duration::from_millis(450))
                        {
                            return;
                        }
                        d.last_pick = Some(Instant::now());
                        d.route.stops.push(Stop {
                            note_id: n.id.clone(),
                            fragment: None,
                        });
                        d.selected = len;
                        d.picker = None;
                    }
                    _ => {}
                }
            }
        }
    }

    fn start_route(&mut self, route: usize) {
        let Some(item) = self.explorer.routes.catalog.get(route) else {
            return;
        };
        let page = self.idx;
        let floating = self.explorer.pane.open;
        let mut stops = self.explorer.routes.project(item, self);
        if self.idx != FOLDERS && stops.len() < self.explorer.routes.count(item, &self.maps) {
            // Show a route crossing siblings on their shared root map.
            let state = std::mem::take(&mut self.explorer.routes);
            self.navigate(FOLDERS, None);
            self.explorer.routes = state;
            stops = self
                .explorer
                .routes
                .project(&self.explorer.routes.catalog[route], self);
        }
        if stops.is_empty() {
            self.explorer.routes.error = Some("Нет доступных остановок");
            return;
        }
        let origin = Return {
            camera: self.scene().camera,
            page,
            floating,
        };
        self.explorer.routes.mode = Mode::Play(Player {
            route,
            stops,
            current: 0,
            origin,
            flight: None,
        });
        self.visit_stop(0);
    }
    fn visit_stop(&mut self, index: usize) {
        let map = &self.maps[self.idx];
        let Mode::Play(pl) = &mut self.explorer.routes.mode else {
            return;
        };
        let Some(stop) = pl.stops.get(index) else {
            return;
        };
        let (_, center, _) = stop.location(map);
        let from = map.scene.camera;
        let to = Camera {
            center,
            zoom: pl.origin.camera.zoom.clamp(1.35, 2.25),
        };
        pl.current = index;
        pl.flight = Some(Flight::new(from, to));
        self.explorer.reading.reset();
        self.explorer.routes.error = None;
    }

    #[cfg(feature = "screenshots")]
    pub(super) fn check_route_midpoint(&mut self) {
        let Mode::Play(pl) = &self.explorer.routes.mode else {
            panic!("no active route")
        };
        let f = pl.flight.as_ref().unwrap();
        let mid = f
            .sample(f.start + std::time::Duration::from_millis(160), false)
            .0;
        assert_ne!(mid, f.from);
        assert_ne!(mid, f.to);
        self.scene_mut().camera = mid;
    }

    fn exit_route(&mut self) {
        let state = std::mem::take(&mut self.explorer.routes);
        self.explorer.reading.reset();
        if let Mode::Play(pl) = state.mode {
            let from = self.scene().camera;
            self.explorer.routes.mode =
                Mode::Return(pl.origin, Flight::new(from, pl.origin.camera));
        } else if let Mode::Return(origin, _) = state.mode {
            self.restore_route_origin(origin);
        }
    }
    fn restore_route_origin(&mut self, origin: Return) {
        self.scene_mut().camera = origin.camera;
        if origin.page != self.idx && self.explorer.index.contains(origin.page - FOLDERS) {
            self.navigate_in(origin.page, None, origin.floating);
        }
    }
    pub(super) fn clear_routes(&mut self) {
        if !self.explorer.routes.open() {
            return;
        }
        let state = std::mem::take(&mut self.explorer.routes);
        self.explorer.reading.reset();
        match state.mode {
            Mode::Play(p) => self.scene_mut().camera = p.origin.camera,
            Mode::Return(origin, _) => self.scene_mut().camera = origin.camera,
            _ => {}
        }
    }

    pub(super) fn route_playback(&self) -> Option<Playback> {
        let state = &self.explorer.routes;
        let (current, origin) = match &state.mode {
            Mode::Play(pl) => (
                Some((
                    state.catalog.get(pl.route)?.id.clone(),
                    pl.stops.get(pl.current)?.raw,
                )),
                pl.origin,
            ),
            Mode::Return(origin, _) => (None, *origin),
            _ => return None,
        };
        Some(Playback {
            current,
            folder: self.maps.get(origin.page)?.id.clone(),
            origin,
        })
    }

    pub(super) fn restore_playback(&mut self, saved: Playback) {
        let mut origin = saved.origin;
        origin.page = self
            .maps
            .iter()
            .enumerate()
            .skip(FOLDERS)
            .find_map(|(i, m)| (m.id == saved.folder).then_some(i))
            .unwrap_or(FOLDERS);
        self.load_routes();
        let state = &self.explorer.routes;
        if let Some((id, raw)) = saved.current
            && let Some(route) = state.catalog.iter().position(|r| r.id == id)
        {
            let stops = state.project(&state.catalog[route], self);
            if let Some(current) = closest(&stops, raw) {
                self.explorer.routes.mode = Mode::Play(Player {
                    route,
                    stops,
                    current,
                    origin,
                    flight: None,
                });
                self.visit_stop(current);
                return;
            }
        }
        self.explorer.reading.reset();
        self.explorer.routes.mode =
            Mode::Return(origin, Flight::new(self.scene().camera, origin.camera));
    }

    fn refresh_routes(&mut self) {
        let Some(store) = &self.io.store else { return };
        let state = &self.explorer.routes;
        let rev = (self.board.revision(), store.routes_revision());
        if state.revision == rev {
            return;
        }
        if let Mode::Edit(_) = &state.mode
            && state.revision.1 != rev.1
        {
            // A stale editor must not overwrite a newer route record.
            self.explorer.routes.error = Some("Маршруты изменились. Откройте список заново");
            return;
        }
        if let Some(previous) = self.route_playback() {
            self.restore_playback(previous);
            return;
        }
        self.load_routes();
        if let Mode::Edit(d) = &mut self.explorer.routes.mode {
            d.labels.get_mut().clear();
            d.picker = None;
        }
        if matches!(self.explorer.routes.mode, Mode::List(_)) {
            self.explorer.routes.choices.focus(None);
            self.explorer.routes.mode = Mode::List(None)
        }
    }
    pub(super) fn sync_routes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.explorer.routes.open() {
            return;
        }
        // The short write barrier blocks commands but must not end playback
        // before the replacement projection (or a failed commit) is known.
        if self.io.shared.busy && self.access.writing && self.explorer.routes.playing() {
            return;
        }
        if !self.can_connect()
            || self.listing()
            || self.show_tiles()
            || self.preview.is_some()
            || self.access.menu
            || self.search.open
            || self.tasks.open
            || self.archive.open
        {
            self.clear_routes();
            return;
        }
        self.refresh_routes();
        let dark = self.dark(w);
        let reduced = self.reduced_motion(cx);
        let mode = &mut self.explorer.routes.mode;
        let (camera, done) = match mode {
            Mode::Return(_, f) => f.sample(Instant::now(), reduced),
            Mode::Play(pl) => {
                let Some(f) = &pl.flight else { return };
                f.sample(Instant::now(), reduced)
            }
            Mode::Edit(d) => {
                if d.name.read(cx).dark != dark {
                    d.name.update(cx, |field, cx| {
                        field.dark = dark;
                        cx.notify()
                    });
                }
                return;
            }
            _ => return,
        };
        self.maps[self.idx].scene.camera = camera;
        if done {
            match mode {
                Mode::Play(pl) => pl.flight = None,
                Mode::Return(origin, _) => {
                    let origin = *origin;
                    *mode = Mode::Off;
                    self.restore_route_origin(origin);
                    cx.notify()
                }
                _ => {}
            }
        } else {
            w.request_animation_frame()
        }
    }

    pub(super) fn route_path(&self, view: Pos, pal: Palette) -> Option<AnyElement> {
        let state = &self.explorer.routes;
        let draft;
        let (stops, active, playing) = match &state.mode {
            Mode::Play(pl) => (&pl.stops, pl.current + 1, true),
            Mode::Edit(d) => {
                draft = state.project(&d.route, self);
                (&draft, d.selected + 1, false)
            }
            _ => return None,
        };
        let map = &self.maps[self.idx];
        let points = stops
            .iter()
            .enumerate()
            .map(|(i, visit)| {
                let (id, world, r) = visit.location(map);
                (
                    id,
                    map.scene.camera.screen(world),
                    r,
                    if playing { i + 1 } else { visit.raw + 1 },
                )
            })
            .collect();
        Some(path::overlay(points, Some(active), view, pal))
    }
    // Return the note's actual page, even for an anchor on a folded folder.
    pub(super) fn route_target(&self) -> Option<(usize, usize, Pos, f32, Option<&str>)> {
        let state = &self.explorer.routes;
        let Mode::Play(pl) = &state.mode else {
            return None;
        };
        if pl.flight.is_some() {
            return None;
        }
        let visit = pl.stops[pl.current];
        let stop = &state.catalog[pl.route].stops[visit.raw];
        if state.place(stop, &self.maps) != Some(visit.place) {
            return None;
        }
        let map = &self.maps[self.idx];
        let (_, at, r) = visit.location(map);
        Some((
            visit.place.page,
            visit.place.node,
            map.scene.camera.screen(at),
            r,
            stop.fragment.as_deref(),
        ))
    }
    pub(super) fn route_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        let state = &mut self.explorer.routes;
        if !state.open() {
            return false;
        }
        if let Mode::List(confirm) = state.mode {
            let key = k.key.as_str();
            if k.modifiers.alt || shortcuts::command(k) {
                return true;
            }
            if state.choices.navigate(k) {
                cx.notify();
            } else if !e.is_held {
                match key {
                    "escape" | "left" if confirm.is_some() => {
                        self.route_cmd(Cmd::CancelDelete, w, cx)
                    }
                    "escape" | "left" => {
                        let parent = state.from_view;
                        self.route_cmd(Cmd::Exit, w, cx);
                        if parent {
                            self.tools = Some(library_tools::ToolsMenu::View);
                            self.tool_cursor = Some(self.view_items().count());
                        }
                    }
                    "enter" | "space" if let Some(cmd) = state.choices.current() => {
                        self.route_cmd(cmd, w, cx);
                    }
                    _ => {}
                }
            }
            return true;
        }
        if let Some(input) = state.input()
            && input.focus_handle(cx).is_focused(w)
        {
            if matches!(k.key.as_str(), "escape" | "enter") {
                self.focus.focus(w, cx);
                cx.notify();
                return true;
            }
            // Printable keys must still reach the IME.
            return false;
        }
        if k.modifiers.alt || k.modifiers.control || k.modifiers.platform {
            return false;
        }
        let cmd = match k.key.as_str() {
            "escape" => match &state.mode {
                Mode::Edit(d) if d.picker.is_some() => Cmd::Back,
                _ => Cmd::Exit,
            },
            "left" if state.playing() => Cmd::Step(-1),
            "right" if state.playing() => Cmd::Step(1),
            "home" if state.playing() => Cmd::First,
            "end" if state.playing() => Cmd::Last,
            "delete" | "backspace" if state.editing() || state.playing() => return true,
            _ => return false,
        };
        self.route_cmd(cmd, w, cx);
        true
    }
    pub(super) fn route_down(
        &mut self,
        at: Pos,
        label: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.explorer.routes.mode {
            Mode::Off => return false,
            Mode::List(_) => self.route_cmd(Cmd::Exit, w, cx),
            Mode::Edit(_) => {
                if let Some(node) = label.or_else(|| self.scene().hit(at)) {
                    self.route_cmd(Cmd::Pick(self.idx, node), w, cx);
                } else if let Some(page) =
                    crate::workspace::marker_at(&self.maps[self.idx], at, None)
                {
                    self.route_cmd(Cmd::Folder(FOLDERS + page), w, cx);
                } else {
                    self.scene_mut().press_on(at, true, false, None);
                    cx.notify()
                }
            }
            Mode::Play(_) | Mode::Return(..) => {}
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::{Camera, Duration, Flight, Place, Visit, closest, p};
    #[test]
    fn deleted_current_stop_advances_or_uses_last() {
        let locations = [1, 4, 6].map(|raw| Visit {
            raw,
            place: Place { page: 2, node: raw },
            marker: None,
        });
        for (raw, expected) in [(0, 0), (1, 0), (3, 1), (4, 1), (5, 2), (7, 2)] {
            assert_eq!(closest(&locations, raw), Some(expected));
        }
        assert!(closest(&[], 9).is_none());
    }
    #[test]
    fn protected_titles_pause_during_both_camera_flights() {
        use super::{Mode, Player, Return, Routes};
        let origin = Return {
            camera: Camera::default(),
            page: 0,
            floating: false,
        };
        let destination = Camera {
            center: p(80., 30.),
            zoom: 1.,
        };
        let mut routes = Routes::default();
        assert!(!routes.flying());
        routes.mode = Mode::Play(Player {
            route: 0,
            stops: Vec::new(),
            current: 0,
            origin,
            flight: Some(Flight::new(origin.camera, destination)),
        });
        assert!(routes.flying());
        if let Mode::Play(player) = &mut routes.mode {
            player.flight = None;
        }
        assert!(routes.playing() && !routes.flying());
        routes.mode = Mode::Return(origin, Flight::new(destination, origin.camera));
        assert!(routes.flying());
    }
    #[test]
    fn camera_arrives_exactly_even_with_skipped_frames() {
        let a = Camera {
            center: p(25., -120.),
            zoom: 0.06,
        };
        let b = Camera {
            center: p(46., 70.),
            zoom: 2.,
        };
        let flight = Flight::new(a, b);
        assert_eq!(flight.sample(flight.start, true), (b, true));
        assert_eq!(flight.sample(flight.start, false), (a, false));
        let mid = flight
            .sample(flight.start + Duration::from_millis(160), false)
            .0;
        assert!(mid.zoom > a.zoom && mid.zoom < b.zoom);
        assert_eq!(
            flight.sample(flight.start + Duration::from_secs(2), false),
            (b, true)
        );
    }
}
