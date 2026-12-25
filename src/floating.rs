//! Floating folder coordinates are relative to the map area after the sidebar and navigation.
use crate::{Pos, p};

pub const TITLE: f32 = 42.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    pub origin: Pos,
    pub size: Pos,
}

impl Panel {
    /// Constrain a saved position for this viewport without modifying the saved preference.
    pub fn place(available: Pos, preferred: Option<Pos>) -> Self {
        let available = available.max(Pos::default());
        let size = p(
            (available.x * 0.72).round().clamp(560., 760.),
            (available.y * 0.84).round().clamp(360., 580.),
        )
        .min(available);
        let travel = available - size;
        let origin = preferred
            .unwrap_or_else(|| {
                let inset = (travel * 0.5).min(p(16., 16.));
                p(travel.x - inset.x, inset.y)
            })
            .max(Pos::default())
            .min(travel);
        Self { origin, size }
    }

    /// Keep the pointer over the grabbable title when pulling a tab onto the map.
    pub fn under_pointer(available: Pos, at: Pos) -> Self {
        Self::place(available, Some(at - p(100., TITLE * 0.5)))
    }

    pub fn body_size(self) -> Pos {
        p(self.size.x, (self.size.y - TITLE).max(0.))
    }

    pub fn body_center(self) -> Pos {
        self.origin + self.size - self.body_size() * 0.5
    }
}
