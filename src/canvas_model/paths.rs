//! Pen and connector geometry. Points are stored in the element's unrotated
//! unit box, but edits, connector tangents and hit testing use world units.
use super::*;

pub(super) const BINDINGS: [&str; 2] = ["startBinding", "endBinding"];
fn connector(e: &Value) -> bool {
    matches!(e["type"].as_str(), Some("line" | "arrow"))
}

pub fn points(e: &Value) -> Vec<Pos> {
    let f = Frame::of(e);
    let mut pts = e["points"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|pt| {
            let q = p(pt[0].as_f64()? as f32, pt[1].as_f64()? as f32);
            valid(q).then(|| f.at(q))
        })
        .collect::<Vec<_>>();
    if pts.is_empty() && (connector(e) || e["type"] == "pen") {
        pts.extend([f.at(UV[0]), f.at(UV[2])]);
    }
    pts
}

pub(super) fn set_points(e: &mut Value, pts: &[Pos]) {
    let Some((lo, hi)) = extent(pts.iter().copied()) else {
        return;
    };
    let size = (hi - lo).max(p(1., 1.));
    Frame {
        center: lo + size * 0.5,
        size,
        angle: 0.,
    }
    .write(e);
    e["points"] = pts
        .iter()
        .map(|q| json!([(q.x - lo.x) / size.x, (q.y - lo.y) / size.y]))
        .collect();
}

fn smooth(e: &Value) -> impl Iterator<Item = usize> {
    e["smoothPoints"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| usize::try_from(v.as_u64()?).ok())
}
fn update_smooth(e: &mut Value, indices: Vec<usize>) {
    if indices.is_empty() {
        e.as_object_mut().unwrap().remove("smoothPoints");
    } else {
        e["smoothPoints"] = indices.into()
    }
}

pub fn move_point(board: &mut Value, index: usize, knot: usize, target: Pos, insert: bool) -> bool {
    let Some(e) = elements_mut(board).and_then(|items| items.get_mut(index)) else {
        return false;
    };
    if e["locked"] == true || !connector(e) || !valid(target) {
        return false;
    }
    let mut pts = points(e);
    if knot >= pts.len() || insert && knot == 0 {
        return false;
    }
    if insert {
        pts.insert(knot, target);
        let mut indices = smooth(e)
            .filter(|&i| i > 0 && i < pts.len() - 2)
            .map(|i| i + usize::from(i >= knot))
            .collect::<Vec<_>>();
        indices.push(knot);
        indices.sort_unstable();
        update_smooth(e, indices);
    } else {
        if (pts[knot] - target).norm2() < 1e-8 {
            return false;
        }
        pts[knot] = target;
        if knot == 0 || knot == pts.len() - 1 {
            e.as_object_mut()
                .unwrap()
                .remove(BINDINGS[usize::from(knot != 0)]);
        }
    }
    set_points(e, &pts);
    true
}

pub fn remove_point(board: &mut Value, index: usize, knot: usize) -> bool {
    let Some(e) = elements_mut(board).and_then(|items| items.get_mut(index)) else {
        return false;
    };
    if e["locked"] == true || !connector(e) {
        return false;
    }
    let mut pts = points(e);
    if knot == 0 || knot >= pts.len() - 1 {
        return false;
    }
    pts.remove(knot);
    let indices = smooth(e)
        .filter(|&i| i != knot && i > 0 && i < pts.len())
        .map(|i| i - usize::from(i > knot))
        .collect();
    update_smooth(e, indices);
    set_points(e, &pts);
    true
}

