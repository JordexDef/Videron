//! Public surfaces receive a fixed-size graphic, never the cleartext name.
use gpui::{prelude::FluentBuilder, *};
use std::{fmt::Write, sync::LazyLock, time::Instant};
use videron_map::p;

pub(crate) const WIDTH: f32 = 62.;
const HEIGHT: f32 = 10.;

struct Dot {
    x: f32,
    y: f32,
    radius: f32,
    alpha: f32,
    dx: f32,
    dy: f32,
    duration: f32,
    delay: f32,
}

// Preserve the public resting texture. Limit hover to one short, gentle drift.
// No note identity, length, or text affects either geometry or timing.
static DOTS: LazyLock<[Dot; 42]> = LazyLock::new(|| {
    let mut seed = 724397u32;
    let mut between = |low: f64, high: f64| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let sample = (seed >> 8) as f64 / 16_777_216.;
        (((low + sample * (high - low)) * 100.).round() / 100.) as f32
    };
    std::array::from_fn(|_| Dot {
        x: between(0.5, 61.5),
        y: between(0.5, 9.5),
        radius: between(0.38, 0.84),
        alpha: between(0.26, 0.8),
        dx: between(-4., 4.),
        dy: between(-2., 2.),
        duration: between(0.6, 1.),
        delay: between(0., 0.1),
    })
});

static REST: LazyLock<String> = LazyLock::new(|| {
    let mut image =
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDTH} {HEIGHT}">"#);
    for &Dot {
        x,
        y,
        radius,
        alpha,
        ..
    } in DOTS.iter()
    {
        write!(
            image,
            r#"<circle cx="{x}" cy="{y}" r="{radius}" opacity="{alpha}"/>"#
        )
        .unwrap();
    }
    image.push_str("</svg>");
    image
});

static END: LazyLock<f32> =
    LazyLock::new(|| DOTS.iter().map(|d| d.delay + d.duration).fold(0., f32::max));

impl Dot {
    fn sample(&self, elapsed: f32) -> (f32, f32, f32) {
        if elapsed <= self.delay || elapsed >= self.delay + self.duration {
            return (self.x, self.y, self.alpha);
        }
        // Two alternating half iterations. CSS eases each keyframe interval
        // independently, with a sideways turn at 42% of the outbound path.
        let t = 1. - (2. * (elapsed - self.delay) / self.duration - 1.).abs();
        let ease = |v| crate::map_transition::easing(v, p(0.42, 0.), p(0.58, 1.));
        let turn = p(-self.dy, self.dx * 0.28);
        let (offset, opacity) = if t < 0.42 {
            (turn * ease(t / 0.42), self.alpha)
        } else {
            let u = ease((t - 0.42) / 0.58);
            (
                turn * (1. - u) + p(self.dx, self.dy) * u,
                self.alpha * (1. - u * 0.42),
            )
        };
        (self.x + offset.x, self.y + offset.y, opacity)
    }
}

fn animate(visible: bool, active: bool, reduced: bool) -> bool {
    visible && active && !reduced
}

// The screenshot suite draws a hidden window synchronously at known instants.
#[cfg(feature = "screenshots")]
pub(super) struct Sample {
    pub now: Instant,
    pub reduced: bool,
}
#[cfg(feature = "screenshots")]
impl Global for Sample {}

fn clock(w: &Window, cx: &App) -> Option<Instant> {
    #[cfg(feature = "screenshots")]
    if let Some(sample) = cx.try_global::<Sample>() {
        return animate(true, true, sample.reduced).then_some(sample.now);
    }
    animate(
        w.is_visible(),
        w.is_window_active(),
        crate::display::reduced_motion(cx),
    )
    .then(Instant::now)
}

struct Drift(Instant);

impl Drift {
    fn elapsed(&self, now: Instant) -> Option<f32> {
        let t = now.saturating_duration_since(self.0).as_secs_f32();
        (t < *END).then_some(t)
    }
}

pub(crate) fn paint(
    bounds: Bounds<Pixels>,
    color: u32,
    target: Option<ElementId>,
    w: &mut Window,
    cx: &mut App,
) {
    let sprite = Bounds::new(
        bounds.center() - point(px(WIDTH / 2.), px(HEIGHT / 2.)),
        size(px(WIDTH), px(HEIGHT)),
    );
    let clip = sprite.intersect(&bounds);
    if !clip.intersects(&w.content_mask().bounds) {
        return;
    }
    let elapsed = target.and_then(|id| {
        let now = clock(w, cx)?;
        // Retain the completed clock while the same target stays hovered or
        // focused. Leaving omits this state from the frame, rearming on entry.
        w.with_global_id(id, |id, w| {
            w.with_element_state::<Drift, _>(id, |before, _| {
                let clock = before.unwrap_or(Drift(now));
                (clock.elapsed(now), clock)
            })
        })
    });
    w.with_content_mask(Some(ContentMask { bounds: clip }), |w| {
        let Some(elapsed) = elapsed else {
            // One cached static sprite, no compositor timeline or frame request.
            svg().data(REST.as_bytes()).text_color(rgb(color)).paint(
                None,
                None,
                sprite,
                &mut (),
                &mut None,
                w,
                cx,
            );
            return;
        };
        for dot in DOTS.iter() {
            let (x, y, alpha) = dot.sample(elapsed);
            let r = dot.radius;
            let at = sprite.origin + point(px(x - r), px(y - r));
            let ink = rgba((color << 8) | (alpha * 255.).round() as u32);
            w.paint_quad(quad(
                Bounds::new(at, size(px(2. * r), px(2. * r))),
                px(r),
                ink,
                px(0.),
                ink,
                BorderStyle::Solid,
            ));
        }
        w.request_animation_frame();
    });
}

