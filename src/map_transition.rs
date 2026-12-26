//! A map visit remembers only public identity and the original camera.
//! Never store an editor, screenshot, title or note body in the animation.
use super::*;
use std::time::Duration;
use videron_map::{Camera, Shape};

#[cfg(test)]
mod tests;

const OPEN: f32 = 180.;
const CLOSE: f32 = 145.;
const MARK: f32 = 650.;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    lo: Pos,
    hi: Pos,
}
impl Rect {
    fn size(self) -> Pos {
        self.hi - self.lo
    }
    fn good(self) -> bool {
        let s = self.size();
        s.x.is_finite() && s.y.is_finite() && s.x > 0. && s.y > 0.
    }
    fn shifted(self, by: Pos) -> Self {
        Self {
            lo: self.lo + by,
            hi: self.hi + by,
        }
    }
    fn layer(self) -> Div {
        div()
            .absolute()
            .left(px(self.lo.x))
            .top(px(self.lo.y))
            .w(px(self.size().x))
            .h(px(self.size().y))
    }
    fn interpolate(self, full: Pos, t: f32) -> Self {
        Self {
            lo: self.lo * (1. - t),
            hi: self.hi + (full - self.hi) * t,
        }
    }
}

// Screen coordinates in the active pane. A partially visible polygon has a
// different bounding box from its circumscribed circle.
fn visible_rect(center: Pos, radius: f32, shape: Shape, size: Pos) -> Option<Rect> {
    if !center.x.is_finite()
        || !center.y.is_finite()
        || !radius.is_finite()
        || radius <= 0.
        || !size.x.is_finite()
        || !size.y.is_finite()
    {
        return None;
    }
    let (lo, hi) = if shape == Shape::Circle {
        (center - p(radius, radius), center + p(radius, radius))
    } else {
        shape
            .vertices()
            .map(|d| center + d * radius)
            .fold((center, center), |(lo, hi), v| (lo.min(v), hi.max(v)))
    };
    let clip = Rect {
        lo: lo.max(Pos::default()),
        hi: hi.min(size),
    };
    clip.good().then_some(clip)
}

// Invert x(t) for the CSS cubic curves. Monotone control points bound
// the error even near the endpoints.
pub(super) fn easing(time: f32, a: Pos, b: Pos) -> f32 {
    if time <= 0. {
        return 0.;
    }
    if time >= 1. {
        return 1.;
    }
    let mut lo = 0.;
    let mut hi = 1.;
    let mut pt = Pos::default();
    for _ in 0..18 {
        let u = (lo + hi) * 0.5;
        let v = 1. - u;
        pt = (a * v + b * u) * (3. * u * v) + p(1., 1.) * (u * u * u);
        if pt.x < time {
            lo = u;
        } else {
            hi = u;
        }
    }
    pt.y
}

pub(super) fn system_reduced_motion() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        let mut enabled = 1i32;
        // SAFETY: this read-only query writes one BOOL to our initialized local.
        if unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
        } != 0
        {
            return enabled == 0;
        }
    }
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn videron_display_reduce_motion() -> bool;
        }
        // SAFETY: the display bridge reads NSWorkspace on the GPUI thread.
        // No Objective-C pointers or owned objects cross the C boundary.
        unsafe { videron_display_reduce_motion() }
    }
    #[cfg(not(target_os = "macos"))]
    false
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Opening,
    Reading,
    Closing,
    Cue,
}
struct Visit {
    page: usize,
    index: usize,
    id: String,
    camera: Camera,
    phase: Phase,
    clock: Option<(Instant, Pos, bool)>,
    // Dropping the cue on navigation, input or lock cancels the sole wakeup.
    _cue_timer: Option<Task<()>>,
    // Last extent actually painted. An early Escape reverses from that
    // extent instead of briefly covering the entire map with a blank pane.
    openness: f32,
}

fn closing_extent(from: f32, elapsed_ms: f32) -> f32 {
    if from <= 0. {
        return 0.;
    }
    let remaining = CLOSE * from.sqrt();
    from * (1. - easing(elapsed_ms / remaining, p(0.42, 0.), p(0.38, 1.)))
}

// Keep a surface's identity after its entrance settles. Dragging, data
// refreshes and returning from an editor must not replay the entrance.
#[derive(Default)]
struct Entrance {
    target: Option<usize>,
    since: Option<Instant>,
    remaining: f32,
}

