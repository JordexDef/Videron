//! Group selection and hit testing. An explicit ink frame travels with its
//! notes but only automatic frames need a synthetic border.
use super::{FolderMap, Node, Pos, p};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct FrameGroup {
    pub id: u64,
    pub members: Vec<String>,
    /// Explicit shapes and captions in paint order. Empty for an automatic frame.
    pub ink: Vec<u64>,
}
impl FrameGroup {
    pub fn contains(&self, id: &str) -> bool {
        self.members.iter().any(|m| m == id)
    }
    pub(super) fn touches(&self, notes: &HashSet<String>, ink: &HashSet<u64>) -> bool {
        self.members.iter().any(|id| notes.contains(id))
            || self.ink.iter().any(|id| ink.contains(id))
    }
    /// Only automatic frames have a synthetic border and hit area.
    pub fn bounds(&self, nodes: &[Node]) -> Option<(Pos, Pos)> {
        self.bounds_with(nodes, |n| n.r)
    }
    fn bounds_with(&self, nodes: &[Node], radius: impl Fn(&Node) -> f32) -> Option<(Pos, Pos)> {
        if !self.ink.is_empty() {
            return None;
        }
        // Most frames only enclose a couple of notes. Skip a heap allocation
        // for these small sets during hit testing.
        if self.members.len() <= 4 {
            return Self::enclose(nodes.iter().filter(|n| self.contains(&n.id)), radius);
        }
        let ids: HashSet<_> = self.members.iter().collect();
        Self::enclose(nodes.iter().filter(|n| ids.contains(&n.id)), radius)
    }
    fn enclose<'a>(
        members: impl Iterator<Item = &'a Node>,
        radius: impl Fn(&Node) -> f32,
    ) -> Option<(Pos, Pos)> {
        let mut min = p(f32::INFINITY, f32::INFINITY);
        let mut max = min * (-1.);
        for n in members {
            let r = radius(n);
            min = min.min(n.pos - p(r + 34., r + 22.));
            max = max.max(n.pos + p(r + 34., r + 40.));
        }
        min.x.is_finite().then_some((min, max))
    }
}
pub fn expand_selection(map: &mut FolderMap) {
    if map.frames.is_empty() {
        return;
    }
    let selected: HashSet<_> = map
        .scene
        .nodes
        .iter()
        .filter(|n| n.selected)
        .map(|n| n.id.as_str())
        .collect();
    let mut add = HashSet::new();
    for frame in &map.frames {
        if frame.ink.iter().any(|id| map.selected_ink.contains(id))
            || frame
                .members
                .iter()
                .any(|id| selected.contains(id.as_str()))
        {
            add.extend(frame.members.iter().map(String::as_str));
            map.selected_ink.extend(&frame.ink);
        }
    }
    for n in &mut map.scene.nodes {
        n.selected |= add.contains(n.id.as_str());
    }
}
impl FolderMap {
    /// Share a single membership lookup across all automatic frames. Keep
    /// the inexpensive single-frame path for sparse maps with many notes.
    pub fn frame_bounds(&self) -> impl DoubleEndedIterator<Item = (&FrameGroup, Pos, Pos)> {
        self.frame_bounds_with(|n| n.r)
    }

    /// During a style preview the painted border follows the draft. Layout
    /// and pointer hit testing continue to use the committed frame bounds.
    pub fn frame_bounds_with<'a>(
        &'a self,
        radius: impl Fn(&Node) -> f32 + 'a,
    ) -> impl DoubleEndedIterator<Item = (&'a FrameGroup, Pos, Pos)> {
        let nodes = &self.scene.nodes;
        let frames = self.frames.iter().filter(|f| f.ink.is_empty());
        let index = frames
            .clone()
            .nth(1)
            .map(|_| nodes.iter().map(|n| (&n.id, n)).collect::<HashMap<_, _>>());
        frames.filter_map(move |frame| {
            let (lo, hi) = if let Some(by_id) = &index {
                FrameGroup::enclose(
                    frame.members.iter().filter_map(|id| by_id.get(id).copied()),
                    &radius,
                )
            } else {
                frame.bounds_with(nodes, &radius)
            }?;
            Some((frame, lo, hi))
        })
    }
}

pub fn frame_at(map: &FolderMap, at: Pos) -> Option<&FrameGroup> {
    let cam = map.scene.camera;
    map.frame_bounds()
        .rev()
        .find(|&(_, a, b)| {
            let lo = cam.screen(a);
            let hi = cam.screen(b);
            let x = (at.x - (lo.x + hi.x) * 0.5).abs();
            let y = (at.y - lo.y).abs();
            if hi.x - lo.x >= 52. && hi.y - lo.y >= 48. && x <= 20. && y <= 10. {
                return true;
            }
            let inside =
                at.x >= lo.x - 6. && at.x <= hi.x + 6. && at.y >= lo.y - 6. && at.y <= hi.y + 6.;
            inside
                && ((at.x - lo.x)
                    .abs()
                    .min((at.x - hi.x).abs())
                    .min(y)
                    .min((at.y - hi.y).abs())
                    <= 6.)
        })
        .map(|(frame, _, _)| frame)
}

impl super::Board {
    /// Expand any selected member before changing its frame. Returning
    /// false keeps the existing selection, revision and redo path intact.
    pub(super) fn set_group(
        &mut self,
        page: &mut super::Page,
        grouping: bool,
    ) -> super::Result<bool> {
        let ids = page.ids(None)?;
        if grouping && ids.len() + page.selected_ink.len() < 2 {
            return Err("Выберите хотя бы два объекта");
        }
        if grouping
            && page.frames.iter().any(|f| {
                f.members.len() == ids.len()
                    && f.ink.len() == page.selected_ink.len()
                    && f.ink.iter().all(|id| page.selected_ink.contains(id))
                    && f.members.iter().all(|id| page.selected.contains(id))
            })
        {
            return Ok(false);
        }
        page.frames
            .retain(|f| !f.touches(&page.selected, &page.selected_ink));
        if grouping {
            for g in &mut page.grids {
                g.remove(&ids);
            }
            page.frames.push(FrameGroup {
                id: self.allocate(),
                members: ids,
                ink: page
                    .ink
                    .iter()
                    .filter(|i| page.selected_ink.contains(&i.id))
                    .map(|i| i.id)
                    .collect(),
            });
        }
        Ok(true)
    }
}
