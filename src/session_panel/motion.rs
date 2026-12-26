//! GPUI lays out text before it knows the current hitbox. Resolve inherited
//! label colours at layout, then resolve hover and press at paint using that
//! same Div's hitbox. No extra layout node, mouse listeners or timers.
use super::{Palette, control_base};
use gpui::*;
use std::time::{Duration, Instant};

const SESSION: Duration = Duration::from_millis(140);
const EDITOR: Duration = Duration::from_millis(120);
const PRESS: Duration = Duration::from_millis(64);

#[derive(Clone, Copy)]
struct Transition {
    duration: Duration,
    theme: u32,
    immediate: bool,
}

struct Tween<const N: usize> {
    from: [Hsla; N],
    to: [Hsla; N],
    started: Instant,
    transition: Transition,
}

// Interpolate premultiplied colours. A transparent background must fade
// through the palette colour rather than darkening the button on light themes.
fn mix(from: Hsla, to: Hsla, t: f32) -> Hsla {
    if from == to || t <= 0. {
        return from;
    }
    if t >= 1. {
        return to;
    }
    let a = from.a * (1. - t);
    let b = to.a * t;
    let alpha = a + b;
    if alpha == 0. {
        return transparent_black();
    }
    if a == 0. {
        return Hsla { a: alpha, ..to };
    }
    if b == 0. {
        return Hsla { a: alpha, ..from };
    }
    let x = Rgba::from(from);
    let y = Rgba::from(to);
    let blend = |u: f32, v: f32| (u * a + v * b) / alpha;
    Rgba {
        r: blend(x.r, y.r),
        g: blend(x.g, y.g),
        b: blend(x.b, y.b),
        a: alpha,
    }
    .into()
}

impl<const N: usize> Tween<N> {
    fn new(to: [Hsla; N], transition: Transition, started: Instant) -> Self {
        Self {
            from: to,
            to,
            transition,
            started,
        }
    }

    fn advance(
        &mut self,
        to: [Hsla; N],
        transition: Transition,
        now: Instant,
    ) -> ([Hsla; N], bool) {
        if transition.immediate
            || self.transition.immediate
            || transition.theme != self.transition.theme
        {
            *self = Self::new(to, transition, now);
            return (to, false);
        }
        let elapsed = now.saturating_duration_since(self.started);
        let current = if self.from == self.to || elapsed >= self.transition.duration {
            self.from = self.to;
            self.to
        } else {
            let t = elapsed.as_secs_f32() / self.transition.duration.as_secs_f32();
            let eased = t * t * (3. - 2. * t);
            std::array::from_fn(|i| mix(self.from[i], self.to[i], eased))
        };
        if self.to != to {
            self.from = current;
            self.to = to;
            self.started = now;
            self.transition = transition;
        }
        (current, self.from != self.to)
    }
}

impl Transition {
    fn sample<const N: usize>(
        self,
        id: Option<&GlobalElementId>,
        window: &mut Window,
        to: [Hsla; N],
    ) -> ([Hsla; N], bool) {
        let Some(id) = id else { return (to, false) };
        window.with_element_state::<Tween<N>, _>(id, |state, _| {
            let now = Instant::now();
            let mut tween = state.unwrap_or_else(|| Tween::new(to, self, now));
            (tween.advance(to, self, now), tween)
        })
    }
}

pub(crate) struct Button {
    inner: Stateful<Div>,
    rest: Hsla,
    hover: Hsla,
    press: Hsla,
    transition: Transition,
    changing_label: bool,
    primary: bool,
}

impl Button {
    // Animate the existing frame without adding a second border, a hover
    // fill, or a new focusable element around the drawing.
    pub(crate) fn frame(inner: Stateful<Div>, p: Palette) -> Self {
        Self {
            inner,
            rest: transparent_black(),
            hover: transparent_black(),
            press: transparent_black(),
            transition: Transition {
                duration: EDITOR,
                theme: p.bg,
                immediate: false,
            },
            changing_label: false,
            primary: false,
        }
    }

