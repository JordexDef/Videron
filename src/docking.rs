//! A folder has one live map. Only the viewport changes when its title is
//! docked or its tab is pulled back onto the root map.
use super::*;
use std::collections::HashMap;
use videron_map::floating::{Panel, TITLE};

#[derive(Default)]
pub(super) struct Pane {
    pub open: bool,
    pub drag: Option<Press>,
    // Store committed positions only. Resize and cancelled drags are temporary.
    positions: HashMap<usize, Pos>,
    backdrop_layers: lines::Layers,
}
#[derive(Clone, Copy)]
enum Source {
    Window(Pos),
    Tab(usize),
}
#[derive(Clone, Copy)]
pub(super) struct Press {
    source: Source,
    start: Pos,
    at: Pos,
    moved: bool,
}
impl Press {
    pub fn update(&mut self, at: Pos) {
        self.at = at;
        self.moved |= (at - self.start).norm2() > 25.;
    }
}
impl Pane {
    pub fn moving_tab(&self) -> Option<usize> {
        match self.drag {
            Some(Press {
                source: Source::Tab(i),
                moved: true,
                ..
            }) => Some(i),
            _ => None,
        }
    }

    pub fn moving_window(&self) -> bool {
        matches!(
            self.drag,
            Some(Press {
                source: Source::Window(_),
                moved: true,
                ..
            })
        )
    }
}

impl MapView {
    pub(super) fn map_origin(&self, w: &Window) -> Pos {
        p(self.sidebar(w), self.view_top())
    }
    pub(super) fn panel(&self, w: &Window) -> Option<Panel> {
        let pane = &self.explorer.pane;
        if !pane.open {
            return None;
        }
        let preferred = match pane.drag {
            Some(Press {
                source: Source::Window(origin),
                moved: true,
                start,
                at,
            }) => Some(origin + (at - start)),
            _ => pane.positions.get(&(self.idx - FOLDERS)).copied(),
        };
        Some(Panel::place(self.map_size(w), preferred))
    }

    pub(super) fn change_presentation(&mut self, page: usize, slot: Option<usize>) {
        if page == 0 || !self.explorer.index.contains(page) {
            return;
        }
        let nav = &mut self.explorer;
        nav.tabs.retain(|t| t != &Tab::Folder(page));
        if let Some(i) = slot {
            nav.tabs.insert(i.min(nav.tabs.len()), Tab::Folder(page));
        } else {
            nav.list = false;
        }
        let floating = slot.is_none();
        if self.idx != FOLDERS + page {
            self.navigate_in(FOLDERS + page, None, floating);
        } else {
            nav.pane.open = floating;
            self.preview = None;
            self.sync_explorer(true);
            *self.label_hits.borrow_mut() = LabelHits::default();
        }
        self.rebuild_path();
    }

    pub(super) fn press_pane(
        &mut self,
        tab: Option<usize>,
        at: Pos,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer.naming.is_some() {
            return;
        }
        if self.drawing.editing() {
            self.end_caption(true, w, cx);
        }
        self.cancel_drag();
        if tab.is_none() {
            self.focus.focus(w, cx);
            self.preview = None;
        }
        self.clear_hover(cx);
        self.explorer.hover = None;
        let source = if let Some(id) = tab {
            Source::Tab(id)
        } else if let Some(panel) = self.panel(w) {
            Source::Window(panel.origin)
        } else {
            return;
        };
        self.explorer.pane.drag = Some(Press {
            source,
            start: at,
            at,
            moved: false,
        });
        cx.stop_propagation();
        cx.notify();
    }