fn mix(a: Pos, b: Pos, t: f32) -> Pos {
    a + (b - a) * t
}
fn cubic(a: Pos, b: Pos, c: Pos, d: Pos, t: f32) -> Pos {
    let v = mix(b, c, t);
    mix(mix(mix(a, b, t), v, t), mix(v, mix(c, d, t), t), t)
}
/// Endpoints with optional cubic control handles. Rendering, midpoint
/// handles and picking must follow the same curve.
pub fn connector_segments<'a>(
    pts: &'a [Pos],
    smooth: impl Iterator<Item = usize>,
) -> impl Iterator<Item = (Pos, Option<(Pos, Pos)>, Pos)> + 'a {
    let mut tangent = vec![None; pts.len()];
    for i in smooth {
        if i == 0 || i >= pts.len().saturating_sub(1) {
            continue;
        }
        let a = pts[i] - pts[i - 1];
        let b = pts[i + 1] - pts[i];
        let (u, v) = (a.norm2().sqrt(), b.norm2().sqrt());
        if u > 0. && v > 0. {
            tangent[i] = Some((a * (1. / u) + b * (1. / v)) * (u.min(v) / 6.))
        }
    }
    pts.windows(2).enumerate().map(move |(i, pair)| {
        let (a, b) = (pair[0], pair[1]);
        let handles = match (tangent[i], tangent[i + 1]) {
            (None, None) => None,
            (Some(from), Some(to)) => Some((a + from, b - to)),
            (None, Some(to)) => Some((mix(a, b, 2. / 3.) - to, b - to)),
            (Some(from), None) => Some((a + from, mix(b, a, 2. / 3.) + from)),
        };
        (a, handles, b)
    })
}
pub fn corner_style(e: &Value) -> Option<bool> {
    match e["type"].as_str()? {
        "rect" | "diamond" => Some(e["rounded"] == true),
        "line" | "arrow" if e["points"].as_array()?.len() > 2 => Some(smooth(e).next().is_some()),
        _ => None,
    }
}

/// Preserve line geometry and both bindings. Only interior vertices have tangents.
pub fn set_corner_style(e: &mut Value, rounded: bool) {
    if e["locked"] == true || corner_style(e).is_none() {
        return;
    }
    if connector(e) {
        let n = e["points"].as_array().unwrap().len();
        let indices = if rounded {
            (1..n - 1).collect()
        } else {
            Vec::new()
        };
        update_smooth(e, indices);
    } else {
        e["rounded"] = rounded.into();
    }
}

pub fn midpoints(e: &Value) -> Vec<Pos> {
    let pts = points(e);
    connector_segments(&pts, smooth(e))
        .map(|(a, c, b)| c.map_or_else(|| mix(a, b, 0.5), |(c, d)| cubic(a, c, d, b, 0.5)))
        .collect()
}

fn closest(a: Pos, b: Pos, q: Pos) -> Pos {
    let d = b - a;
    a + d * ((q - a).dot(d) / d.norm2().max(f32::EPSILON)).clamp(0., 1.)
}
pub(super) fn hit_path(e: &Value, q: Pos, tol: f32) -> bool {
    let pts = points(e);
    let near = |a: Pos, b: Pos| (closest(a, b, q) - q).norm2() <= tol * tol;
    if pts.len() == 1 {
        return near(pts[0], pts[0]);
    }
    if !e["smoothPoints"].is_array() {
        return pts.windows(2).any(|p| near(p[0], p[1]));
    }
    connector_segments(&pts, smooth(e)).any(|(a, c, b)| {
        let Some((c, d)) = c else { return near(a, b) };
        let mut prev = a;
        let steps = ((b - a).norm2().sqrt() / tol.max(0.5))
            .sqrt()
            .ceil()
            .clamp(8., 128.) as usize;
        (1..=steps).any(|i| {
            let next = cubic(a, c, d, b, i as f32 / steps as f32);
            let hit = near(prev, next);
            prev = next;
            hit
        })
    })
}

