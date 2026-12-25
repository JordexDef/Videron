//! Choose exactly one active workspace surface, with a map behind an opening editor.
use super::*;

impl MapView {
    pub(super) fn workspace_body(
        &self,
        w: &Window,
        view: Pos,
        effect: map_transition::Effect,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let classic = self.library.profile.is_some();
        if self.editors.current.is_some() && !effect.opening {
            div().into_any_element()
        } else if self.listing() {
            self.list_view(pal, cx)
        } else if self.show_tiles() {
            self.tile_surface(w, pal, cx)
        } else {
            let selection = MapSelection::from_map(&self.maps[self.idx]);
            let surface = self.scene_surface(self.idx, selection.only_note, pal, cx);
            div()
                .when(self.explorer.pane.open, |d| d.rounded_b_xl())
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .bg(rgb(pal.bg))
                .cursor(if self.hand || self.space {
                    CursorStyle::OpenHand
                } else {
                    self.drawing.cursor()
                })
                .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
                .on_mouse_down(MouseButton::Middle, cx.listener(Self::down))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|v, e: &MouseDownEvent, w, cx| {
                        let at = v.relative(e.position, w);
                        if v.idx >= FOLDERS
                            && !v.explorer.routes.open()
                            && (v.stage_click(at, e, w, cx)
                                || v.note_context(at, e, w, cx)
                                || v.map_creation(
                                    at,
                                    pos(e.position),
                                    creation::Trigger::Context,
                                    w,
                                    cx,
                                ))
                        {
                            cx.stop_propagation();
                        }
                    }),
                )
                // The floating pane occludes the root's mouse-move handler.
                .when(self.explorer.pane.open, |g| {
                    g.on_mouse_move(cx.listener(|v, e, w, cx| {
                        v.motion(e, w, cx);
                        cx.stop_propagation();
                    }))
                })
                .on_scroll(cx.listener(Self::scroll))
                .on_pinch(cx.listener(Self::map_pinch))
                .child(surface)
                .children(self.agent_pulses(view, pal, cx))
                .when(classic && self.empty_workspace(), |g| {
                    g.child(self.empty_hint(pal, cx))
                })
                .children(self.grid_overlays(self.idx, view, pal))
                .children(self.markers(self.idx, view, pal))
                .children(self.drop_direction(pal))
                .children(self.folder_focus_ring(view, pal))
                .children(self.route_path(view, pal))
                .children(effect.cue(pal))
                .children(self.hover_metric(view, pal))
                .when(
                    self.idx >= FOLDERS
                        && !self.explorer.routes.open()
                        && self.grid_drag.is_none()
                        && (self.explorer.selection.is_empty()
                            || self.drawing.box_targets.is_some()),
                    |g| g.child(self.board_tools(w, selection, pal, cx)),
                )
                .when(
                    classic
                        && !self.explorer.routes.open()
                        && !self.drawing.open
                        && self.draft.is_none()
                        && self.grid_drag.is_none(),
                    |g| g.child(self.library_tools(selection.total > 0, pal, cx)),
                )
                .when(
                    self.drawing.open
                        && !self.drawing.editing()
                        && self.draft.is_none()
                        && self.grid_drag.is_none(),
                    |g| g.child(self.drawing_bar(view.x, pal, cx)),
                )
                .when(self.drawing.editing(), |g| {
                    g.child(self.caption_panel(view, pal, cx))
                })
                .when(self.leaving_target(), |g| g.child(self.up_target(pal)))
                .children(self.reading_card(view, pal, cx))
                .children(self.quick_button(view, selection.only_note, pal, cx))
                .children(self.route_panel(view, pal, cx))
                .into_any_element()
        }
    }
}
