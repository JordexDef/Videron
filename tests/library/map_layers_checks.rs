// Inspect composited pixels at logical map coordinates. Use a fresh render
// for each assertion group so a previous frame cannot supply stale targets.
struct MapPixels {
    image: image::RgbaImage,
    scale: Pos,
}

impl MapPixels {
    fn read(h: WindowRef, cx: &mut AsyncApp, name: &str) -> Self {
        draw(h, cx);
        h.update(cx, |_, w, _| {
            let image = w.render_to_image().unwrap();
            image.save(format!("output/{name}.png")).unwrap();
            let viewport = w.viewport_size();
            let scale = p(
                image.width() as f32 / f32::from(viewport.width),
                image.height() as f32 / f32::from(viewport.height),
            );
            Self { image, scale }
        })
        .unwrap()
    }

    fn count(&self, center: Pos, half: Pos, ink: u32) -> usize {
        let [_, r, g, b] = ink.to_be_bytes();
        let map = |at: Pos| {
            (
                (at.x * self.scale.x).round() as u32,
                (at.y * self.scale.y).round() as u32,
            )
        };
        let (left, top) = map(center - half);
        let (right, bottom) = map(center + half);
        let mut hits = 0;
        for y in top..bottom {
            for x in left..right {
                let [a, b1, c, _] = self.image.get_pixel(x, y).0;
                hits +=
                    usize::from(a.abs_diff(r) <= 2 && b1.abs_diff(g) <= 2 && c.abs_diff(b) <= 2);
            }
        }
        hits
    }
}

fn layer_map(h: WindowRef, cx: &mut AsyncApp, theme: &str) -> (Pos, Palette) {
    let mid = h
        .update(cx, |v, w, cx| {
            assert_eq!(v.idx, FOLDERS);
            v.dark = Some(theme == "dark");
            v.library.reveal = None;
            v.scene_mut().finish_layout();
            v.scene_mut().camera = Default::default();
            v.focus.focus(w, cx);
            cx.notify();
            v.center(w)
        })
        .unwrap();
    quick_move(h, cx, p(2., 2.));
    (mid, if theme == "dark" { DARK } else { LIGHT })
}

// Reuse the same row gesture and inspect the actual destination paint across
// the tree, list and tiles. All three must keep the original selection intact.
fn row_drag_layers(
    h: WindowRef,
    cx: &mut AsyncApp,
    source: (f32, f32),
    target: (f32, f32),
    folder: &str,
) {
    let (kind, theme, outside, revision) = h
        .update(cx, |v, w, _| {
            let kind = if v.show_tiles() {
                "tiles"
            } else if v.listing() {
                "list"
            } else {
                "tree"
            };
            let theme = if v.dark(w) { "dark" } else { "light" };
            (kind, theme, viewport(w).x + 16., v.board.revision())
        })
        .unwrap();
    let pal = if theme == "dark" { DARK } else { LIGHT };
    let (probe, area, ink, min) = if kind == "tiles" {
        // The large cards have a 152px row pitch. The single-pixel top
        // border changes to green over a valid folder.
        (p(target.0, target.1 - 76.), p(25., 7.), pal.outline[2], 15)
    } else {
        // Clear of the icon, folder title and item count.
        (p(target.0 + 43., target.1), p(16., 5.), pal.highlight, 80)
    };
    let send = |cx: &mut AsyncApp, event| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    };
    let button = MouseButton::Left;
    let pos = |(x, y)| point(px(x), px(y));
    let drag_to = |cx: &mut AsyncApp, at| {
        send(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: pos(at),
                pressed_button: Some(button),
                ..Default::default()
            }),
        );
    };
    let check = |cx: &mut AsyncApp, phase: &str, hot: bool| {
        h.read_with(cx, |v, _| {
            assert_eq!(
                v.drop_folder()
                    .map(|page| v.maps[FOLDERS + page].id.as_str()),
                hot.then_some(folder)
            );
            assert_eq!(v.board.revision(), revision);
        })
        .unwrap();
        let frame = MapPixels::read(h, cx, &format!("row-drag-{kind}-{phase}-{theme}"));
        let pixels = frame.count(probe, area, ink);
        assert_eq!(pixels >= min, hot, "{kind} {phase} {probe:?} {pixels}");
    };
    quick_move(h, cx, p(source.0, source.1));
    send(
        cx,
        PlatformInput::MouseDown(MouseDownEvent {
            position: pos(source),
            button,
            click_count: 1,
            ..Default::default()
        }),
    );
    drag_to(cx, target);
    check(cx, "target", true);
    drag_to(cx, (outside, target.1));
    check(cx, "outside", false);
    drag_to(cx, target);
    check(cx, "back", true);
    press(h, cx, "escape");
    check(cx, "cancel", false);
    send(
        cx,
        PlatformInput::MouseUp(MouseUpEvent {
            position: pos(target),
            button,
            click_count: 1,
            ..Default::default()
        }),
    );
    h.read_with(cx, |v, _| {
        assert_eq!(v.board.revision(), revision);
        assert!(v.explorer.press.is_none() && v.drop_folder().is_none());
    })
    .unwrap();
}

