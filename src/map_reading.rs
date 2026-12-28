//! Read one public passage near the pointer, without opening an editor.
//! The explorer owns all transient state so a project change drops it.
use super::*;
use serde_json::{Value, json};
use std::time::Duration;
use videron_map::{
    Camera, Shape,
    reading_fragments::{self as excerpts, Fragment, TablePreview},
    storage::Store,
};

mod card;
pub(super) use card::{Button, glyph};
const ENTER: f32 = 1.75;
const EXIT: f32 = 1.62;
const CROSSING: Duration = Duration::from_millis(150);

// On the way back out the card should fade before it leaves the scene.
fn zoom_opacity(zoom: f32) -> f32 {
    let t = ((zoom - EXIT) / (ENTER - EXIT)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Clone, Copy, Debug)]
struct Anchor {
    index: usize,
    at: Pos,
    r: f32,
    shape: Shape,
    quick: bool,
}

impl Anchor {
    fn hits(self, point: Pos) -> bool {
        let d = point - self.at;
        let pad = if self.quick { 0. } else { 4. };
        d.norm2() <= (self.r + pad).powi(2) && self.shape.hit(d, self.r, pad)
    }
}

/// Keep the current note within a smaller radius, but let a direct hit
/// override the camera centre. Never activate a quick note from proximity.
fn candidate(visible: &[Anchor], pointer: Option<Pos>, previous: Option<usize>) -> Option<Anchor> {
    let mut direct = None;
    let mut nearest = None;
    let mut keep = None;
    let mut distance = 40.;
    let mut best = f32::INFINITY;
    for &a in visible {
        let mut d2 = a.at.norm2();
        if let Some(point) = pointer {
            let from = (point - a.at).norm2();
            if from < best && a.hits(point) {
                direct = Some(a);
                best = from;
            }
            d2 = d2.min(from);
        }
        if a.quick || d2 >= (a.r + 40.).powi(2) {
            continue;
        }
        let gap = (d2.sqrt() - a.r).max(0.);
        if previous == Some(a.index) && gap < 34. {
            keep = Some(a);
        }
        if gap < distance {
            distance = gap;
            nearest = Some(a);
        }
    }
    direct.or(keep).or(nearest)
}

#[derive(Default)]
pub(super) struct Reading {
    geometry: Option<(usize, u64, Camera, Pos)>,
    visible: Vec<Anchor>,
    armed: bool,
    last: Option<Pos>,
    pointer: Option<Pos>,
    // Dismissed node and whether the pointer has since left it.
    blocked: Option<(usize, bool)>,
    card: Option<Card>,
    empty: Option<usize>,
}

#[derive(Default)]
struct Content {
    table: Option<TablePreview>,
    picture: Option<Entity<Option<tile_preview::Cover>>>,
    text: SharedString,
    height: f32,
}

// Keep only the presence of the series here. Values are read from the
// current projection on every draw so edits and locks take effect at once.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct Extras {
    series: bool,
    progress: bool,
    status: Option<&'static str>,
}

impl Extras {
    fn for_note(metrics: &map_metrics_ui::Metrics, id: &str) -> Self {
        Self {
            series: metrics.note_metric(id).is_some(),
            status: metrics.task_status(id),
            progress: metrics.task_mark(id).progress.is_some(),
        }
    }
}

