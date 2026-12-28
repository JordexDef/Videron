//! A timed GPUI sprite is advanced by the compositor. A live agent does
//! not cause us to relayout the tree or rebuild a large map on every pulse.
use super::*;
use std::time::Duration;

const RING: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="50" cy="50" r="48" stroke="black" stroke-width="2.4" fill="none"/></svg>"#;
const FINE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="50" cy="50" r="48" stroke="black" stroke-width="1.2" fill="none"/></svg>"#;

fn visible(half: Pos, at: Pos, radius: f32, zoom: f32) -> bool {
    if radius <= 7. || zoom < 0.22 {
        return false;
    }
    // A symbol can be in the caption overscan but entirely off the map.
    let near = p((at.x.abs() - half.x).max(0.), (at.y.abs() - half.y).max(0.));
    near.norm2() < radius * radius
}

impl MapView {
    fn pulse_positions(&self, view: Pos, cx: &App) -> Vec<(Pos, f32)> {
        let Some(root) = self.live_agent_root(cx) else {
            return vec![];
        };
        let Some(page) = self.idx.checked_sub(FOLDERS) else {
            return vec![];
        };
        if self.editors.current.is_some()
            || self.listing()
            || self.show_tiles()
            || self.archive.version.is_some()
        {
            return vec![];
        }
        let scene = self.scene();
        let zoom = scene.camera.zoom;
        let half = view * 0.5;
        let style = self.style_preview();
        let resize = self.grid_drag.as_ref().and_then(|d| d.preview.as_ref());
        self.metrics
            .tasks
            .working_nodes(root, page, scene)
            .filter_map(|n| {
                let (pos, radius) = resize
                    .and_then(|grid| grid.project(n))
                    .unwrap_or_else(|| style.project(scene, n));
                let at = scene.camera.screen(pos);
                let r = radius * zoom;
                visible(half, at, r, zoom).then_some((half + at, r))
            })
            .collect()
    }

    pub(crate) fn agent_pulses(
        &self,
        view: Pos,
        pal: Palette,
        cx: &App,
    ) -> impl Iterator<Item = Svg> + use<> {
        let positions = self.pulse_positions(view, cx);
        let reduced = !positions.is_empty() && self.reduced_motion(cx);
        positions.into_iter().map(move |(at, r)| {
            // Quantise the backing SVG to a few sizes so zooming doesn't
            // fill the sprite atlas with a new mask at every camera step.
            let diameter = (2. * r + 8.) / 0.96;
            let side = (diameter.ceil() as u32).clamp(32, 512).next_power_of_two() as f32;
            let scale = diameter / side;
            let ring = svg()
                .absolute()
                .left(px(at.x - side * 0.5))
                .top(px(at.y - side * 0.5))
                .size(px(side))
                .text_color(rgb(pal.outline[1]))
                .data(if diameter > 110. { FINE } else { RING });
            let pose = Transformation::scale(size(scale, scale));
            if reduced {
                return ring.with_transformation(pose.with_alpha(0.72));
            }
            let peak = scale * 1.09;
            let motion = TimedTransformation::new(Duration::from_millis(1800))
                .from(pose.with_alpha(0.34))
                .to(Transformation::scale(size(peak, peak)).with_alpha(0.86))
                .alternate()
                .with_easing(Easing::EaseInOut)
                .with_max_fps(30.);
            ring.with_timed_transformation(motion)
        })
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn visible_agent_pulses(&self, w: &Window, cx: &App) -> usize {
        self.pulse_positions(self.extent(w), cx).len()
    }
}

#[cfg(test)]
mod tests {
    use super::{p, visible};
    #[test]
    fn no_animation_for_tiny_symbols_caption_overscan_or_outside_a_corner() {
        let half = p(100., 50.);
        assert!(!visible(half, p(0., 0.), 7., 1.));
        assert!(!visible(half, p(0., 0.), 12., 0.219));
        assert!(visible(half, p(0., 0.), 7.1, 0.22));
        assert!(!visible(half, p(109., 59.), 10., 1.));
        assert!(!visible(half, p(120., 10.), 10., 1.));
        assert!(visible(half, p(107., 56.), 10., 1.));
    }
}