    // Request frames only while a pointer at the edge can scroll further.
    pub(super) fn scroll_tabs_during_drag(&self, w: &Window) {
        let nav = &self.explorer;
        let Some(d) = nav
            .pane
            .drag
            .filter(|d| d.moved && (0. ..HEADER).contains(&d.at.y))
        else {
            return;
        };
        let scroll = &nav.tab_scroll;
        if nav.tabs.is_empty() || scroll.max_offset().x <= px(0.) {
            return;
        }
        let b = scroll.bounds();
        let x = px(d.at.x);
        let step = if x <= b.left() + px(20.) {
            px(7.)
        } else if x >= b.right() - px(20.) {
            px(-7.)
        } else {
            return;
        };
        let offset = scroll.offset();
        let next = (offset.x + step).clamp(-scroll.max_offset().x, px(0.));
        if next != offset.x {
            scroll.set_offset(point(next, offset.y));
            w.request_animation_frame();
        }
    }

    // Child bounds are in window coordinates before the horizontal scroll.
    pub(super) fn dock_slot(&self, w: &Window) -> Option<usize> {
        let drag = self.explorer.pane.drag.filter(|d| d.moved)?;
        if !(0. ..HEADER).contains(&drag.at.y) || !(0. ..viewport(w).x).contains(&drag.at.x) {
            return None;
        }
        let scroll = &self.explorer.tab_scroll;
        let x = px(drag.at.x) - scroll.offset().x;
        Some(
            (0..self.explorer.tabs.len())
                .find(|&i| scroll.bounds_for_item(i).is_some_and(|b| x < b.center().x))
                .unwrap_or(self.explorer.tabs.len()),
        )
    }
    fn detach_preview(&self, w: &Window) -> Option<(usize, Panel)> {
        let Press {
            source: Source::Tab(id),
            at,
            moved: true,
            ..
        } = self.explorer.pane.drag?
        else {
            return None;
        };
        let local = at - self.map_origin(w);
        let size = self.map_size(w);
        if local.x < 0. || local.x >= size.x || local.y < 0. || local.y >= size.y {
            return None;
        }
        let Tab::Folder(page) = self.explorer.tabs.get(id)? else {
            return None;
        };
        Some((*page, Panel::under_pointer(size, local)))
    }
    pub(super) fn release_pane(&mut self, at: Pos, w: &mut Window, cx: &mut Context<Self>) {
        let Some(press) = self.explorer.pane.drag.as_mut() else {
            return;
        };
        press.update(at);
        let d = *press;
        let slot = self.dock_slot(w);
        let panel = self.panel(w);
        let detach = self.detach_preview(w);
        self.explorer.pane.drag = None;
        let here = self.idx - FOLDERS;
        let action = match d.source {
            Source::Window(_) if !d.moved => None,
            Source::Window(_) => {
                if let Some(i) = slot {
                    Some(Browse::Dock(here, i))
                } else {
                    if at.x >= 0.
                        && at.x < viewport(w).x
                        && at.y >= HEADER
                        && at.y < f32::from(w.viewport_size().height)
                        && let Some(panel) = panel
                    {
                        self.explorer.pane.positions.insert(here, panel.origin);
                    }
                    None
                }
            }
            Source::Tab(slot) if !d.moved => Some(Browse::OpenTab(slot)),
            Source::Tab(old) => {
                if let Some((id, panel)) = detach {
                    self.explorer.pane.positions.insert(id, panel.origin);
                    Some(Browse::Float(id))
                } else {
                    // Insertion is measured before the source tab is removed.
                    if let Some(slot) = slot
                        && old < self.explorer.tabs.len()
                    {
                        let i = slot - usize::from(slot > old);
                        self.explorer.reorder_tab(old, i);
                    }
                    None
                }
            }
        };
        if let Some(a) = action {
            self.act(Action::Browse(a), w, cx);
        }
        if let Source::Tab(page) = d.source
            && !d.moved
            && matches!(self.explorer.tabs.get(page), Some(Tab::Folder(_)))
        {
            self.focus_tab(page, w, cx);
        }
        cx.notify();
    }