struct Card {
    anchor: Anchor,
    id: String,
    items: Vec<Fragment>,
    index: usize,
    pinned: bool,
    content: Content,
    extras: Extras,
    origin: Pos,
    size: Pos,
    opened: Option<Instant>,
    // Dropping the card or returning to it cancels the grace-period timer.
    leave: Option<(Instant, Task<()>)>,
    opacity: f32,
}
impl Card {
    fn entry_opacity(&mut self, now: Instant, reduced: bool) -> f32 {
        let Some(opened) = self.opened else {
            return 1.;
        };
        let t = now.saturating_duration_since(opened).as_secs_f32() / 0.16;
        if reduced || t >= 1. {
            // Re-enabling animation must not replay a card already on screen.
            self.opened = None;
            return 1.;
        }
        1. - (1. - t).powi(3)
    }
    fn contains(&self, local: Pos) -> bool {
        let d = local - self.origin;
        d.x >= 0. && d.y >= 0. && d.x <= self.size.x && d.y <= self.size.y
    }
    fn new(
        anchor: Anchor,
        id: &str,
        note: &Value,
        now: Instant,
        route: bool,
        extras: Extras,
    ) -> Option<Self> {
        let mut items = excerpts::fragments(note);
        let summary = extras != Extras::default();
        if (route || summary) && items.is_empty() {
            items.push(Fragment {
                key: String::new(),
                path: String::new(),
                kind: if summary { "summary" } else { "text" },
                text: crate::tr_owned("Нет доступного фрагмента"),
                task: None,
                heading: false,
            });
        }
        if items.is_empty() {
            return None;
        }
        let index = excerpts::preferred(&items, note.get("mapExcerpt"));
        Some(Self {
            anchor,
            id: id.into(),
            items,
            index,
            pinned: false,
            content: Content::default(),
            extras,
            origin: Pos::default(),
            size: Pos::default(),
            opened: Some(now),
            leave: None,
            opacity: 0.,
        })
    }
    fn prepare(&mut self, note: &Value, width: f32, w: &Window, cx: &mut Context<MapView>) {
        let f = &self.items[self.index];
        self.pinned = excerpts::pinned(&self.items, self.index, note.get("mapExcerpt"));
        let mut content = Content::default();
        match f.kind {
            "drawing" | "image" => {
                if let Some(source) = f.source(note) {
                    let record = if f.kind == "drawing" {
                        json!({"type":"canvas","board":source})
                    } else {
                        json!({"body":[source]})
                    };
                    content.picture = Some(tile_preview::load(None, Some(record), None, cx));
                }
            }
            "table" => content.table = f.table(note),
            _ => content.text = f.text.clone().into(),
        }
        self.content = content;
        self.measure(width, w);
    }
    fn position(&mut self, size: Pos, bottom_inset: f32) {
        let half = size * 0.5;
        let right = self.anchor.at.x + self.anchor.r + 10.;
        let left = self.anchor.at.x - self.anchor.r - 10. - self.size.x;
        let x = if right + self.size.x <= half.x - 12.
            || self.anchor.at.x <= 0. && left < 12. - half.x
        {
            right
        } else {
            left
        };
        // Keep the footer under the pointer while paging through differently
        // sized fragments. Reserve the toolbar and bottom controls.
        let top = (half.y * 0.24).min(63.) - half.y;
        let bottom = (half.y - bottom_inset).max(top + self.size.y);
        let y = (self.anchor.at.y + 48.).min(bottom).max(top + self.size.y) - self.size.y;
        self.origin = p(
            x.min(half.x - self.size.x - 12.).max(12. - half.x).round(),
            y.round(),
        );
    }
}

impl Reading {
    pub(super) fn shows_metric(&self, id: &str) -> bool {
        self.card
            .as_ref()
            .is_some_and(|c| c.id == id && c.opacity > 0.)
    }

    #[cfg(feature = "screenshots")]
    pub(super) fn info(&self) -> Option<(usize, usize, usize, bool, f32, Pos, Pos)> {
        let c = self.card.as_ref()?;
        Some((
            c.anchor.index,
            c.index,
            c.items.len(),
            c.pinned,
            c.opacity,
            c.origin,
            c.size,
        ))
    }
    pub fn reset(&mut self) -> bool {
        let had = self.card.is_some();
        *self = Self {
            last: self.last,
            ..Default::default()
        };
        had
    }
    pub fn zoom(&mut self, point: Option<Pos>) {
        self.pointer = point;
        self.armed = true;
        self.blocked = None;
    }