fn zoom_layers(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    let (mid, pal) = layer_map(h, cx, theme);
    let mut previous = 1.;
    let mut close_labels = 0;
    for (name, zoom, pitch) in [
        ("overview", 0.25, 24.),
        ("dense", 0.65, 31.2),
        ("normal", 1., 24.),
        ("close", 1.5, 18.),
        ("return", 0.25, 24.),
    ] {
        camera_action(h, cx, Action::Zoom(zoom / previous));
        previous = zoom;
        let frame = MapPixels::read(h, cx, &format!("map-zoom-{name}-{theme}"));
        let dot = mid - p(12. * pitch, 8. * pitch);
        for offset in [p(0., 0.), p(pitch, 0.), p(0., pitch)] {
            let spot = dot + offset;
            assert!(
                frame.count(spot, p(3., 3.), pal.grid) > 0,
                "missing dot at {spot:?}, {zoom}"
            );
            assert_eq!(
                frame.count(spot + p(pitch * 0.5, 0.), p(3., 3.), pal.grid),
                0
            );
        }
        let (center, radius, caption) = h
            .read_with(cx, |v, _| {
                let scene = v.scene();
                assert_eq!(scene.nodes.len(), 81);
                assert!((scene.camera.zoom - zoom).abs() < 0.001);
                let n = &scene.nodes[0];
                assert_eq!(n.id, "beacon");
                let center = mid + scene.camera.screen(n.pos);
                let radius = scene.radius(n) * zoom;
                assert!((radius - 40. * zoom).abs() < 0.01);
                assert_eq!(scene.hit(center - mid + p(radius + 3., 0.)), Some(0));
                assert_eq!(scene.hit(center - mid + p(radius + 5., 0.)), None);
                let hits = v.label_hits.borrow();
                let captions: Vec<_> = hits.caption_bounds().collect();
                for (i, &(index, lo, hi)) in captions.iter().enumerate() {
                    assert_eq!(hits.hit((lo + hi) * 0.5), Some(index));
                    assert_eq!(hits.hit(lo), Some(index));
                    assert_ne!(hits.hit(hi), Some(index));
                    for &(_, a, b) in &captions[..i] {
                        assert!(hi.x <= a.x || b.x <= lo.x || hi.y <= a.y || b.y <= lo.y);
                    }
                }
                if zoom < 0.58 {
                    assert!(captions.is_empty() && hits.center(0).is_none());
                } else {
                    assert!(hits.center(0).is_some());
                    if name == "dense" {
                        assert!(captions.len() < scene.nodes.len() / 2);
                        close_labels = captions.len();
                    } else {
                        assert!(captions.len() > close_labels);
                    }
                }
                (center, radius, hits.center(0))
            })
            .unwrap();
        // Badge backgrounds follow the two 30° rays. At overview zoom
        // neither the white/charcoal disk nor the caption should remain.
        for side in [-1., 1.] {
            let badge = center + p(side * 0.866_025_4, 0.5) * radius;
            let color = if theme == "light" { 0xffffff } else { 0x252525 };
            let area =
                frame.count(badge, p(13., 13.), color) as f32 / (frame.scale.x * frame.scale.y);
            if zoom < 0.58 {
                assert_eq!(area, 0.);
            } else {
                assert!(area > 20., "missing badge at {badge:?}, {zoom}: {area}");
                if zoom == 1.5 {
                    assert!(area > 125., "badge did not grow: {area}");
                }
                quick_move(h, cx, badge);
                h.read_with(cx, |v, _| assert_eq!(v.label_hits.borrow().hover, Some(0)))
                    .unwrap();
            }
        }
        if let Some(at) = caption {
            click(h, cx, at.x, at.y);
            h.read_with(cx, |v, _| assert!(v.scene().nodes[0].selected))
                .unwrap();
            press(h, cx, "escape");
        }
        quick_move(h, cx, p(2., 2.));
    }
}