    pub(crate) fn primary(inner: Stateful<Div>, p: Palette) -> Self {
        let mut button = Self::frame(inner.hover(|s| s).active(|s| s), p);
        button.primary = true;
        button.transition.duration = SESSION;
        button
    }

    pub(super) fn session(id: impl Into<ElementId>, p: Palette, active: bool) -> Self {
        Self::new(id, p, active, false, SESSION)
    }

    pub(crate) fn editor(id: &'static str, p: Palette, active: bool, focused: bool) -> Self {
        Self::new(id, p, active, focused, EDITOR)
    }

    fn new(
        id: impl Into<ElementId>,
        p: Palette,
        active: bool,
        focused: bool,
        duration: Duration,
    ) -> Self {
        // Keep GPUI's normal hover and active invalidations, without replacing
        // the interpolated colours when GPUI applies interactive refinements.
        let inner = control_base(id, p, active || focused)
            .hover(|d| d)
            .active(|d| d);
        Self {
            inner,
            rest: transparent_black(),
            hover: rgb(p.hover()).into(),
            press: rgb(p.active).into(),
            transition: Transition {
                duration,
                theme: p.bg,
                immediate: focused,
            },
            changing_label: false,
            primary: false,
        }
    }

    // A filled action needs pointer feedback even at rest. A persistent
    // selection, such as a tool or tab, retains its own caller-supplied fill.
    pub(crate) fn filled(mut self, p: Palette) -> Self {
        self.rest = rgb(p.active).into();
        self.hover = mix(self.rest, rgb(p.text).into(), 0.06);
        self.press = mix(self.rest, rgb(p.text).into(), 0.12);
        self
    }

    fn prepare(&mut self, reduced: bool) {
        let dimmed = self.inner.style().opacity.is_some_and(|o| o < 1.);
        self.transition.immediate |= reduced || dimmed;
        if dimmed {
            self.hover = self.rest;
            self.press = self.rest;
            self.primary = false;
        }
    }

    fn fill_transition(&mut self) -> Transition {
        let mut transition = self.transition;
        if self.inner.interactivity().active == Some(true) {
            transition.duration = PRESS;
        }
        transition
    }

    fn background(&mut self, hovered: bool) -> Option<Hsla> {
        // A selected, focused, or caller-styled control keeps its own fill.
        if let Some(fill) = self.inner.style().background.as_ref() {
            let mut color = fill.color()?.as_solid()?;
            if self.primary {
                color.a *= if self.inner.interactivity().active == Some(true) {
                    0.74
                } else if hovered {
                    0.85
                } else {
                    1.
                };
            }
            return Some(color);
        }
        Some(if self.inner.interactivity().active == Some(true) {
            self.press
        } else if hovered {
            self.hover
        } else {
            self.rest
        })
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}
impl ParentElement for Button {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.inner.extend(children)
    }
}
impl InteractiveElement for Button {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}
impl StatefulInteractiveElement for Button {}

