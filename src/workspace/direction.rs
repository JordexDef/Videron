use super::*;

impl MapView {
    pub(crate) fn tracking_workspace_drag(&self, cx: &App) -> bool {
        (self.draft.is_some() || self.explorer.press.is_some())
            && self.editors.current.is_none()
            && !self.shielded()
            && !session::pending(cx)
            && !self.io.blocked()
            && !self.access.menu
    }

    /// The root div stops receiving mouse moves outside the viewport. Keep
    /// the current drag, but clear any pending targets until it comes back.
    pub(crate) fn outside_drag(cx: &mut Context<Self>) -> AnyElement {
        let owner = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                let mut last = w.mouse_position();
                w.on_mouse_event::<MouseMoveEvent>(move |event, phase, w, cx| {
                    if phase != gpui::DispatchPhase::Capture || last == event.position {
                        return;
                    }
                    last = event.position;
                    let size = w.viewport_size();
                    if last.x < px(0.)
                        || last.y < px(0.)
                        || last.x >= size.width
                        || last.y >= size.height
                    {
                        let _ = owner.update(cx, |v, cx| {
                            if v.tracking_workspace_drag(cx) {
                                v.motion(event, w, cx);
                            }
                        });
                    }
                });
            },
        )
        .absolute()
        .size(px(1.))
        .into_any_element()
    }

    /// Keep a short pointer just behind the moving item. A long line across
    /// the diagram could be mistaken for an existing link between notes.
    pub(crate) fn drop_direction(&self, pal: Palette) -> Option<AnyElement> {
        let drag = self.draft.as_ref()?;
        if drag.denied || !drag.moved || self.stage_drop.is_some() {
            return None;
        }
        match drag.target {
            DropAt::Folder(_) => {}
            DropAt::Slot(..) if !drag.seats.is_empty() => {}
            _ => return None,
        }
        let scene = self.scene();
        let motion = drag.delta * scene.camera.zoom;
        let distance = motion.norm2().sqrt();
        let radius = drag
            .leader
            .as_ref()
            .and_then(|id| drag.nodes.iter().find(|(note, _, _)| id == note))
            .and_then(|(_, _, i)| scene.nodes.get(*i))
            .map_or(0., |n| scene.radius(n) * scene.camera.zoom);
        let gap = (radius + 14.).max(60.);
        if !distance.is_finite() || distance < gap + 18. {
            return None;
        }
        let unit = motion * distance.recip();
        let normal = p(-unit.y, unit.x);
        let end = scene.camera.screen(drag.anchor + drag.delta) - unit * gap;
        let length = (distance - gap - 4.).min(40.);
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, _, w, _| {
                    let tip = pos(bounds.center()) + end;
                    let pt = |a: Pos| point(px(a.x), px(a.y));
                    for (width, color) in [(4.5, pal.bg), (2., pal.highlight)] {
                        let mut path = PathBuilder::stroke(px(width));
                        path.move_to(pt(tip - unit * length));
                        path.line_to(pt(tip));
                        path.move_to(pt(tip - unit * 7. + normal * 6.));
                        path.line_to(pt(tip));
                        path.line_to(pt(tip - unit * 7. - normal * 6.));
                        if let Ok(path) = path.build() {
                            w.paint_path(path, rgb(color));
                        }
                    }
                },
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }
}
