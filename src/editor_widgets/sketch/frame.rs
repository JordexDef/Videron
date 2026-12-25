//! Geometry shared by pointer dragging, the resize handle and keyboard input.
//! The Go frame includes the toolbar and the outer border. Viewing an oversized
//! frame in a narrower window clamps the projection only, never the record.
use super::*;

pub(super) const CHROME: f32 = 34.;

pub(super) fn constrained(size: Pos, limit: f32) -> Pos {
    let width = limit.floor().max(1.);
    p(
        size.x.round().clamp(240f32.min(width), width),
        size.y.round().clamp(185., 2400.),
    )
}

pub(super) fn measure(
    block: &Value,
    drawing: Option<&Drawing>,
    limit: f32,
    preview: Option<Pos>,
) -> Pos {
    if let Some(size) = preview {
        return constrained(size, limit);
    }
    let frame = &block["frame"];
    let width = frame["width"].as_f64().map_or(limit, |n| n as f32);
    let mut size = constrained(p(width, 185.), limit);
    let view = Viewport::fit(drawing, (size.x - 2.).max(1.));
    size.y = frame["height"]
        .as_f64()
        .map_or(view.extent.y * view.scale + CHROME, |n| n as f32);
    constrained(size, limit)
}

pub(super) fn resized(block: &Value, start: Pos, size: Pos) -> Option<Value> {
    if start == size {
        return None;
    }
    let mut next = block.clone();
    if !next["frame"].is_object() {
        next["frame"] = json!({});
    }
    next["frame"]["width"] = (size.x as u32).into();
    next["frame"]["height"] = (size.y as u32).into();
    Some(next)
}

#[derive(Clone, Copy)]
pub(super) struct Resize {
    pub(super) start: Point<Pixels>,
    pub(super) initial: Pos,
    pub(super) current: Pos,
}
impl Resize {
    pub(super) fn update(&mut self, to: Point<Pixels>, limit: f32) {
        self.current = constrained(self.initial + pos(to - self.start), limit);
    }
}

#[derive(Clone, Copy)]
pub(super) struct Move {
    pub(super) start: Point<Pixels>,
    pub(super) scale: f32,
    pub(super) shift: Pos,
}
impl Move {
    pub(super) fn update(&mut self, to: Point<Pixels>) {
        let d = pos(to - self.start);
        self.shift = if d.norm2() < 9. {
            Pos::default()
        } else {
            d * (1. / self.scale)
        };
    }
}

// Camera changes are session state. The wheel anchor is in physical viewport
// coordinates so text scrolling and screen position never leak into the board.
#[derive(Clone, Copy)]
pub(super) struct Lens {
    pub(super) row: usize,
    origin: Pos,
    scale: f32,
}
impl Viewport {
    pub(super) fn window(d: Option<&Drawing>, size: Pos, lens: Option<Lens>) -> Self {
        let screen = p((size.x - 2.).max(1.), size.y - CHROME);
        if let Some(lens) = lens {
            return Self {
                origin: lens.origin,
                scale: lens.scale,
                extent: screen * (1. / lens.scale),
            };
        }
        let base = Self::fit(d, screen.x);
        let scale = base.scale.min(screen.y / base.extent.y);
        let extent = screen * (1. / scale);
        let origin = base.origin - (extent - base.extent) * 0.5;
        Self {
            origin,
            scale,
            extent,
        }
    }

    pub(super) fn wheel(self, row: usize, local: Pos, delta: f32) -> Lens {
        let scale = (self.scale * (delta.clamp(-480., 480.) * 0.00165).exp()).clamp(0.000001, 8.);
        let origin = self.origin + local * (1. / self.scale - 1. / scale);
        Lens { row, origin, scale }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn inline_frame_clamps_without_changing_the_stored_width_on_open() {
        let block = json!({"type":"drawing","frame":{"width":970,"height":1200,"later":true},"board":{"background":"#aabbcc"}});
        let narrow = measure(&block, None, 187.9, None);
        assert_eq!(narrow, p(187., 1200.));
        assert!(resized(&block, narrow, narrow).is_none());
        assert_eq!(measure(&block, None, 1050., None), p(970., 1200.));
        let next = resized(&block, narrow, p(261., 240.)).unwrap();
        assert_eq!(
            next["frame"],
            json!({"width":261,"height":240,"later":true})
        );
        assert_eq!(next["board"], block["board"]);
        assert_eq!(constrained(p(-14., 3.), 970.), p(240., 185.));
        assert_eq!(constrained(p(1200., 5000.), 970.), p(970., 2400.));
    }
    #[test]
    fn inline_wheel_and_drag_keep_the_same_anchor_at_two_scales() {
        let size = p(650., 375.);
        let first = Viewport::window(None, size, None);
        let cursor = p(139., 51.);
        let zoom = first.wheel(4, cursor, 220.);
        let after = Viewport::window(None, size, Some(zoom));
        let world = |v: Viewport| v.origin + cursor * (1. / v.scale);
        assert!((world(first) - world(after)).norm2() < 0.0001);
        assert!(after.scale > first.scale);
        for scale in [first.scale, after.scale] {
            let mut drag = Move {
                start: Point::default(),
                scale,
                shift: Pos::default(),
            };
            drag.update(point(px(2.), px(1.)));
            assert_eq!(drag.shift, Pos::default());
            drag.update(point(px(30.), px(-10.)));
            assert!((drag.shift * scale - p(30., -10.)).norm2() < 0.001);
        }
    }
}