// board-connectors.js uses 12 samples per corner for both rendering and
// sliding anchors. Its halfway sample is also the fixed corner magnet.
fn corner(vertices: [Pos; 4], i: usize, zoom: f32) -> impl Fn(f32) -> Pos {
    let v = vertices[i];
    let approach = |q: Pos| {
        let d = q - v;
        d * (12. * zoom / d.norm2().sqrt().max(f32::EPSILON)).min(0.24)
    };
    let before = approach(vertices[(i + 3) % 4]);
    let after = approach(vertices[(i + 1) % 4]);
    move |t| v + before * ((1. - t) * (1. - t)) + after * (t * t)
}

pub fn rounded_outline(vertices: [Pos; 4], zoom: f32) -> Vec<Pos> {
    let mut outline = Vec::with_capacity(52);
    for i in 0..4 {
        let curve = corner(vertices, i, zoom);
        outline.extend((0..=12).map(|n| curve(n as f32 / 12.)));
    }
    outline
}

#[derive(Clone, Copy)]
enum Shape {
    Ellipse,
    Polygon { diamond: bool, rounded: bool },
}

impl Shape {
    fn of(e: &Value) -> Self {
        if e["type"] == "ellipse" {
            return Self::Ellipse;
        }
        Self::Polygon {
            diamond: e["type"] == "diamond",
            rounded: e["rounded"] == true && matches!(e["type"].as_str(), Some("diamond" | "rect")),
        }
    }

    fn vertices(self) -> [Pos; 4] {
        if matches!(self, Self::Polygon { diamond: true, .. }) {
            [p(0.5, 0.), p(1., 0.5), p(0.5, 1.), p(0., 0.5)]
        } else {
            UV
        }
    }

    fn site(self, size: Pos, i: usize) -> Pos {
        let Self::Polygon { rounded, .. } = self else {
            return ellipse_point(i, 8);
        };
        let vertices = self.vertices();
        let k = i / 2;
        if i % 2 == 1 {
            (vertices[k] + vertices[(k + 1) % 4]) * 0.5
        } else if rounded {
            let at = corner(vertices.map(|v| mul(v, size)), k, 1.)(0.5);
            p(at.x / size.x, at.y / size.y)
        } else {
            vertices[k]
        }
    }

    fn contour(self, frame: Frame) -> Vec<Pos> {
        match self {
            Self::Ellipse => (0..64).map(|i| frame.at(ellipse_point(i, 64))).collect(),
            Self::Polygon { rounded: true, .. } => {
                rounded_outline(self.vertices().map(|v| frame.at(v)), 1.)
            }
            Self::Polygon { rounded: false, .. } => self.vertices().map(|v| frame.at(v)).to_vec(),
        }
    }
}

fn ellipse_point(i: usize, count: usize) -> Pos {
    let (s, c) = (std::f32::consts::TAU * i as f32 / count as f32).sin_cos();
    HALF + p(c, s) * 0.5
}

/// Restore magnetic sites from Excalidraw's relative attachment coordinates.
/// Older scenes store only the arrow's endpoint in world coordinates.
pub(crate) fn import_binding(target: &Value, fixed: Option<Pos>, endpoint: Pos) -> Value {
    let frame = Frame::of(target);
    let uv = fixed.unwrap_or_else(|| frame.relative(endpoint));
    let uv = p(uv.x.clamp(0., 1.), uv.y.clamp(0., 1.));
    let shape = Shape::of(target);
    let mut b = json!({"id":target["id"], "u":uv.x,"v":uv.y});
    if let Some(i) = (0..8).find(|&i| (shape.site(frame.size, i) - uv).norm2() < 1e-12) {
        b["site"] = i.into();
    }
    b
}