impl Element for Button {
    type RequestLayoutState = <Stateful<Div> as Element>::RequestLayoutState;
    type PrepaintState = <Stateful<Div> as Element>::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        Element::id(&self.inner)
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.inner.source_location()
    }

    fn a11y_role(&self) -> Option<accesskit::Role> {
        self.inner.a11y_role()
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        self.inner.write_a11y_info(node)
    }

    fn a11y_synthetic_children(
        &mut self,
        prepaint: &mut Self::PrepaintState,
        builder: &mut A11ySubtreeBuilder,
    ) {
        Element::a11y_synthetic_children(&mut self.inner, prepaint, builder)
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.prepare(crate::display::reduced_motion(cx) || !window.is_visible());
        let style = self.inner.style();
        let label = style
            .text
            .color
            .unwrap_or_else(|| window.text_style().color);
        let border = style.border_color.unwrap_or_else(transparent_black);
        let ([text, line], changing) = self.transition.sample(id, window, [label, border]);
        self.changing_label = changing;
        if text != label {
            style.text.color = Some(text);
        }
        if line != border {
            style.border_color = Some(line);
        }
        self.inner.request_layout(id, inspector, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.inner
            .prepaint(id, inspector, bounds, state, window, cx)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let hovered = !window.last_input_was_touch()
            && !cx.has_active_drag()
            && hitbox.as_ref().is_some_and(|h| h.is_hovered(window));
        let mut changing = self.changing_label;
        if let Some(target) = self.background(hovered) {
            let ([bg], animating) = self.fill_transition().sample(id, window, [target]);
            self.inner.style().background = (!bg.is_transparent()).then(|| bg.into());
            changing |= animating;
        }
        if changing {
            window.request_animation_frame();
        }
        self.inner
            .paint(id, inspector, bounds, state, hitbox, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::{DARK, LIGHT};
    use core::prelude::v1::test;

    #[test]
    fn button_colour_timings_reverse_and_idle_in_both_themes() {
        for p in [DARK, LIGHT] {
            for (spec, ms) in [
                (Button::session("s", p, false).transition, 140),
                (Button::editor("e", p, false, false).transition, 120),
            ] {
                let t = Instant::now();
                let at = |millis| t + Duration::from_millis(millis);
                let clear = transparent_black();
                let line: Hsla = rgb(p.line).into();
                let mut fill = Tween::new([clear], spec, t);
                assert_eq!(fill.advance([clear], spec, t), ([clear], false));
                assert_eq!(fill.advance([line], spec, t), ([clear], true));
                let halfway = Hsla { a: 0.5, ..line };
                assert_eq!(fill.advance([line], spec, at(ms / 2)), ([halfway], true));
                assert_eq!(fill.advance([clear], spec, at(ms / 2)), ([halfway], true));
                assert_eq!(
                    fill.advance([clear], spec, at(ms)),
                    ([Hsla { a: 0.25, ..line }], true)
                );
                assert_eq!(fill.advance([clear], spec, at(ms * 2)), ([clear], false));
                assert_eq!(fill.advance([line], spec, at(ms * 2)), ([clear], true));
                assert_eq!(fill.advance([line], spec, at(ms * 3)), ([line], false));
                assert_eq!(fill.advance([line], spec, at(ms * 4)), ([line], false));

                let normal = [rgb(p.muted).into(), line];
                let selected = [rgb(p.highlight).into(), rgb(p.active).into()];
                let mut text = Tween::new(normal, spec, t);
                assert_eq!(text.advance(selected, spec, t), (normal, true));
                let (mid, changing) = text.advance(selected, spec, at(ms / 2));
                assert!(changing && mid != normal && mid != selected);
                assert_eq!(text.advance(selected, spec, at(ms)), (selected, false));
            }
        }
    }

    #[test]
    fn button_focus_disabling_reduced_motion_and_theme_change_cancel_fades() {
        for (p, other) in [(DARK, LIGHT), (LIGHT, DARK)] {
            let t = Instant::now();
            let make = || Button::editor("bold", p, false, false);
            let default = make().transition;
            let mut disabled = make().opacity(0.35);
            disabled.prepare(false);
            let mut reduced = make();
            reduced.prepare(true);
            let mut focused = Button::editor("bold", p, false, true);
            assert_eq!(focused.background(true), Some(rgb(p.active).into()));
            assert_eq!(focused.style().text.color, Some(rgb(p.highlight).into()));
            for spec in [
                disabled.transition,
                reduced.transition,
                focused.transition,
                Button::editor("bold", other, false, false).transition,
            ] {
                let fill = [rgb(p.line).into()];
                let end = [rgb(p.active).into()];
                let mut tween = Tween::new([transparent_black()], default, t);
                assert!(tween.advance(fill, default, t).1);
                assert_eq!(
                    tween.advance(end, spec, t + Duration::from_millis(20)),
                    (end, false)
                );
            }
        }
    }

    #[test]
    fn inline_frame_and_primary_button_use_their_own_timing_in_both_themes() {
        for p in [DARK, LIGHT] {
            let frame = Button::frame(div().id("sketch-frame"), p);
            let line: Hsla = rgb(p.line).into();
            let focus: Hsla = rgb(p.outline[0]).into();
            let spec = frame.transition;
            let start = Instant::now();
            let at = |ms| start + Duration::from_millis(ms);
            let mut border = Tween::new([line], spec, start);
            assert_eq!(border.advance([focus], spec, start), ([line], true));
            assert_eq!(
                border.advance([focus], spec, at(60)),
                ([mix(line, focus, 0.5)], true)
            );
            assert_eq!(border.advance([focus], spec, at(120)), ([focus], false));
            assert_eq!(
                border.advance(
                    [line],
                    Transition {
                        immediate: true,
                        ..spec
                    },
                    at(121)
                ),
                ([line], false)
            );

            let mut primary = Button::primary(div().id("primary").bg(rgb(p.highlight)), p);
            assert_eq!(primary.transition.duration, Duration::from_millis(140));
            assert_eq!(primary.background(false).unwrap().a, 1.);
            assert_eq!(primary.background(true).unwrap().a, 0.85);
            primary.interactivity().active = Some(true);
            assert_eq!(primary.background(true).unwrap().a, 0.74);
        }
    }

    #[test]
    fn filled_actions_react_to_hover_and_short_clicks_without_changing_selection() {
        for p in [DARK, LIGHT] {
            let make = || super::super::filled_action("apply", p);
            let mut action = make();
            let rest = action.background(false).unwrap();
            let hover = action.background(true).unwrap();
            assert_eq!(rest, rgb(p.active).into());
            assert_ne!(rest, hover);
            assert_eq!(action.fill_transition().duration, SESSION);
            action.interactivity().active = Some(true);
            let press = action.background(true).unwrap();
            assert_ne!(press, hover);
            assert_ne!(press, rest);
            assert_eq!(action.fill_transition().duration, PRESS);
            let mut selected = Button::session("selected", p, true);
            assert_eq!(selected.background(true), Some(rest));
            for disabled in [false, true] {
                let mut b = if disabled {
                    make().opacity(0.45)
                } else {
                    make()
                };
                b.prepare(true);
                assert!(b.fill_transition().immediate);
                assert_eq!(
                    b.background(true),
                    Some(if disabled { rest } else { hover })
                );
                b.interactivity().active = Some(true);
                assert_eq!(
                    b.background(true),
                    Some(if disabled { rest } else { press })
                );
            }
        }
    }

    #[test]
    fn toolbar_button_preserves_styles_and_geometry_in_both_widths() {
        for p in [DARK, LIGHT] {
            for width in [92., 120.] {
                for selected in [false, true] {
                    let mut reference = super::super::control("styles", p, selected)
                        .h(px(32.))
                        .gap_1()
                        .w(px(width))
                        .justify_between()
                        .text_color(rgb(p.text));
                    let mut button = Button::editor("styles", p, selected, false)
                        .h(px(32.))
                        .gap_1()
                        .w(px(width))
                        .justify_between()
                        .text_color(rgb(p.text));
                    let expected = if selected { p.active } else { p.hover() };
                    assert_eq!(button.background(true), Some(rgb(expected).into()));
                    assert_eq!(button.style(), reference.style());
                    button.interactivity().active = Some(true);
                    assert_eq!(button.background(true), Some(rgb(p.active).into()));
                    assert_eq!(button.style(), reference.style());
                    let mut custom = button.bg(rgb(p.panel));
                    assert_eq!(custom.background(true), Some(rgb(p.panel).into()));
                }
            }
        }
    }
}
