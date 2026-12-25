use super::pointer::controls;
use super::*;
use std::sync::Arc;

fn outline(a: Pos, b: Pos, color: u32, w: &mut Window) {
    let delta = b.max(a) - a.min(b);
    w.paint_quad(quad(
        rect(a.min(b), delta),
        px(0.),
        rgba((color << 8) | 23),
        px(1.),
        rgb(color),
        BorderStyle::Solid,
    ));
}
fn knob(at: Pos, r: f32, square: bool, accent: u32, pal: Palette, w: &mut Window) {
    w.paint_quad(quad(
        rect(at - p(r, r), p(2. * r, 2. * r)),
        px(if square { 1.5 } else { r }),
        rgb(pal.panel),
        px(1.5),
        rgb(accent),
        BorderStyle::Solid,
    ));
}
fn line(pts: &[Pos], close: bool, tint: u32, w: &mut Window) {
    let mut path = PathBuilder::stroke(px(1.2));
    path.add_polygon(&pts.iter().map(|q| pt(*q)).collect::<Vec<_>>(), close);
    if let Ok(path) = path.build() {
        w.paint_path(path, rgb(tint));
    }
}
fn selection(b: &Value, s: &Canvas, base: Pos, pal: Palette, w: &mut Window) {
    let z = s.camera.zoom;
    let project = |a: Pos| base + a * z;
    let sel = &s.selection;
    let Some((c, k)) = controls(b, sel, z) else {
        return;
    };
    let locked = cm::locked(b, sel);
    let accent = if locked { pal.muted } else { pal.outline[0] };
    if let [i] = sel.as_slice() {
        let el = &b["elements"][*i];
        if matches!(el["type"].as_str(), Some("line" | "arrow")) {
            for knot in cm::points(el) {
                knob(project(knot), 4.8, false, accent, pal, w);
            }
            if !locked {
                for knot in cm::midpoints(el) {
                    knob(project(knot), 3., false, accent, pal, w);
                }
            }
            return;
        }
    }
    let corners = c.map(project);
    line(&corners, true, accent, w);
    if locked {
        return;
    }
    for v in corners {
        knob(v, 4., true, accent, pal, w);
    }
    if cm::can_rotate(b, sel) {
        line(
            &[(corners[0] + corners[1]) * 0.5, project(k)],
            false,
            accent,
            w,
        );
        knob(project(k), 5., false, accent, pal, w);
    }
}
fn preview(b: &Value, base: Pos, z: f32, pal: Palette, w: &mut Window, cx: &mut App) {
    if let Some(src) = Source::from_note(json!({"type":"canvas","board":b}))
        && let Some(Block::Drawing(d)) = src.open().blocks.first()
    {
        let empty = Arc::new(vec![]);
        for item in &d.items {
            if !matches!(item.kind, Kind::Unsupported) {
                draw_item(item, base, z, &empty, pal, w, cx);
            }
        }
    }
}
impl Editor {
    pub(super) fn paint_board(&mut self, bounds: Bounds<Pixels>, w: &mut Window, cx: &mut App) {
        if std::mem::take(&mut self.state_mut().preserve_center) {
            let delta = pos(bounds.center() - self.viewport.center());
            let camera = &mut self.state_mut().camera;
            camera.center = camera.center + delta * (1. / camera.zoom);
        }
        self.viewport = bounds;
        if !self.state().ready {
            self.fit_board();
        }
        self.state_mut().checks.clear();
        self.state_mut().charts.clear();
        let pal = self.pal;
        let z = self.state().camera.zoom;
        let base = self.screen(p(0., 0.));
        let bg = rgb_code(&self.scene()["background"]).unwrap_or(pal.bg);
        w.paint_quad(fill(bounds, rgb(bg)));
        if !self.state().grid_off {
            let mut step = z * 24.;
            while step < 15. {
                step *= 2.;
            }
            while step > 36. {
                step *= 0.5;
            }
            let delta = base - pos(bounds.origin);
            let start = pos(bounds.origin) + p(delta.x.rem_euclid(step), delta.y.rem_euclid(step));
            let ink = if pal.bg == DARK.bg {
                0xffffff18
            } else {
                0x0000001e
            };
            let mut at = start;
            while at.y < f32::from(bounds.bottom()) {
                at.x = start.x;
                while at.x < f32::from(bounds.right()) {
                    w.paint_quad(fill(rect(at, p(1.3, 1.3)), rgba(ink)));
                    at.x += step;
                }
                at.y += step;
            }
        }
        let page = self
            .canvas_page()
            .and_then(|page| match page.document.blocks.first()? {
                Block::Drawing(d) => Some((d.clone(), page.images.clone())),
                _ => None,
            });
        let mut delta = Pos::default();
        let dup = self
            .state()
            .drag
            .as_ref()
            .is_some_and(|g| g.duplicate && g.moved && matches!(g.kind, Motion::Move));
        let mut preview_board = None;
        let mut erased = vec![];
        if let Some(g) = self.state().drag.as_ref() {
            match &g.kind {
                Motion::Erase(indices) => erased = indices.clone(),
                Motion::Move if g.moved => delta = g.at - g.from,
                Motion::Knot(..) | Motion::Resize(..) | Motion::Rotate(..) if g.moved => {
                    // Only the geometry is required to preview a transform.
                    let els = items(self.scene())
                        .iter()
                        .enumerate()
                        .map(|(i, e)| {
                            if !self.state().selection.contains(&i) {
                                return Value::Null;
                            }
                            let mut shape = json!({});
                            for (k, v) in e.as_object().into_iter().flatten() {
                                if !matches!(k.as_str(), "src" | "data" | "cells" | "body" | "text")
                                {
                                    shape[k] = v.clone();
                                }
                            }
                            if e["body"].is_array() {
                                shape["body"] = json!([]);
                            }
                            shape
                        })
                        .collect::<Vec<_>>();
                    let mut b = json!({"version":2,"elements":els});
                    g.apply(&mut b, &self.state().selection);
                    preview_board = Some(b);
                }
                _ => {}
            }
        }
        if let Some((d, images)) = page {
            let exact = d.items.len() == items(self.scene()).len();
            for (i, item) in d.items.iter().enumerate() {
                if exact && erased.contains(&i) {
                    continue;
                }
                if exact && matches!(item.kind, Kind::Chart(_)) {
                    self.state_mut().charts.push(i);
                }
                let chosen = exact && self.state().selection.contains(&i);
                let mut origin = base;
                if chosen {
                    if dup {
                        if matches!(item.kind, Kind::Text) {
                            self.paint_frame(i, None, origin, z, &item.text_images, &images, w, cx);
                        } else {
                            draw_item(item, origin, z, &images, pal, w, cx);
                        }
                    }
                    origin = origin + delta * z;
                }
                if chosen
                    && preview_board.is_some()
                    && !matches!(
                        item.kind,
                        Kind::Image(_) | Kind::Table(_) | Kind::Chart(_) | Kind::Text
                    )
                {
                    continue;
                }
                let preview = preview_board
                    .as_ref()
                    .filter(|_| chosen)
                    .map(|b| &b["elements"][i]);
                if exact && matches!(item.kind, Kind::Text) {
                    self.paint_frame(i, preview, origin, z, &item.text_images, &images, w, cx);
                } else {
                    let pose = preview.map(|e| (xy(e), cm::object_size(e), num(&e["angle"])));
                    crate::document_paint::draw_item_at(item, pose, origin, z, &images, pal, w, cx);
                }
            }
        }
        if self.state().drag.is_none() {
            self.paint_find(base, z, w);
        }
        for (i, overlay) in self.canvas_sheet_overlays(cx) {
            let el = self.object(i);
            let at = base + xy(el) * z;
            let turn =
                crate::rotation::Turn::new(at + cm::object_size(el) * (z * 0.5), num(&el["angle"]));
            overlay.paint(at, turn, z, pal, w, cx);
        }
        if let Some(b) = preview_board {
            let ghost = items(&b)
                .iter()
                .filter(|e| {
                    e.is_object()
                        && !matches!(
                            e["type"].as_str(),
                            Some("image" | "table" | "text" | "chart")
                        )
                })
                .collect::<Vec<_>>();
            if !ghost.is_empty() {
                preview(&json!({"elements":ghost}), base, z, pal, w, cx);
            }
            if !self.is_workbook() {
                selection(&b, self.state(), base, pal, w);
            }
        } else if self.state().editing.is_none() && !self.is_workbook() {
            selection(self.scene(), self.state(), base + delta * z, pal, w);
        }
        let s = self.state();
        if let [i] = s.selection.as_slice()
            && s.tool == Tool::Select
            && !s.space
            && s.editing.is_none()
            && s.chain.is_none()
            && let Some(el) = items(self.scene()).get(*i)
            && el["type"] == "table"
        {
            match s.drag.as_ref().map(|g| &g.kind) {
                None => self.paint_growth(*i, self.screen(xy(el)), z, None, w, cx),
                Some(Motion::Grow(index, h)) if index == i => {
                    self.paint_growth(*i, self.screen(xy(el)), z, Some(*h), w, cx)
                }
                _ => {}
            }
        }
        if let Some((k, pts)) = &self.state().chain {
            let mut pts = pts.clone();
            if let Some(q) = self.state().cursor {
                pts.push(q);
            }
            let mut el = self.styled(k, &pts);
            el["seed"] = 1.into();
            preview(&json!({"elements":[el]}), base, z, pal, w, cx);
            for q in pts {
                knob(base + q * z, 3., false, pal.outline[0], pal, w);
            }
        }
        if let Some(g) = self.state().drag.as_ref() {
            if let Some(x) = g.guides[0] {
                w.paint_quad(fill(
                    rect(
                        p(base.x + x * z, f32::from(bounds.top())),
                        p(1., bounds.size.height.into()),
                    ),
                    rgba((pal.outline[1] << 8) | 130),
                ));
            }
            if let Some(y) = g.guides[1] {
                w.paint_quad(fill(
                    rect(
                        p(f32::from(bounds.left()), base.y + y * z),
                        p(bounds.size.width.into(), 1.),
                    ),
                    rgba((pal.outline[1] << 8) | 130),
                ));
            }
            match &g.kind {
                // The live pen already has world coordinates. Rebuilding the
                // entire JSON drawing per mouse event also used to allocate
                // a new object ID and parse all the samples on every frame.
                Motion::Draw("pen", points, pressures)
                    if g.moved
                        && !matches!(
                            self.state().style["strokeStyle"].as_str(),
                            Some("dashed" | "dotted")
                        ) =>
                {
                    let style = &self.state().style;
                    let width = style["lineWidth"].as_f64().unwrap_or(2.).clamp(0.4, 40.) as f32;
                    let color = rgb_code(&style["stroke"]).unwrap_or(if pal.bg == DARK.bg {
                        0xd4d4d4
                    } else {
                        0x232323
                    });
                    if let Some(path) = videron_map::stroke::brush_path(
                        points,
                        &pressures.profile(),
                        width,
                        base,
                        z,
                    ) {
                        w.paint_path(path, rgb(color));
                    }
                }
                Motion::Draw(kind, points, _) if g.moved => {
                    let mut el = self.styled(kind, points);
                    if *kind == "text" {
                        outline(
                            self.screen(xy(&el)),
                            self.screen(xy(&el) + wh(&el)),
                            pal.outline[0],
                            w,
                        )
                    } else {
                        el["seed"] = 1.into();
                        preview(&json!({"elements":[el]}), base, z, pal, w, cx);
                    }
                }
                Motion::Marquee(_) => {
                    outline(self.screen(g.from), self.screen(g.at), pal.outline[0], w)
                }
                _ => {}
            }
        }
    }
}
