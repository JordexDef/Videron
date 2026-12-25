//! Pen geometry shared by the note, canvas and map. Keep the saved samples
//! intact. Zoom controls the approximation error, never the shape or pressure.
use crate::Pos;
use serde_json::Value;
use std::sync::Arc;

#[cfg(feature = "desktop")]
mod brush;
#[cfg(feature = "desktop")]
pub use brush::brush_path;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Profile {
    Uniform,
    #[default]
    Freehand,
    Recorded(Arc<[f32]>),
}

/// Device pressure is sampled at exactly the accepted vertices. A mouse
/// never allocates pressure storage. If the driver supplies its first valid
/// reading mid-stroke, extend that pressure back to the initial samples.
#[derive(Clone, Debug, Default)]
pub struct Pressures {
    count: usize,
    samples: Vec<f32>,
}

impl Pressures {
    pub fn start(value: Option<f32>) -> Self {
        let mut stroke = Self::default();
        stroke.push(value);
        stroke
    }

    /// Missing readings (including pointer-up) hold the last contact force.
    pub fn push(&mut self, value: Option<f32>) {
        self.count += 1;
        if let Some(value) = value.filter(|x| x.is_finite()) {
            self.samples.resize(self.count, value.clamp(0., 1.));
        } else if let Some(&last) = self.samples.last() {
            self.samples.push(last);
        }
    }

    pub fn values(&self) -> Option<&[f32]> {
        (!self.samples.is_empty()).then_some(self.samples.as_slice())
    }

    /// Snapshot once per preview or committed ink item, never per pointer event.
    pub fn profile(&self) -> Profile {
        self.values()
            .map_or(Profile::Freehand, |values| Profile::Recorded(values.into()))
    }
}

impl Profile {
    pub fn from_element(e: &Value, count: usize) -> Self {
        if e["strokeProfile"] != "freehand"
            || matches!(e["strokeStyle"].as_str(), Some("dashed" | "dotted"))
        {
            return Self::Uniform;
        }
        if let Some(raw) = e["pressures"].as_array()
            && raw.len() == count
            && raw.iter().all(Value::is_number)
        {
            let samples = raw
                .iter()
                .map(|n| n.as_f64().unwrap_or(0.5).clamp(0., 1.) as f32)
                .collect();
            return Self::Recorded(samples);
        }
        Self::Freehand
    }

    pub fn max_radius(&self, width: f32) -> f32 {
        match self {
            Self::Uniform => width * 0.5,
            Self::Freehand => width * 0.68,
            Self::Recorded(_) => width * 2.125,
        }
    }
}

// Use the last accepted sample, not the last mouse event. Otherwise a slow
// movement consisting entirely of subpixel steps can disappear altogether.
pub fn accept(points: &[Pos], at: Pos, zoom: f32) -> bool {
    points
        .last()
        .is_none_or(|&prev| (prev - at).norm2() * zoom * zoom >= 0.36)
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    at: Pos,
    radius: f32,
}
impl Sample {
    fn toward(self, b: Self, t: f32) -> Self {
        Self {
            at: self.at + (b.at - self.at) * t,
            radius: self.radius + (b.radius - self.radius) * t,
        }
    }
}

/// Centreline and radius at each point, in document units. The halo, pen
/// and eraser all use this same polyline. A straight run needs only its ends.
pub struct Trace {
    samples: Vec<Sample>,
    chord_error: f32,
}