    fn project(&mut self, idx: usize, rev: u64, scene: &Scene, view: Pos, store: &Store) {
        let geometry = (idx, rev, scene.camera, view);
        if self.geometry == Some(geometry) {
            return;
        }
        self.geometry = Some(geometry);
        self.empty = None;
        self.visible.clear();
        // Reproject on camera/layout changes only. Pointer motion scans
        // screen-space candidates, not thousands of offscreen notes.
        self.visible
            .extend(scene.visible(view).filter_map(|(index, at, r)| {
                let node = &scene.nodes[index];
                if node.locked || at.x.abs() > view.x * 0.5 + r || at.y.abs() > view.y * 0.5 + r {
                    return None;
                }
                let note = store.public_note(&node.id)?;
                Some(Anchor {
                    index,
                    at,
                    r,
                    shape: node.shape,
                    quick: note["type"] == "quick",
                })
            }));
    }
    fn target(&self) -> Option<Anchor> {
        let previous = self.card.as_ref();
        if let Some(c) = previous
            && self.pointer.is_some_and(|at| c.contains(at))
            && c.leave.is_none()
        {
            if let Some(a) = self.visible.iter().find(|a| a.index == c.anchor.index) {
                return Some(*a);
            }
        }
        candidate(
            &self.visible,
            self.pointer,
            previous.map(|c| c.anchor.index),
        )
    }
}

impl MapView {
    fn reading_available(&self) -> bool {
        (self.read_on_zoom || self.explorer.routes.playing())
            && self.can_connect()
            && !self.quick.showing()
            && !self.explorer.look.open()
            && self.preview.is_none()
            && !self.listing()
            && !self.show_tiles()
            && !self.archive.open
            && !self.access.menu
            && self.editors.current.is_none()
            && !self.search.open
            && !self.tasks.open
            && !self.drawing.open
            && self.draft.is_none()
            && !self.space
            && !self.hand
            && !self.scene().active()
            && !self.scene().settling()
            && self.tools.is_none()
            && self.connect.is_none()
            && !self.links_panel
            && self.grid_drag.is_none()
            && self.stage_popup.is_none()
            && !self.metrics.open()
            && self.assignment.is_none()
            && self.note_style.is_none()
            && self.explorer.naming.is_none()
            && self.explorer.press.is_none()
            && self.explorer.resizing.is_none()
            && self.explorer.pane.drag.is_none()
            && self.explorer.picker.is_none()
            && self.explorer.selection.is_empty()
    }

    pub(super) fn read_motion(
        &mut self,
        e: &MouseMoveEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.explorer.routes.open() || !self.read_on_zoom || self.idx < FOLDERS {
            return false;
        }
        let at = pos(e.position);
        let point = at - self.center(w);
        let half = self.extent(w) * 0.5;
        let zoom = self.scene().camera.zoom;
        if zoom >= ENTER && !self.explorer.reading.armed && !self.reading_available() {
            return false;
        }
        let state = &mut self.explorer.reading;
        if e.pressed_button.is_some()
            || pen_input::touch()
            || point.x.abs() >= half.x
            || point.y.abs() >= half.y
        {
            if state.reset() {
                cx.notify();
            }
            state.last = Some(at);
            return false;
        }
        let over = state.card.as_ref().is_some_and(|c| c.contains(point));
        if state.last.replace(at) == Some(at) || zoom <= EXIT {
            return over;
        }
        state.pointer = Some(point);
        if !state.armed && zoom < ENTER {
            return false;
        }
        if let Some((id, left)) = &mut state.blocked {
            // Moving around empty map space must not reopen a dismissed centre note.
            let Some(hit) = state.visible.iter().find(|a| a.hits(point)) else {
                *left = true;
                return false;
            };
            if *id == hit.index && !*left {
                return false;
            }
            state.blocked = None;
        }
        let previous = state.card.as_ref().map(|c| c.anchor.index).or(state.empty);
        let returned = over
            && state
                .card
                .as_mut()
                .is_some_and(|c| c.leave.take().is_some());
        let next = state.target().map(|a| a.index);
        if !state.armed
            || returned
            || previous != next
            || state.card.as_ref().is_some_and(|c| c.leave.is_some())
        {
            cx.notify();
        }
        state.armed = true;
        over
    }