    // Both native and GPUI pinch paths clear map and tree hover in
    // map_multitouch. Block retained hover during drags and camera flights.
    fn allow_title_drift(&self) -> bool {
        self.drawing.choosing()
            && !self.drawing.active()
            && !self.hand
            && !self.space
            && self.draft.is_none()
            && self.grid_drag.is_none()
            && self.explorer.pane.drag.is_none()
            && self.explorer.press.is_none()
            && !self.scene().active()
            && !self.scene().settling()
            && !self.explorer.routes.flying()
            && !self.transition.visiting()
            && self.preview.is_none()
            && !self.io.blocked()
    }

    // Keep input hit regions and cached line layers isolated between the two canvases.
    pub(super) fn scene_surface(
        &self,
        idx: usize,
        only_note: Option<usize>,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let entity = cx.entity();
        canvas(
            move |bounds, _, cx| {
                let v = entity.read(cx);
                let live = idx == v.idx;
                let (hits, layers) = if live {
                    (v.label_hits.clone(), v.layers.clone())
                } else {
                    (Rc::default(), v.explorer.pane.backdrop_layers.clone())
                };
                v.reserve_markers(idx, bounds, &mut hits.borrow_mut());
                let resizing = v
                    .grid_drag
                    .as_ref()
                    .filter(|_| live)
                    .and_then(|d| d.preview.as_ref());
                let style = v.style_preview();
                let board = board_paint::BoardPaint::prepare(
                    &v.maps[idx],
                    bounds,
                    if live { v.visible_grid() } else { None },
                    if live { v.slot_preview() } else { None },
                    resizing.map(|p| &p.grid),
                    style,
                );
                board.reserve(&mut hits.borrow_mut().reserved);
                let overview_zoom = (live
                    && v.maps[idx].selected_ink.is_empty()
                    && v.maps[idx].grids.is_empty()
                    && v.grid_drag.is_none()
                    && !v.drawing.active()
                    && !v.explorer.routes.open())
                .then_some(v.zoom_frame.closer);
                Frame::prepare(
                    &v.maps[idx].scene,
                    |id| v.visible_private_caption(id, cx),
                    resizing,
                    style,
                    board,
                    v.ink_layer(idx),
                    bounds,
                    pal,
                    crate::draw::Connections::for_page(v.lines_visible(idx), idx > FOLDERS),
                    v.connect
                        .as_ref()
                        .filter(|_| live)
                        .and_then(|c| c.source.as_deref()),
                    v.labels,
                    v.grid,
                    if live { v.explorer.paired_note() } else { None },
                    only_note,
                    live && v.allow_title_drift(),
                    overview_zoom,
                    layers,
                    hits,
                    |index| v.map_search_match(idx, index),
                    &v.metrics,
                )
            },
            Frame::paint,
        )
        .size_full()
    }
    fn pane_title(
        &self,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let moving = self.explorer.pane.moving_window();
        let docking = self.dock_slot(w).is_some() && moving;
        let page = self.idx - FOLDERS;
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(px(TITLE))
            .rounded_t_xl()
            .px_2()
            .bg(rgb(if docking { pal.active } else { pal.panel }))
            .border_b_1()
            .border_color(rgb(pal.line))
            .child(
                div()
                    .id("pane-title")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .gap_2()
                    .px_1()
                    .cursor(if moving {
                        CursorStyle::ClosedHand
                    } else {
                        CursorStyle::OpenHand
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, e: &MouseDownEvent, w, cx| {
                            v.press_pane(None, pos(e.position), w, cx)
                        }),
                    )
                    .child(
                        div()
                            .text_size(px(17.))
                            .text_color(rgb(pal.muted))
                            .child("⠿"),
                    )
                    .child(explorer::icon(true, pal.highlight))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .child(self.maps[self.idx].title.clone()),
                    ),
            )
            .when(moving, |d| {
                d.child(
                    div()
                        .px_3()
                        .flex_shrink_0()
                        .text_color(rgb(pal.highlight))
                        .child(crate::tr(if docking {
                            "Отпустите, чтобы закрепить"
                        } else {
                            "↑  В шапку для закрепления"
                        })),
                )
            })
            .when(!moving, |d| {
                d.when(self.io.store.is_some(), |d| {
                    d.child(button(
                        "pane-files",
                        "+ Файлы",
                        Action::AddFiles,
                        false,
                        pal,
                        cx,
                    ))
                })
                .child(button(
                    "pane-dock",
                    "Во вкладку",
                    Action::Browse(Browse::Dock(page, self.explorer.tabs.len())),
                    false,
                    pal,
                    cx,
                ))
                .child(split(pal))
                .child(button(
                    "pane-close",
                    "×",
                    Action::Browse(Browse::Dismiss),
                    false,
                    pal,
                    cx,
                ))
            })
    }
    pub(super) fn folder_surface(
        &self,
        body: AnyElement,
        pal: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let preview = self.detach_preview(w);
        let pane = self.panel(w);
        if pane.is_none() && preview.is_none() {
            return body;
        }
        let host = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .overflow_hidden()
            .bg(rgb(pal.bg));
        let base = if let Some(panel) = pane {
            let alpha = self.transition.folder_opacity();
            host.child(
                div()
                    .relative()
                    .size_full()
                    .overflow_hidden()
                    .child(self.scene_surface(FOLDERS, None, pal, cx))
                    .children(self.grid_overlays(FOLDERS, self.map_size(w), pal))
                    .children(self.markers(FOLDERS, self.map_size(w), pal))
                    .child(
                        div()
                            .id("backdrop")
                            .absolute()
                            .inset_0()
                            .opacity(alpha)
                            .bg(rgba((pal.bg << 8) | 0x40))
                            .on_click(cx.listener(|v, e: &ClickEvent, w, cx| {
                                let at = pos(e.position()) - v.map_origin(w) - v.map_size(w) * 0.5;
                                let target = workspace::marker_at(&v.maps[FOLDERS], at, None);
                                v.act(Action::Browse(Browse::Dismiss), w, cx);
                                if let Some(page) = target {
                                    v.act(Action::EnterFolder(page + FOLDERS), w, cx);
                                }
                            })),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(panel.origin.x))
                    .top(px(panel.origin.y))
                    .w(px(panel.size.x))
                    .h(px(panel.size.y))
                    .occlude()
                    // This pane owns the mouse-up hitbox. The root still
                    // tracks external drags above all panes for feedback.
                    .on_drop(cx.listener(Self::drop_workspace_file))
                    .opacity(alpha)
                    .flex()
                    .flex_col()
                    .rounded_xl()
                    .shadow_lg()
                    .overflow_hidden()
                    .bg(rgb(pal.bg))
                    .child(self.pane_title(w, pal, cx))
                    .child(body)
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded_xl()
                            .border_1()
                            .border_color(rgb(if self.explorer.pane.moving_window() {
                                pal.highlight
                            } else {
                                pal.line
                            })),
                    ),
            )
        } else {
            host.child(body)
        };
        base.when_some(preview, |d, (id, panel)| {
            d.child(
                div()
                    .absolute()
                    .left(px(panel.origin.x))
                    .top(px(panel.origin.y))
                    .w(px(panel.size.x))
                    .h(px(panel.size.y))
                    .rounded_xl()
                    .bg(rgba((pal.active << 8) | 0x99))
                    .border_2()
                    .border_color(rgb(pal.highlight))
                    .cursor(CursorStyle::ClosedHand)
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .px_4()
                            .h(px(TITLE))
                            .rounded_t_xl()
                            .bg(rgb(pal.active))
                            .text_color(rgb(pal.highlight))
                            .child(explorer::icon(true, pal.highlight))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(self.maps[FOLDERS + id].title.clone()),
                            )
                            .child(crate::tr("·  Открыть поверх карты")),
                    ),
            )
        })
        .into_any_element()
    }
}
