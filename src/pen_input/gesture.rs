//! Single contact -> two-finger camera -> wait for a fresh down.
//! No synthetic mouse-up on takeover: on the canvas that would commit ink.
use super::{Kind, Phase, Sample};
use videron_map::{Pos, p};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Action {
    Press { cancel_touch: bool },
    Drag,
    Release,
    Cancel,
    Camera { from: Pos, to: Pos, factor: f32 },
}

#[derive(Default)]
pub(super) struct Tracker {
    fingers: Vec<(u32, Pos)>,
    pen: Option<u32>,
    pinching: bool,
}
impl Tracker {
    pub fn active(&self) -> bool {
        self.pen.is_some() || !self.fingers.is_empty()
    }

    pub fn next(&mut self, s: Sample) -> Option<Action> {
        if !s.x.is_finite() || !s.y.is_finite() {
            return None;
        }
        if s.kind == Kind::Pen {
            if s.phase == Phase::Down && self.pen.is_none() {
                let cancel_touch = !self.fingers.is_empty();
                self.fingers.clear();
                self.pinching = false;
                self.pen = Some(s.id);
                return Some(Action::Press { cancel_touch });
            }
            if self.pen != Some(s.id) {
                return None;
            }
            return match s.phase {
                Phase::Down => None,
                Phase::Move => Some(Action::Drag),
                Phase::Up | Phase::Cancel => {
                    self.pen = None;
                    Some(if s.phase == Phase::Up {
                        Action::Release
                    } else {
                        Action::Cancel
                    })
                }
            };
        }
        // A palm must never move the camera under the pen nib.
        if self.pen.is_some() {
            return None;
        }
        let at = p(s.x, s.y);
        let index = self.fingers.iter().position(|&(id, _)| id == s.id);
        match s.phase {
            Phase::Down => {
                if index.is_some() {
                    return None;
                }
                self.fingers.push((s.id, at));
                match self.fingers.len() {
                    1 => Some(Action::Press {
                        cancel_touch: false,
                    }),
                    2 => {
                        self.pinching = true;
                        let center = (self.fingers[0].1 + at) * 0.5;
                        Some(Action::Camera {
                            from: center,
                            to: center,
                            factor: 1.,
                        })
                    }
                    _ => None,
                }
            }
            Phase::Move => {
                let i = index?;
                let prev = std::mem::replace(&mut self.fingers[i].1, at);
                if !self.pinching {
                    return Some(Action::Drag);
                }
                if self.fingers.len() < 2 || i >= 2 || prev == at {
                    return None;
                }
                let other = self.fingers[1 - i].1;
                // At the point where fingers cross, use translation only.
                let a = (prev - other).norm2();
                let b = (at - other).norm2();
                let factor = if a.min(b) >= 16. { (b / a).sqrt() } else { 1. };
                Some(Action::Camera {
                    from: (prev + other) * 0.5,
                    to: (at + other) * 0.5,
                    factor,
                })
            }
            Phase::Cancel | Phase::Up => {
                self.fingers.remove(index?);
                if self.pinching {
                    self.pinching = !self.fingers.is_empty();
                    None
                } else if s.phase == Phase::Cancel {
                    Some(Action::Cancel)
                } else {
                    Some(Action::Release)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Kind, Phase, Sample, Tracker, p};
    fn finger(id: u32, phase: Phase, x: f32) -> Sample {
        Sample {
            id,
            x,
            y: 20.,
            kind: Kind::Touch,
            phase,
            pressure: None,
        }
    }
    #[test]
    fn takeover_keeps_the_world_anchor_under_the_new_center_and_never_releases_ink() {
        let mut t = Tracker::default();
        assert_eq!(
            t.next(finger(1, Phase::Down, 10.)),
            Some(Action::Press {
                cancel_touch: false
            })
        );
        assert_eq!(
            t.next(finger(2, Phase::Down, 50.)),
            Some(Action::Camera {
                from: p(30., 20.),
                to: p(30., 20.),
                factor: 1.
            })
        );
        let mut zoom = 1.;
        let mut translation = p(0., 0.);
        for (i, x) in [(2, 90.), (1, 30.), (2, 110.)] {
            let Some(Action::Camera { from, to, factor }) = t.next(finger(i, Phase::Move, x))
            else {
                panic!()
            };
            zoom *= factor;
            translation = to - (from - translation) * factor;
        }
        assert_eq!(zoom, 2.);
        assert!((translation + p(30., 20.) * zoom - p(70., 20.)).norm2() < 0.001);
        assert!(t.next(finger(2, Phase::Up, 110.)).is_none());
        assert!(t.next(finger(1, Phase::Move, 100.)).is_none());
        assert!(t.next(finger(1, Phase::Up, 100.)).is_none());
        assert!(!t.active());
        assert_eq!(
            t.next(finger(3, Phase::Down, 8.)),
            Some(Action::Press {
                cancel_touch: false
            })
        );
        assert_eq!(t.next(finger(3, Phase::Cancel, 8.)), Some(Action::Cancel));
    }
    #[test]
    fn crossing_and_third_contact_do_not_jump_and_pen_ignores_palm() {
        let mut t = Tracker::default();
        t.next(finger(1, Phase::Down, 20.));
        t.next(finger(2, Phase::Down, 20.));
        assert!(t.next(finger(3, Phase::Down, 500.)).is_none());
        assert!(t.next(finger(3, Phase::Move, 0.)).is_none());
        assert!(matches!(
            t.next(finger(1, Phase::Move, 21.)),
            Some(Action::Camera { factor: 1., .. })
        ));
        let mut stylus = Sample {
            kind: Kind::Pen,
            pressure: Some(0.7),
            ..finger(42, Phase::Down, 10.)
        };
        assert_eq!(t.next(stylus), Some(Action::Press { cancel_touch: true }));
        assert!(t.next(finger(2, Phase::Up, 20.)).is_none());
        assert!(t.next(finger(4, Phase::Down, 100.)).is_none());
        stylus.phase = Phase::Up;
        assert_eq!(t.next(stylus), Some(Action::Release));
        assert!(t.next(stylus).is_none());
        assert!(!t.active());
    }
}