fn binding(items: &[Value], q: Pos, tol: f32) -> Option<(Value, Pos)> {
    for e in items.iter().rev() {
        let Some("rect" | "diamond" | "ellipse" | "text" | "image" | "table" | "chart") =
            e["type"].as_str()
        else {
            continue;
        };
        let Some(id) = e["id"].as_str() else { continue };
        let frame = Frame::of(e);
        let uv = frame.relative(q);
        let delta = mul(uv - HALF, frame.size);
        let r = frame.size * 0.5;
        if delta.x.abs() > r.x + tol || delta.y.abs() > r.y + tol {
            continue;
        }
        let shape = Shape::of(e);
        let mut best = None;
        let mut shortest = (tol * 11. / 14.).powi(2);
        for i in 0..8 {
            let uv = shape.site(frame.size, i);
            let d = (frame.at(uv) - q).norm2();
            if d <= shortest {
                shortest = d;
                best = Some((json!({"id":id,"u":uv.x,"v":uv.y,"site":i}), frame.at(uv)));
            }
        }
        if best.is_some() {
            return best;
        }
        let contour = shape.contour(frame);
        let mut inside = true;
        let mut nearest = contour[0];
        let mut prev = *contour.last().unwrap();
        for next in contour {
            let edge = next - prev;
            let v = q - prev;
            inside &= edge.x * v.y - edge.y * v.x >= -1e-6;
            let candidate = closest(prev, next, q);
            if (candidate - q).norm2() < (nearest - q).norm2() {
                nearest = candidate;
            }
            prev = next;
        }
        if inside || (q - nearest).norm2() <= tol * tol {
            let uv = frame.relative(nearest);
            return Some((json!({"id":id,"u":uv.x,"v":uv.y}), nearest));
        }
    }
    None
}

/// Chain creation and final snapping must agree even on rotated shapes.
pub fn can_bind(board: &Value, at: Pos, tolerance: f32) -> bool {
    tolerance >= 0. && binding(elements(board), at, tolerance).is_some()
}

pub fn snap_ends(board: &mut Value, index: usize, tol: f32) -> bool {
    let Some(items) = elements_mut(board) else {
        return false;
    };
    let Some(e) = items.get(index) else {
        return false;
    };
    if !connector(e) || e["locked"] == true || tol < 0. {
        return false;
    }
    let mut pts = points(e);
    let mut changed = false;
    for (key, k) in BINDINGS.into_iter().zip([0, pts.len() - 1]) {
        if items[index][key].is_object() {
            continue;
        }
        if let Some((anchor, pos)) = binding(items, pts[k], tol) {
            items[index][key] = anchor;
            pts[k] = pos;
            changed = true;
        }
    }
    if changed {
        set_points(&mut items[index], &pts);
    }
    changed
}