pub(crate) fn mask(id: impl Into<ElementId>, color: u32) -> AnyElement {
    mask_element(id, color, true)
}

// A labelled parent already announces the protected name.
fn mask_element(id: impl Into<ElementId>, color: u32, announce: bool) -> AnyElement {
    div()
        .id(id)
        .when(announce, |d| {
            d.role(accesskit::Role::Image)
                .aria_label(crate::tr("Зашифрованная заметка"))
        })
        .w(px(WIDTH))
        .max_w_full()
        .h(px(HEIGHT))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, w, cx| paint(bounds, color, None, w, cx),
            )
            .size_full(),
        )
        .into_any_element()
}

pub(crate) const TAB_GROUP: &str = "protected-title-tab";

/// Hover belongs to the whole tab, including its close control. GPUI skips
/// painting hidden children, so just one of these canvases runs per frame.
pub(crate) fn tab_mask(i: usize, color: u32, focused: bool) -> AnyElement {
    let layer = |moving: bool| {
        div()
            .absolute()
            .inset_0()
            .when(!focused && moving, |d| {
                d.invisible().group_hover(TAB_GROUP, |s| s.visible())
            })
            .when(!moving, |d| d.group_hover(TAB_GROUP, |s| s.invisible()))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        paint(
                            bounds,
                            color,
                            moving.then(|| ("tab-drift", i).into()),
                            w,
                            cx,
                        )
                    },
                )
                .size_full(),
            )
    };
    div()
        .id(("tab-mask", i))
        .relative()
        .w(px(WIDTH))
        .max_w_full()
        .h(px(HEIGHT))
        .when(!focused, |d| d.child(layer(false)))
        .child(layer(true))
        .into_any_element()
}

pub(crate) fn decorative_label(
    id: impl Into<ElementId>,
    locked: bool,
    color: u32,
    text: impl FnOnce() -> SharedString,
) -> AnyElement {
    if locked {
        mask_element(id, color, false)
    } else {
        text().into_any_element()
    }
}

/// Keep the old public fallback for normal labels, including an ordinary
/// note literally named "Encrypted note". Never use string equality as a lock.
pub(crate) fn label(
    id: impl Into<ElementId>,
    locked: bool,
    color: u32,
    text: impl FnOnce() -> String,
) -> AnyElement {
    if locked {
        mask(id, color)
    } else {
        text().into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{DOTS, Drift, END, HEIGHT, REST, WIDTH, animate};
    use std::time::{Duration, Instant};

    #[test]
    fn protected_titles_use_fixed_geometry_without_background_or_reduced_motion() {
        assert_eq!((WIDTH, HEIGHT), (62., 10.));
        assert_eq!(REST.matches("<circle ").count(), 42);
        assert!(!REST.contains("<text"));
        let a = &DOTS[0];
        let b = &DOTS[41];
        assert_eq!((a.x, a.y, a.radius, a.alpha), (60.15, 7.83, 0.58, 0.37));
        assert_eq!((b.x, b.y, b.radius, b.alpha), (5.66, 8.75, 0.41, 0.71));
        assert!(animate(true, true, false));
        assert!(!animate(true, false, false));
        assert!(!animate(false, true, false));
        assert!(!animate(true, true, true));
    }

    #[test]
    fn protected_titles_follow_each_delayed_path_once() {
        let close = |a: f32, b: f32| assert!((a - b).abs() < 0.0001, "{a} ≠ {b}");
        for d in DOTS.iter() {
            assert!(d.dx.abs() <= 4. && d.dy.abs() <= 2.);
            assert!((0.6..=1.).contains(&d.duration));
            assert!((0.0..=0.1).contains(&d.delay));
            let rest = (d.x, d.y, d.alpha);
            assert_eq!(d.sample(d.delay), rest);
            let (x, y, a) = d.sample(d.delay + d.duration * 0.21);
            close(x, d.x - d.dy);
            close(y, d.y + d.dx * 0.28);
            close(a, d.alpha);
            let (x, y, a) = d.sample(d.delay + d.duration * 0.5);
            close(x, d.x + d.dx);
            close(y, d.y + d.dy);
            close(a, d.alpha * 0.58);
            let (x, y, a) = d.sample(d.delay + d.duration * 0.79);
            close(x, d.x - d.dy);
            close(y, d.y + d.dx * 0.28);
            close(a, d.alpha);
            assert_eq!(d.sample(d.delay + d.duration), rest);
            assert_eq!(d.sample(60.), rest);
        }
        assert!((0.95..=1.1).contains(&*END));
    }

    #[test]
    fn protected_titles_do_not_rearm_on_later_repaints() {
        let now = Instant::now();
        let clock = Drift(now);
        assert_eq!(clock.elapsed(now), Some(0.));
        assert!(
            clock
                .elapsed(now + Duration::from_secs_f32(*END - 0.001))
                .is_some()
        );
        assert_eq!(
            clock.elapsed(now + Duration::from_secs_f32(*END + 0.001)),
            None
        );
        assert_eq!(clock.elapsed(now + Duration::from_secs(60)), None);
    }
}