impl Entrance {
    fn track(&mut self, target: Option<usize>) {
        if self.target != target {
            self.finish();
            self.since = target.map(|_| Instant::now());
            self.target = target;
        }
    }
    fn finish(&mut self) {
        self.since = None;
        self.remaining = 0.;
    }
    fn sample(&mut self, duration: f32, w: &Window) {
        self.remaining = 1. - library_panel::phase(self.since, duration, w);
        if self.remaining == 0. {
            self.finish();
        }
    }
    fn opacity(&self) -> f32 {
        // Never start with a fully transparent but clickable layer.
        1. - 0.6 * self.remaining
    }
}

#[derive(Default)]
pub(super) struct Transition {
    visit: Option<Visit>,
    folder: Entrance,
    routes: Entrance,
    tab: Entrance,
    // Both the screenshot suite and --measure sample hidden windows at
    // fixed offsets. Live visits always use the clock in Visit instead.
    pub(super) elapsed: Option<u64>,
}
impl Transition {
    pub(super) fn visiting(&self) -> bool {
        self.visit.is_some()
    }

    pub(super) fn folder_opacity(&self) -> f32 {
        self.folder.opacity()
    }
    pub(super) fn tab_progress(&self) -> f32 {
        1. - self.tab.remaining
    }
    pub(super) fn routes_opacity(&self) -> f32 {
        self.routes.opacity()
    }
    fn settle_panels(&mut self) {
        self.folder.finish();
        self.routes.finish();
    }
    pub(super) fn clear(&mut self) {
        self.visit = None;
    }
    // A gesture ends only the visual effect. Keep the return destination
    // while typing, selecting text or scrolling inside the editor.
    pub(super) fn interrupt(&mut self, cx: &mut Context<MapView>) {
        if self.tab.since.is_some() {
            self.tab.finish();
            cx.notify();
        }
        if self.folder.since.is_some() || self.routes.since.is_some() {
            self.settle_panels();
            cx.notify();
        }
        let Some(v) = &mut self.visit else { return };
        match v.phase {
            Phase::Reading => return,
            Phase::Opening => {
                v.phase = Phase::Reading;
                v.clock = None;
            }
            Phase::Closing | Phase::Cue => self.clear(),
        }
        cx.notify();
    }
    pub(super) fn back(&mut self) {
        if let Some(v) = &mut self.visit {
            if v.phase == Phase::Reading {
                v.openness = 1.;
            }
            v.phase = Phase::Closing;
            v.clock = None;
        }
    }
    pub(super) fn phase_name(&self) -> &'static str {
        match self.visit.as_ref().map(|v| v.phase) {
            Some(Phase::Opening) => "opening",
            Some(Phase::Closing) => "closing",
            Some(Phase::Cue) => "cue",
            _ => "idle",
        }
    }
    pub(super) fn freeze(&mut self, ms: u64) {
        self.elapsed = Some(ms);
    }
    pub(super) fn freeze_sample(&mut self, opening: bool, frame: usize, total: usize) {
        let duration = if opening { OPEN } else { CLOSE };
        self.freeze((duration * frame as f32 / total as f32) as u64);
    }
    pub(super) fn unfreeze(&mut self) {
        self.elapsed = None;
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Effect {
    sheet: Option<(Rect, f32)>,
    pub(super) opening: bool,
    mark: Option<(Rect, f32)>,
}
impl MapView {
    // Called only for direct activation of a map node or its reading card.
    // Generic Browse::Note also handles tree, search, list and tab navigation.
    pub(super) fn start_map_visit(&mut self, i: usize) {
        self.begin_map_transition(i, Phase::Opening);
    }

    // Search arrives on the map without opening an editor. Reuse just the
    // short return cue, including reduced motion and gesture cancellation.
    pub(super) fn cue_map_note(&mut self, i: usize) {
        self.begin_map_transition(i, Phase::Cue);
    }

    fn begin_map_transition(&mut self, i: usize, phase: Phase) {
        if !self.can_connect() || self.listing() || self.show_tiles() || self.explorer.routes.open()
        {
            return;
        }
        let Some(n) = self.scene().nodes.get(i).filter(|n| !n.locked) else {
            return;
        };
        self.transition.visit = Some(Visit {
            page: self.idx,
            index: i,
            id: n.id.clone(),
            camera: self.scene().camera,
            phase,
            clock: None,
            _cue_timer: None,
            openness: 0.,
        });
    }

    // Following an in-document link is an editor-to-editor operation. Only
    // change the destination of Back, without revealing the intervening map.
    pub(super) fn follow_editor_link(
        &mut self,
        page: usize,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from_map = self
            .transition
            .visit
            .as_ref()
            .is_some_and(|v| matches!(v.phase, Phase::Opening | Phase::Reading));
        self.act(Action::Browse(Browse::Note(page, index)), w, cx);
        if from_map && self.idx == FOLDERS + page && self.preview == Some(index) {
            self.start_map_visit(index);
            if let Some(v) = &mut self.transition.visit {
                v.phase = Phase::Reading;
            }
        }
    }

    fn update_panel_entrances(&mut self, w: &Window, cx: &App) {
        // This is a fixed-size indicator. Repainting it never changes the
        // width or hit target of the tab that just took focus.
        let current = self.active_index();
        self.transition.tab.track(current);
        if self.transition.tab.since.is_some() {
            if w.is_visible()
                && !self.reduced_motion(cx)
                && !self.access.menu
                && self.explorer.pane.drag.is_none()
                && self.tab_height() > 0.
            {
                self.transition.tab.sample(0.13, w);
            } else {
                self.transition.tab.finish();
            }
        }
        self.transition
            .folder
            .track(self.explorer.pane.open.then_some(self.idx));
        self.transition
            .routes
            .track(self.explorer.routes.open().then_some(0));
        if self.transition.folder.since.is_none() && self.transition.routes.since.is_none() {
            return;
        }
        if !w.is_visible()
            || self.explorer.pane.drag.is_some()
            || self.access.menu
            || self.editors.current.is_some()
            || self.reduced_motion(cx)
        {
            self.transition.settle_panels();
            return;
        }
        let tr = &mut self.transition;
        tr.folder.sample(0.15, w);
        tr.routes.sample(0.14, w);
    }

    pub(super) fn transition_frame(&mut self, w: &Window, cx: &mut Context<Self>) -> Effect {
        self.update_panel_entrances(w, cx);
        let Some(mut visit) = self.transition.visit.take() else {
            return Effect::default();
        };
        let returning = matches!(visit.phase, Phase::Closing | Phase::Cue);
        if visit.page != self.idx
            || self.listing()
            || self.show_tiles()
            || !self.can_connect()
            || (self.access.menu && returning)
            || self.archive.open
            || self.search.open
            || self.tasks.open
            || self.explorer.routes.open()
            || self
                .scene()
                .nodes
                .get(visit.index)
                .is_none_or(|n| n.id != visit.id || n.locked)
            || if returning {
                self.preview.is_some() || self.editors.current.is_some()
            } else {
                self.preview != Some(visit.index)
                    || self
                        .editors
                        .current
                        .as_ref()
                        .is_none_or(|e| e.read(cx).id != visit.id)
            }
        {
            return Effect::default();
        }
        if visit.phase == Phase::Reading || (!returning && self.access.menu) {
            visit.phase = Phase::Reading;
            visit.clock = None;
            self.transition.visit = Some(visit);
            return Effect::default();
        }
        let frozen = self.transition.elapsed;
        let visible = w.is_visible() || frozen.is_some();
        let full = self.map_size(w) + p(0., HEADER);
        let area = self.extent(w);
        let offset = self.center(w) - area * 0.5 - p(self.sidebar(w), self.tab_height());
        let n = &self.scene().nodes[visit.index];
        let (at, shape, r) = (n.pos, n.shape, self.scene().radius(n));
        let project =
            |cam: Camera| visible_rect(area * 0.5 + cam.screen(at), r * cam.zoom, shape, area);
        if visit.phase == Phase::Closing && visit.clock.is_none() {
            let mut camera = visit.camera;
            if visible
                && project(camera).is_none()
                && project(Camera {
                    center: at,
                    ..camera
                })
                .is_some()
            {
                camera.center = at;
            }
            self.scene_mut().camera = camera;
        }
        let Some(rect) = project(self.scene().camera) else {
            return Effect::default();
        };
        if !visible
            || !Rect::good(Rect {
                lo: Pos::default(),
                hi: full,
            })
        {
            return Effect::default();
        }
        let reduce = self.reduced_motion(cx);
        let first = visit.clock.is_none();
        let (start, size, mode) = *visit
            .clock
            .get_or_insert_with(|| (Instant::now(), full, reduce));
        let ms = frozen.map_or_else(|| start.elapsed().as_secs_f32() * 1000., |v| v as f32);
        if size != full || mode != reduce || ms >= MARK && returning {
            if !returning {
                visit.phase = Phase::Reading;
                visit.clock = None;
                self.transition.visit = Some(visit);
            }
            return Effect::default();
        }
        let mut effect = Effect::default();
        let t = if returning {
            let extent = if reduce {
                0.
            } else {
                closing_extent(visit.openness, ms)
            };
            if extent == 0. {
                visit.phase = Phase::Cue;
            }
            let intensity = if reduce {
                1.
            } else {
                1. - easing((ms / MARK - 0.25) / 0.75, p(0., 0.), p(0.58, 1.))
            };
            effect.mark = Some((rect, intensity));
            extent
        } else {
            if reduce || ms >= OPEN {
                visit.phase = Phase::Reading;
                visit.clock = None;
                self.transition.visit = Some(visit);
                return effect;
            }
            effect.opening = true;
            visit.openness = easing(ms / OPEN, p(0.2, 0.65), p(0.25, 1.));
            visit.openness
        };
        if visit.phase != Phase::Cue {
            let radius = rect.size().x.min(rect.size().y) * 0.5 * (1. - t);
            effect.sheet = Some((rect.shifted(offset).interpolate(full, t), radius));
        }
        if frozen.is_none() {
            if !reduce {
                w.request_animation_frame();
            } else if first {
                // With reduced motion leave one static ring. No animation loop.
                visit._cue_timer = Some(cx.spawn(async move |view, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(MARK as u64))
                        .await;
                    let _ = view.update(cx, |v, cx| {
                        if v.transition
                            .visit
                            .as_ref()
                            .and_then(|v| v.clock)
                            .is_some_and(|c| c.0 == start)
                        {
                            v.transition.clear();
                            cx.notify();
                        }
                    });
                }));
            }
        }
        self.transition.visit = Some(visit);
        effect
    }
}