/// A connector is rebuilt only if an endpoint actually moved. Preserve opaque
/// fields, intermediate bends and the other endpoint's binding.
pub(super) fn refresh_bindings(items: &mut [Value]) {
    if !items
        .iter()
        .any(|e| BINDINGS.iter().any(|k| e[*k].is_object()))
    {
        return;
    }
    let targets = items
        .iter()
        .filter_map(|e| Some((e["id"].as_str()?.to_owned(), (Frame::of(e), Shape::of(e)))))
        .collect::<HashMap<_, _>>();
    for e in items.iter_mut().filter(|e| connector(e)) {
        let mut pts = None;
        for (n, key) in BINDINGS.into_iter().enumerate() {
            let binding = &e[key];
            let Some(id) = binding["id"].as_str() else {
                continue;
            };
            let Some((target, shape)) = targets.get(id) else {
                e.as_object_mut().unwrap().remove(key);
                continue;
            };
            let mut uv = p(num(&binding["u"], 0.5), num(&binding["v"], 0.5));
            if let Some(i @ 0..=7) = binding["site"].as_u64() {
                let magnet = shape.site(target.size, i as usize);
                if (magnet - uv).norm2() > 1e-12 {
                    e[key]["u"] = magnet.x.into();
                    e[key]["v"] = magnet.y.into();
                }
                uv = magnet;
            }
            let dest = target.at(uv);
            let current = pts.get_or_insert_with(|| points(e));
            let k = if n == 0 { 0 } else { current.len() - 1 };
            current[k] = dest;
        }
        if let Some(pts) = pts
            && pts
                .iter()
                .zip(points(e))
                .any(|(a, b)| (*a - b).norm2() > 1e-6)
        {
            set_points(e, &pts);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_parity_chain_finishes_only_at_a_bindable_target_and_keeps_corners() {
        let mut b = json!({"version":2,"elements":[]});
        append(&mut b, new_element("rect", &[p(0., 0.), p(80., 50.)])).unwrap();
        let end = p(-2., 25.);
        assert!(can_bind(&b, end, 10.));
        assert!(!can_bind(&b, end, 1.));
        let path = [p(-155., -70.), p(-100., 40.), p(-65., -15.), end];
        let index = append(&mut b, new_element("arrow", &path)).unwrap();
        assert!(snap_ends(&mut b, index, 10.));
        let el = &mut b["elements"][index];
        let original = el.clone();
        assert_eq!(corner_style(el), Some(false));
        set_corner_style(el, true);
        assert_eq!(el["smoothPoints"], json!([1, 2]));
        assert_eq!(el["endBinding"], original["endBinding"]);
        set_corner_style(el, false);
        assert_eq!(*el, original);
        let mut straight = new_element("line", &[p(0., 0.), end]);
        set_corner_style(&mut straight, true);
        assert_eq!(corner_style(&straight), None);
        let mut locked = json!({"type":"diamond","locked":true});
        set_corner_style(&mut locked, true);
        assert_eq!(corner_style(&locked), Some(false));
    }

    #[test]
    fn rounded_diamond_magnets_follow_the_visible_contour_after_bend_move_and_resize() {
        let mut b = json!({"version":1,"elements":[]});
        for (kind, a, end) in [
            ("rect", p(-260., -36.), p(-160., 36.)),
            ("diamond", p(-55., -55.), p(55., 55.)),
            ("ellipse", p(160., -36.), p(260., 36.)),
            ("arrow", p(55., 0.), p(160., 0.)),
            ("line", p(-160., 0.), p(-55., 0.)),
        ] {
            let i = append(&mut b, new_element(kind, &[a, end])).unwrap();
            if i >= 3 {
                assert!(snap_ends(&mut b, i, 10.));
            }
        }
        let check = |board: &Value| {
            let scene = elements(board);
            let frame = Frame::of(&scene[1]);
            let outline = Shape::of(&scene[1]).contour(frame);
            for (i, key, site, point) in [(3, "startBinding", 2, 0), (4, "endBinding", 6, 1)] {
                let anchor = &scene[i][key];
                assert_eq!(anchor["id"], scene[1]["id"]);
                assert_eq!(anchor["site"], site);
                let path = points(&scene[i]);
                let q = if point == 0 {
                    path[0]
                } else {
                    *path.last().unwrap()
                };
                assert!((q - outline[site / 2 * 13 + 6]).norm2() < 1e-6);
                let uv = p(num(&anchor["u"], 0.), num(&anchor["v"], 0.));
                assert!((q - frame.at(uv)).norm2() < 1e-6);
            }
        };
        check(&b);
        assert!((midpoints(&elements(&b)[4])[0] - p(-107.5, 0.)).norm2() < 9.);
        assert!(move_point(&mut b, 4, 1, p(-107.5, -42.), true));
        let original = b.clone();
        let selected = command(&mut b, &[0, 1, 2, 3, 4], Command::Group);
        let grouped = b.clone();
        let delta = p(26., -25.);
        assert!(translate(&mut b, &selected, delta));
        check(&b);
        for (start, end) in elements(&grouped).iter().zip(elements(&b)) {
            assert!((Frame::of(end).center - Frame::of(start).center - delta).norm2() < 1e-6);
        }
        b = grouped;
        command(&mut b, &selected, Command::Ungroup);
        assert_eq!(b, original);
        assert!(resize(&mut b, &[1], 2, p(90., 8.), false));
        check(&b);
    }
}