impl Trace {
    #[cfg(feature = "desktop")]
    pub(crate) fn samples(&self) -> impl Iterator<Item = (Pos, f32)> + '_ {
        self.samples.iter().map(|sample| (sample.at, sample.radius))
    }

    pub fn new(points: &[Pos], profile: &Profile, offset: usize, width: f32, zoom: f32) -> Self {
        let mut path = Self {
            samples: Vec::with_capacity(points.len().min(1024)),
            chord_error: 0.,
        };
        if points.is_empty() {
            return path;
        }
        let error = (0.14 / zoom).min(0.4);
        let half_pixel = 0.325 / zoom;
        let sample = |i: usize| {
            let at = points[i];
            let radius = match profile {
                Profile::Uniform => width * 0.5,
                Profile::Recorded(values) => {
                    let pressure = values.get(offset + i).copied().unwrap_or(0.5);
                    // The Go pen uses size 4.25w, thinning 0.6 and sine easing.
                    width * 2.125 * ((0.2 + 0.6 * pressure) * std::f32::consts::FRAC_PI_2).sin()
                }
                Profile::Freehand => {
                    // Local speed proxy, independent of frame time and camera.
                    // Use both neighbours to dampen isolated changes in spacing.
                    if points.len() == 1 {
                        width * 0.68
                    } else if i == 0 || i + 1 == points.len() {
                        width * 0.44
                    } else {
                        let d2 = (points[i - 1] - at).norm2() + (points[i + 1] - at).norm2();
                        let scale = 14.;
                        width * (0.44 + 0.23 * scale / (scale + d2))
                    }
                }
            };
            Sample {
                at,
                radius: radius.max(half_pixel),
            }
        };
        let mut input = (0..points.len()).map(sample);
        // Limit the slope of simulated pressure in both directions. A single
        // close pair must not create a bulb or a shoulder next to a pen cap.
        if matches!(profile, Profile::Freehand) {
            fn limit(a: Sample, b: &mut Sample) {
                if b.radius > a.radius {
                    b.radius = b.radius.min(a.radius + (b.at - a.at).norm2().sqrt() * 0.16);
                }
            }
            let mut samples = input.collect::<Vec<_>>();
            for i in 1..samples.len() {
                limit(samples[i - 1], &mut samples[i]);
            }
            for i in (1..samples.len()).rev() {
                limit(samples[i], &mut samples[i - 1]);
            }
            path.build(samples.into_iter(), false, error);
        } else {
            path.build(&mut input, matches!(profile, Profile::Uniform), error);
        }
        path
    }

    fn build(&mut self, mut input: impl Iterator<Item = Sample>, uniform: bool, error: f32) {
        let Some(mut prev) = input.next() else { return };
        let mut first = true;
        self.samples.push(prev);
        for next in input {
            let d2 = (next.at - prev.at).norm2();
            if d2 <= 1e-12 {
                continue;
            }
            // Keep the legacy midpoint construction for uniform and dashed
            // strokes. A long jump between pen events should only round the
            // corner, not cut across an entire sparsely sampled drawing.
            let fraction = if uniform || d2 <= 24. * 24. {
                0.5
            } else {
                12. / d2.sqrt()
            };
            let end = prev.toward(next, fraction);
            if first {
                first = false;
                if !uniform {
                    self.push(end, error);
                }
            } else {
                self.quadratic(prev, end, error);
            }
            if fraction < 0.5 {
                self.push(next.toward(prev, fraction), error);
            }
            prev = next;
        }
        self.push(prev, error);
    }

    fn quadratic(&mut self, control: Sample, end: Sample, error: f32) {
        let start = *self.samples.last().unwrap();
        // A quadratic's deviation from its chord at the midpoint is
        // |(a-c)+(b-c)|/4, and drops by 4 with each bisection. Bound work
        // even when a legacy document contains extreme coordinates.
        let bend = (start.at - control.at) + (end.at - control.at);
        let pressure = (start.radius - control.radius) + (end.radius - control.radius);
        let ratio = (bend.norm2() + pressure * pressure) / (16. * error * error);
        if ratio > 1. {
            let steps = ratio.sqrt().sqrt().ceil().min(64.) as usize;
            for k in 1..steps {
                let t = k as f32 / steps as f32;
                self.push(
                    start.toward(control, t).toward(control.toward(end, t), t),
                    error,
                );
            }
        }
        self.push(end, error);
    }

    fn push(&mut self, next: Sample, error: f32) {
        let n = self.samples.len();
        let b = self.samples[n - 1];
        if (b.at - next.at).norm2() <= 1e-12 {
            return;
        }
        if n > 1 {
            let a = self.samples[n - 2];
            let d = next.at - a.at;
            let u = b.at - a.at;
            let len = d.norm2();
            let dot = u.dot(d);
            // Collapse nearly collinear inputs only if their widths agree.
            // Backtracking must keep its turn even on a perfectly straight line.
            if dot > 0. && dot < len {
                let cross = u.x * d.y - u.y * d.x;
                let remaining = error * 0.5 - self.chord_error;
                if remaining >= 0. && cross * cross <= remaining * remaining * len {
                    let deviation = (cross.abs() / len.sqrt())
                        .max((b.radius - a.radius - (next.radius - a.radius) * (dot / len)).abs());
                    // Charge the error to the current chord. Even thousands
                    // of almost straight inputs cannot flatten a gentle arc.
                    if deviation <= remaining {
                        self.chord_error += deviation;
                        self.samples[n - 1] = next;
                        return;
                    }
                }
            }
        }
        self.chord_error = 0.;
        self.samples.push(next);
    }

    pub fn hit(&self, at: Pos, tolerance: f32) -> bool {
        let Some(first) = self.samples.first() else {
            return false;
        };
        if (first.at - at).norm2() <= (first.radius + tolerance).powi(2) {
            return true;
        }
        self.samples.windows(2).any(|s| {
            let (a, b) = (s[0], s[1]);
            // Minimise distance² - radius² for a linearly changing radius.
            let d = b.at - a.at;
            let v = at - a.at;
            let r = a.radius + tolerance;
            let dr = b.radius - a.radius;
            let denom = d.norm2() - dr * dr;
            if denom <= 0. {
                return (b.at - at).norm2() <= (b.radius + tolerance).powi(2) || v.norm2() <= r * r;
            }
            let t = ((v.dot(d) + r * dr) / denom).clamp(0., 1.);
            (v - d * t).norm2() <= (r + t * dr).powi(2)
        })
    }
}