    fn read_stop(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.explorer.reading.blocked.is_some() {
            return;
        }
        let Some((page, index, at, r, key)) = self.route_target() else {
            self.explorer.reading.reset();
            return;
        };
        let node = &self.maps[page].scene.nodes[index];
        let Some(note) = self.io.store.as_ref().and_then(|s| s.public_note(&node.id)) else {
            self.explorer.reading.reset();
            return;
        };
        let anchor = Anchor {
            index,
            at,
            r,
            shape: node.shape,
            quick: false,
        };
        let view = self.extent(w);
        let width = (view.x - 24.).clamp(140., 304.);
        let now = Instant::now();
        let extras = Extras::for_note(&self.metrics, &node.id);
        if self
            .explorer
            .reading
            .card
            .as_ref()
            .is_none_or(|c| c.id != node.id || c.extras != extras)
        {
            let Some(mut c) = Card::new(anchor, &node.id, note, now, true, extras) else {
                return;
            };
            if let Some(i) = key.and_then(|k| c.items.iter().position(|f| f.key == k)) {
                c.index = i;
            }
            c.prepare(note, width, w, cx);
            self.explorer.reading.card = Some(c);
        }
        let reduced = self.reduced_motion(cx);
        let c = self.explorer.reading.card.as_mut().unwrap();
        c.anchor = anchor;
        if c.size.x != width {
            c.measure(width, w);
        }
        c.position(view, 66.);
        c.opacity = c.entry_opacity(now, reduced);
        if c.opacity < 1. {
            w.request_animation_frame()
        }
    }
    pub(super) fn sync_reading(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.explorer.routes.open() {
            if self.explorer.routes.playing() {
                self.read_stop(w, cx)
            } else {
                self.explorer.reading.reset();
            }
            return;
        }
        let zoom = self.scene().camera.zoom;
        if !self.reading_available() || zoom <= EXIT {
            self.explorer.reading.reset();
            self.explorer.reading.last = Some(pos(w.mouse_position()));
            return;
        }
        let view = self.extent(w);
        let state = &mut self.explorer.reading;
        if !state.armed || state.blocked.is_some() || (state.card.is_none() && zoom < ENTER) {
            state.last.get_or_insert_with(|| pos(w.mouse_position()));
            return;
        }
        let reduced = self.reduced_motion(cx);
        let state = &mut self.explorer.reading;
        let store = self.io.store.as_ref().unwrap();
        let scene = &self.maps[self.idx].scene;
        state.project(self.idx, self.board.revision(), scene, view, store);
        let next = state.target();
        let now = Instant::now();
        if let Some(c) = state.card.as_mut()
            && next.is_none_or(|a| a.index != c.anchor.index)
        {
            // Leave enough time to cross the gap between a node and its card.
            let grace = if c.anchor.quick {
                CROSSING
            } else {
                Duration::from_millis(70)
            };
            let elapsed = c
                .leave
                .as_ref()
                .map_or(Duration::ZERO, |(at, _)| now.duration_since(*at));
            // Another note at the camera centre must not steal a quick
            // card while the pointer traverses the gap to its controls.
            let direct = next.is_some_and(|a| state.pointer.is_some_and(|pt| a.hits(pt)));
            if !direct && elapsed < grace && state.visible.iter().any(|a| a.index == c.anchor.index)
            {
                if c.leave.is_none() {
                    // A fully visible card only needs one wake-up at the end
                    // of the pointer crossing window, not a series of frames.
                    let deadline = now + grace;
                    c.leave = Some((
                        now,
                        cx.spawn(async move |view, cx| {
                            // A coarse OS timer can fire slightly early.
                            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                                cx.background_executor()
                                    .timer(left.max(Duration::from_millis(1)))
                                    .await;
                            }
                            let _ = view.update(cx, |_, cx| cx.notify());
                        }),
                    ));
                }
                let entrance = c.entry_opacity(now, reduced);
                c.opacity = zoom_opacity(zoom) * entrance;
                if entrance < 1. {
                    w.request_animation_frame();
                }
                return;
            }
            if !reduced
                && next.is_none()
                && elapsed >= grace
                && elapsed < grace + Duration::from_millis(95)
            {
                c.opacity = zoom_opacity(zoom)
                    * c.entry_opacity(now - (elapsed - grace), false)
                    * (1. - (elapsed - grace).as_secs_f32() / 0.095).clamp(0., 1.);
                w.request_animation_frame();
                return;
            }
            state.card = None;
        }
        let Some(anchor) = next else {
            state.empty = None;
            return;
        };
        let node = &scene.nodes[anchor.index];
        let Some(note) = store.public_note(&node.id) else {
            state.reset();
            return;
        };
        let width = (view.x - 24.).clamp(140., 304.);
        let extras = Extras::for_note(&self.metrics, &node.id);
        if state
            .card
            .as_ref()
            .is_none_or(|c| c.id != node.id || c.extras != extras)
        {
            if zoom < ENTER || (state.empty == Some(anchor.index) && extras == Extras::default()) {
                return;
            }
            let Some(mut c) = Card::new(anchor, &node.id, note, now, false, extras) else {
                state.card = None;
                state.empty = Some(anchor.index);
                return;
            };
            c.prepare(note, width, w, cx);
            state.card = Some(c);
            state.empty = None;
        }
        let card = state.card.as_mut().unwrap();
        card.leave = None;
        card.anchor = anchor;
        if card.size.x != width {
            card.measure(width, w);
        }
        card.position(
            view,
            self.note_dock.map_or(66., |dock| dock.clearance.max(66.)),
        );
        let entrance = card.entry_opacity(now, reduced);
        card.opacity = entrance * zoom_opacity(zoom);
        if entrance < 1. {
            w.request_animation_frame();
        }
    }

    pub(super) fn dismiss_reading(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let at = pos(w.mouse_position()) - self.center(w);
        let state = &mut self.explorer.reading;
        let Some(card) = state.card.take() else {
            return false;
        };
        state.blocked = Some((card.anchor.index, !card.anchor.hits(at)));
        state.armed = false;
        self.focus.focus(w, cx);
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Anchor, Card, ENTER, EXIT, Extras, Instant, Shape, candidate, json, p, zoom_opacity,
    };

    fn anchor(index: usize, x: f32) -> Anchor {
        Anchor {
            index,
            at: p(x, 0.),
            r: 20.,
            shape: Shape::Circle,
            quick: false,
        }
    }

    #[test]
    fn an_empty_note_can_show_a_chart_or_a_public_task_status() {
        let note = json!({"body":[]});
        let now = Instant::now();
        let new = |extras| Card::new(anchor(0, 0.), "target", &note, now, false, extras);
        assert!(new(Extras::default()).is_none());
        for extras in [
            Extras {
                series: true,
                ..Extras::default()
            },
            Extras {
                progress: true,
                ..Extras::default()
            },
            Extras {
                status: Some("working"),
                ..Extras::default()
            },
        ] {
            let mut c = new(extras).unwrap();
            assert_eq!(c.entry_opacity(now, false), 0.);
            assert_eq!(c.entry_opacity(now, true), 1.);
            assert_eq!(c.entry_opacity(now, false), 1.);
            assert_eq!(c.items.len(), 1);
            assert_eq!(c.items[c.index].kind, "summary");
        }
    }
    #[test]
    fn quick_cards_need_a_direct_hit_inside_the_actual_polygon() {
        let q = Anchor {
            shape: Shape::Diamond,
            quick: true,
            ..anchor(0, 0.)
        };
        assert!(candidate(&[q], None, Some(0)).is_none());
        assert!(candidate(&[q], Some(p(12., 12.)), Some(0)).is_none());
        assert!(candidate(&[q], Some(p(9., 9.)), None).is_some());
    }
    #[test]
    fn direct_hit_beats_center_and_small_offsets_keep_previous() {
        let visible = [anchor(1, 0.), anchor(2, 120.)];
        let selected = |x| candidate(&visible, Some(p(x, 0.)), Some(2)).unwrap().index;
        assert_eq!(selected(120.), 2);
        assert_eq!(selected(70.), 2);
        assert_eq!(selected(59.), 1);
        assert_eq!(selected(0.), 1);
    }
    #[test]
    fn opacity_is_monotone_and_stops_at_zoom_boundaries() {
        assert_eq!(zoom_opacity(EXIT), 0.);
        assert_eq!(zoom_opacity(ENTER), 1.);
        let mut last = 0.;
        for i in 0..250 {
            let t = zoom_opacity(i as f32 / 100.);
            assert!(t >= last && t <= 1.);
            last = t;
        }
    }
}