fn drag_layers(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
    let (mid, pal) = layer_map(h, cx, theme);
    let (source, folder, seat, outside, revision) = h
        .update(cx, |v, w, _| {
            let map = &v.maps[FOLDERS];
            (
                mid + map.scene.nodes[0].pos,
                mid + map.markers[0].pos,
                mid + map.grids[0].position(0),
                mid + p(v.extent(w).x * 0.5 + 16., 0.),
                v.board.revision(),
            )
        })
        .unwrap();
    let send = |cx: &mut AsyncApp, event| {
        AnyWindowHandle::from(h)
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(h, cx);
    };
    let pt = |a: Pos| point(px(a.x), px(a.y));
    let button = MouseButton::Left;
    let over = |cx: &mut AsyncApp, target| {
        send(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: pt(target),
                pressed_button: Some(button),
                ..Default::default()
            }),
        );
    };
    for (case, target, leave) in [
        ("folder", folder, false),
        ("seat", seat, false),
        ("edge", folder, true),
    ] {
        quick_move(h, cx, source);
        send(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                position: pt(source),
                button,
                click_count: 1,
                ..Default::default()
            }),
        );
        over(cx, target);
        h.read_with(cx, |v, _| {
            assert!(v.draft.is_some() && v.scene().nodes[0].selected);
            assert_eq!(v.board.revision(), revision);
            if target == seat {
                assert_eq!(
                    v.slot_preview(),
                    Some((v.maps[FOLDERS].grids[0].id, &[0][..]))
                );
            } else {
                assert_eq!(v.drop_folder(), Some(v.maps[FOLDERS].markers[0].target));
            }
        })
        .unwrap();
        let delta = target - source;
        let unit = delta * delta.norm2().sqrt().recip();
        let arrow = target - unit * 80.;
        let ink = |frame: &MapPixels| frame.count(arrow, p(8., 8.), pal.highlight);
        let halo = |frame: &MapPixels| {
            if target == seat {
                frame.count(target + p(51., 0.), p(4., 12.), pal.highlight)
            } else {
                frame.count(target + p(20., -16.), p(5., 5.), pal.highlight)
            }
        };
        let before = MapPixels::read(h, cx, &format!("map-drag-{case}-{theme}"));
        assert!(ink(&before) >= 8, "missing arrow at {arrow:?}");
        for side in [-1., 1.] {
            let wing = target - unit * 66. + p(-unit.y, unit.x) * (5. * side);
            assert!(
                before.count(wing, p(3., 3.), pal.highlight) > 0,
                "missing arrowhead at {wing:?}"
            );
        }
        assert!(halo(&before) >= 8, "missing {case} highlight");
        if target == seat {
            assert!(before.count(target + p(25., 0.), p(4., 5.), pal.accent()) >= 4);
        }
        let at = if leave {
            over(cx, outside);
            let denied = MapPixels::read(h, cx, &format!("map-drag-outside-{theme}"));
            assert_eq!((ink(&denied), halo(&denied)), (0, 0));
            h.read_with(cx, |v, _| {
                assert!(
                    v.draft.is_some() && v.drop_folder().is_none() && v.slot_preview().is_none()
                );
            })
            .unwrap();
            outside
        } else {
            target
        };
        press(h, cx, "escape");
        let after = MapPixels::read(h, cx, &format!("map-drag-{case}-cancel-{theme}"));
        assert_eq!((ink(&after), halo(&after)), (0, 0));
        send(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                position: pt(at),
                button,
                click_count: 1,
                ..Default::default()
            }),
        );
        h.read_with(cx, |v, _| {
            assert!(v.draft.is_none() && v.slot_preview().is_none() && v.drop_folder().is_none());
            assert_eq!(v.scene().nodes[0].pos, source - mid);
            assert_eq!(v.board.revision(), revision);
            assert!(!v.board.can_undo() && !v.io.auto.dirty());
        })
        .unwrap();
        press(h, cx, "escape");
    }
}