impl Effect {
    // The marker lives in the same clipped pane as the node, including
    // when the folder is floating over the main map. No pointer handlers.
    pub(super) fn cue(self, pal: Palette) -> Option<Div> {
        let (rect, alpha) = self.mark?;
        let half = (rect.size() * 0.5 + p(8., 8.)).max(p(12., 12.));
        let center = (rect.lo + rect.hi) * 0.5;
        let ring = Rect {
            lo: center - half,
            hi: center + half,
        };
        Some(
            ring.layer()
                .rounded_full()
                .border_1()
                .border_color(rgb(pal.text))
                .opacity(0.64 * alpha),
        )
    }

    pub(super) fn cover(
        self,
        content: Div,
        under: Option<Div>,
        size: Pos,
        pal: Palette,
    ) -> AnyElement {
        let Some((rect, radius)) = self.sheet else {
            return content.into_any_element();
        };
        let paper = rect
            .layer()
            .overflow_hidden()
            .rounded(px(radius))
            .bg(rgb(pal.bg))
            .shadow_md()
            .border_1()
            .border_color(rgb(pal.line));
        if let Some(map) = under {
            // GPUI clips children to rectangles. Inscribe the text viewport
            // inside the moving rounded corners but keep the full editor size.
            let inset = radius * (1. - std::f32::consts::FRAC_1_SQRT_2);
            let d = p(inset, inset);
            let cut = Rect {
                lo: rect.lo + d,
                hi: rect.hi - d,
            };
            let live = div()
                .absolute()
                .left(px(-cut.lo.x))
                .top(px(-cut.lo.y))
                .w(px(size.x))
                .h(px(size.y))
                .flex()
                .child(content);
            map.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .child(paper)
                    .child(cut.layer().overflow_hidden().child(live)),
            )
            .into_any_element()
        } else {
            // The editor is already detached. The return surface is blank
            // and cannot keep decrypted text or intercept map input.
            let line = HEADER + 2. - rect.lo.y;
            content
                .child(paper.when(line > 0. && line < rect.size().y, |s| {
                    s.child(
                        div()
                            .absolute()
                            .top(px(line))
                            .left_0()
                            .right_0()
                            .h(px(1.))
                            .bg(rgb(pal.line)),
                    )
                }))
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod tab_tests {
    use super::Transition;

    #[test]
    fn changing_tabs_restarts_the_indicator_but_redraws_do_not() {
        let mut motion = Transition::default();
        motion.tab.track(Some(3));
        assert!(motion.tab.since.is_some());
        motion.tab.finish();
        motion.tab.track(Some(3));
        assert!(motion.tab.since.is_none());
        assert_eq!(motion.tab_progress(), 1.);
        motion.tab.track(Some(1));
        assert!(motion.tab.since.is_some());
        motion.tab.track(None);
        assert!(motion.tab.since.is_none());
        assert_eq!(motion.tab_progress(), 1.);
    }
}
