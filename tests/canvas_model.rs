use serde_json::{Value, json};
use videron_map::{
    Pos,
    canvas_model::{Command::*, *},
    p,
};

fn near(left: Pos, right: Pos) {
    assert!((left - right).norm2() < 0.0001, "{left:?} != {right:?}");
}
fn board(kinds: &[&str]) -> Value {
    let mut b = json!({"version":1,"elements":[]});
    for (i, &kind) in kinds.iter().enumerate() {
        let start = p(i as f32 * 200., 0.);
        let mut item = new_element(kind, &[start, start + p(100., 50.)]);
        item["tag"] = i.into();
        assert_eq!(append(&mut b, item), Some(i));
    }
    b
}
fn order(b: &Value) -> Vec<usize> {
    b["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["tag"].as_u64().unwrap() as usize)
        .collect()
}

#[test]
fn matching_json_layout_keeps_original_fields() {
    let mut b = board(&["rect", "diamond", "ellipse", "text", "arrow", "line", "pen"]);
    assert_eq!(b["elements"][0]["rounded"], true);
    let rich = new_element("text", &[p(50., 100.)]);
    near(corners(&rich)[2], p(410., 260.));
    assert_eq!(rich["body"][0]["type"], "paragraph");
    let samples = [p(-1., 2.), p(0., 2.), p(-3., 12.), p(40., 12.)];
    let pen = new_element("pen", &samples);
    assert_eq!(pen["strokeProfile"], "freehand");
    for (a, b) in points(&pen).into_iter().zip(samples) {
        near(a, b)
    }
    let i = append(&mut b, pen.clone()).unwrap();
    let j = append(&mut b, pen).unwrap();
    assert_ne!(b["elements"][i]["id"], b["elements"][j]["id"]);
    let mut text = rich;
    text["body"][0] = json!({"type":"paragraph","listStyle":"task-choice","taskState":"done","runs":[{"text":"Поезд"}]});
    text["more"] = json!({"future":{"test":true}});
    let index = append(&mut b, text.clone()).unwrap();
    assert!(translate(&mut b, &[index], p(5., -4.)));
    assert!(rotate(&mut b, &[index], 45.));
    assert_eq!(b["elements"][index]["more"], text["more"]);
    assert_eq!(b["elements"][index]["body"], text["body"]);
}

#[test]
fn rotated_resize_pins_the_opposite_corner_and_respects_aspect() {
    for corner in 0..4 {
        let mut b = board(&["rect"]);
        rotate(&mut b, &[0], 37.);
        let corners0 = corners(&b["elements"][0]);
        let opposite = corners0[(corner + 2) % 4];
        let goal = opposite + (corners0[corner] - opposite) * 1.5;
        assert!(resize(&mut b, &[0], corner, goal, false));
        let corners1 = corners(&b["elements"][0]);
        near(corners1[(corner + 2) % 4], opposite);
        near(corners1[corner], goal);
        assert!(resize(&mut b, &[0], corner, goal + p(31., 2.), true));
        let corners2 = corners(&b["elements"][0]);
        near(corners2[(corner + 2) % 4], opposite);
        assert!(
            ((corners2[1] - corners2[0]).norm2() / (corners2[3] - corners2[0]).norm2() - 4.).abs()
                < 1e-4
        );
    }
    let mut b = board(&["diamond", "rect"]);
    assert!(resize(&mut b, &[0, 1], 2, p(600., 100.), false));
    near(corners(&b["elements"][1])[0], p(400., 0.));
    assert!(rotate(&mut b, &[0, 1], 180.));
    near(corners(&b["elements"][0])[0], p(600., 100.));
    near(corners(&b["elements"][1])[2], p(0., 0.));
}

#[test]
fn rotated_content_roundtrips_geometry_data_and_pointer_coordinates() {
    for mut item in [
        json!({"type":"image","src":"data:image/png;base64,QQ==","w":320,"h":180}),
        json!({"type":"text","body":[{"type":"paragraph","runs":[{"text":"Чекбокс"}]}],"w":360,"h":160}),
        json!({"type":"table","rows":6,"cols":8,"cells":{"B2":"=A1+2"}}),
        json!({"type":"chart","w":388,"h":226,"chartType":"line","range":"B2:D7","tableId":"source"}),
    ] {
        item["x"] = (-347).into();
        item["y"] = 82.into();
        item["angle"] = 32.into();
        let mut b = json!({"version":2,"elements":[item]});
        assert!(can_rotate(&b, &[0]));
        assert!(rotate(&mut b, &[0], -79.));
        let data = serde_json::to_vec(&b).unwrap();
        let saved: Value = serde_json::from_slice(&data).unwrap();
        let e = &saved["elements"][0];
        item["angle"] = (-47_f32).into();
        assert_eq!(*e, item);
        let size = object_size(e);
        near(world_point(e, Pos::default()), corners(e)[0]);
        near(world_point(e, size), corners(e)[2]);
        for at in [p(17., 11.), size * 0.5, size - p(12., 9.), p(-20., 15.)] {
            let world = world_point(e, at);
            near(local_point(e, world), at);
            assert_eq!(hit(&saved, world, 0.), (at.x > 0.).then_some(0));
        }
        let (lo, hi) = bounds(&saved, &[0]).unwrap();
        assert!(marquee(&saved, lo + p(5., 5.), lo).is_empty());
        assert_eq!(marquee(&saved, hi, lo), vec![0]);
        for i in 0..4 {
            let mut resized = saved.clone();
            let fixed = corners(e)[(i + 2) % 4];
            let goal = fixed + (corners(e)[i] - fixed) * 1.5;
            assert!(resize(&mut resized, &[0], i, goal, false));
            let c = corners(&resized["elements"][0]);
            near(c[(i + 2) % 4], fixed);
            near(c[i], goal);
        }
    }
}

#[test]
fn rotated_content_scales_as_a_group_and_locked_items_prevent_rotation() {
    let mut b = board(&["image", "table", "text", "chart"]);
    for (i, angle) in [45., -30., 10., -19.].into_iter().enumerate() {
        assert!(rotate(&mut b, &[i], angle));
    }
    let unchanged = b.clone();
    let sel = [0, 1, 2, 3];
    assert!(can_rotate(&b, &sel));
    let (a, z) = bounds(&b, &sel).unwrap();
    let center = (a + z) * 0.5;
    assert!(rotate(&mut b, &sel, 90.));
    let (anchor, end) = bounds(&b, &sel).unwrap();
    assert!(resize(
        &mut b,
        &sel,
        2,
        anchor + (end - anchor) * 1.25,
        false
    ));
    for i in sel {
        let after = corners(&b["elements"][i]);
        for (pt, goal) in corners(&unchanged["elements"][i]).into_iter().zip(after) {
            let d = pt - center;
            let rotated = center + p(-d.y, d.x);
            near(goal, anchor + (rotated - anchor) * 1.25);
        }
    }
    b["elements"][3]["locked"] = true.into();
    let locked = b.clone();
    assert!(!can_rotate(&b, &sel));
    assert!(!rotate(&mut b, &sel, 15.));
    assert_eq!(b, locked);
}

#[test]
fn tilted_chart_respects_minimum_size_and_reloads_live_series() {
    use videron_map::legacy_content::{Block, Kind, Source};
    let mut b = json!({"version":2,"elements":[
        {"type":"table","id":"source","cells":{"A1":"-6","A2":"=A1*2"}},
        {"type":"chart","tableId":"source","range":"A1:A2","x":540,"y":150,"w":388,"h":226}
    ]});
    assert!(rotate(&mut b, &[1], 38.));
    let fixed = corners(&b["elements"][1])[2];
    assert!(resize(&mut b, &[1], 0, fixed, false));
    let e = &b["elements"][1];
    near(object_size(e), p(185., 125.));
    near(corners(e)[2], fixed);
    for (kind, value) in [("bar", -6.), ("line", 27.)] {
        b["elements"][1]["chartType"] = kind.into();
        b["elements"][0]["cells"]["A1"] = value.to_string().into();
        let doc = Source::from_note(json!({"type":"canvas","board":b}))
            .unwrap()
            .open();
        let Block::Drawing(drawing) = &doc.blocks[0] else {
            panic!("missing drawing")
        };
        let item = &drawing.items[1];
        assert_eq!(item.angle, 38.);
        near(item.size, p(185., 125.));
        near(item.at(p(1., 1.)), fixed);
        let Kind::Chart(chart) = &item.kind else {
            panic!("missing chart")
        };
        assert_eq!(chart.bars, kind == "bar");
        assert_eq!(chart.series[0].1, [Some(value), Some(value * 2.)]);
    }
}

#[test]
fn content_growth_preserves_visible_origin_and_legacy_sheet_sizes() {
    let mut e = json!({"type":"table","angle":90,"x":10,"y":12});
    near(object_size(&e), p(450., 205.));
    let origin = corners(&e)[0];
    near(world_point(&e, p(25., 26.)), origin + p(-26., 25.));
    e["cols"] = 8.into();
    set_size_at(&mut e, p(500., 228.), origin);
    near(object_size(&e), p(606., 228.));
    near(corners(&e)[0], origin);
    let mut frame = json!({"type":"text","w":240,"h":88,"angle":-25,"x":140,"y":12});
    let a = corners(&frame);
    resize_from_origin(&mut frame, p(240., 154.));
    near(corners(&frame)[0], a[0]);
    near(corners(&frame)[1], a[1]);
}

#[test]
fn selection_uses_topmost_painted_shape_and_rotated_edges() {
    let mut b = board(&["rect", "ellipse", "diamond"]);
    translate(&mut b, &[1], p(-200., 0.));
    assert_eq!(hit(&b, p(50., 25.), 0.), Some(1));
    assert_eq!(hit(&b, p(1., 1.), 0.), Some(0));
    assert_eq!(hit(&b, p(402., 2.), 0.), None);
    assert_eq!(hit(&b, p(450., 1.), 0.), Some(2));
    rotate(&mut b, &[2], 90.);
    assert_eq!(hit(&b, p(450., -24.), 0.), Some(2));
    assert_eq!(hit(&b, p(450., -30.), 1.), None);
    assert!(marquee(&b, p(400., 0.), p(500., 60.)).is_empty());
    assert_eq!(marquee(&b, p(500., 60.), p(400., 0.)), vec![2]);
}

#[test]
fn smooth_connector_knot_stays_under_cursor_and_is_pickable_on_the_curve() {
    let mut b = board(&["arrow"]);
    let q = p(70., -80.);
    assert!(move_point(&mut b, 0, 1, q, true));
    near(points(&b["elements"][0])[1], q);
    assert_eq!(b["elements"][0]["smoothPoints"], json!([1]));
    let midpoint = midpoints(&b["elements"][0])[0];
    assert_eq!(hit(&b, midpoint, 0.5), Some(0));
    assert_eq!(hit(&b, p(35., -40.), 0.5), None);
    assert!(move_point(&mut b, 0, 1, p(25., -10.), true));
    assert_eq!(b["elements"][0]["smoothPoints"], json!([1, 2]));
    assert!(remove_point(&mut b, 0, 1));
    assert_eq!(b["elements"][0]["smoothPoints"], json!([1]));
    assert!(!remove_point(&mut b, 0, 0));
    assert!(remove_point(&mut b, 0, 1));
    assert!(b["elements"][0].get("smoothPoints").is_none());
    near(points(&b["elements"][0])[1], p(100., 50.));
}

#[test]
fn arrow_bindings_follow_only_their_own_targets() {
    let mut b = board(&["rect", "ellipse"]);
    let i = append(&mut b, new_element("arrow", &[p(104., 21.), p(199., 24.)])).unwrap();
    assert!(snap_ends(&mut b, i, 14.));
    near(points(&b["elements"][i])[0], p(100., 25.));
    near(points(&b["elements"][i])[1], p(200., 25.));
    assert!(translate(&mut b, &[0], p(-24., 48.)));
    near(points(&b["elements"][i])[0], p(76., 73.));
    near(points(&b["elements"][i])[1], p(200., 25.));
    assert!(rotate(&mut b, &[1], 180.));
    near(points(&b["elements"][i])[1], p(300., 25.));
    let copies = command(&mut b, &[0, 1, i], Duplicate);
    assert_eq!(
        b["elements"][copies[2]]["endBinding"]["id"],
        b["elements"][copies[1]]["id"]
    );
    translate(&mut b, &copies, p(0., 100.));
    near(points(&b["elements"][copies[2]])[1], p(318., 143.));
    near(points(&b["elements"][i])[1], p(300., 25.));
    translate(&mut b, &[i, 0], p(5., 5.));
    assert!(b["elements"][i]["startBinding"].is_object());
    assert!(b["elements"][i].get("endBinding").is_none());
    command(&mut b, &[0], Delete);
    assert!(b["elements"][i - 1].get("startBinding").is_none());
    near(points(&b["elements"][i - 1])[0], p(81., 78.));
}

#[test]
fn layer_order_and_selection_follow_the_same_objects() {
    let mut b = board(&["text", "rect", "arrow", "ellipse"]);
    let selected = command(&mut b, &[2, 0], Forward);
    assert_eq!(selected, vec![1, 3]);
    assert_eq!(order(&b), vec![1, 0, 3, 2]);
    let selected = command(&mut b, &selected, Backward);
    assert_eq!(order(&b), vec![0, 1, 2, 3]);
    let selected = command(&mut b, &selected, Back);
    assert_eq!(selected, vec![0, 1]);
    assert_eq!(order(&b), vec![0, 2, 1, 3]);
    let selected = command(&mut b, &selected, Front);
    assert_eq!(order(&b), vec![1, 3, 0, 2]);
    assert!(command(&mut b, &selected, Delete).is_empty());
    assert_eq!(order(&b), vec![1, 3]);
}

#[test]
fn nested_groups_are_atomic_and_duplicated_with_fresh_group_ids() {
    let mut b = board(&["text", "rect", "arrow", "ellipse"]);
    let inner = command(&mut b, &[0, 2], Group);
    assert_eq!(inner, vec![1, 2]);
    assert_eq!(order(&b), vec![1, 0, 2, 3]);
    assert_eq!(group_members(&b, 2), inner);
    assert!(marquee(&b, p(-10., -10.), p(105., 90.)).is_empty());
    assert_eq!(marquee(&b, p(105., 90.), p(-10., -10.)), inner);
    let before = b.clone();
    command(&mut b, &[1, 3], Group);
    assert_eq!(b, before);
    let outer = command(&mut b, &[1, 2, 3], Group);
    assert_eq!(group_members(&b, 3), vec![1, 2, 3]);
    let copy = command(&mut b, &outer, Duplicate);
    assert_eq!(group_members(&b, 4), copy);
    command(&mut b, &copy, Ungroup);
    assert_eq!(group_members(&b, 4), vec![4, 5]);
    assert_eq!(group_members(&b, 6), vec![6]);
    assert_eq!(group_members(&b, 3), outer);
    command(&mut b, &[5], Delete);
    assert!(b["elements"][4].get("groupIds").is_none());
}

#[test]
fn locked_members_prevent_partial_damage_and_remain_unlockable() {
    let mut b = board(&["rect", "ellipse", "text"]);
    b["elements"][0]["groupId"] = "old".into();
    b["elements"][1]["groupId"] = "old".into();
    assert_eq!(group_members(&b, 1), vec![0, 1]);
    command(&mut b, &[0], Lock);
    let before = b.clone();
    assert_eq!(hit(&b, p(10., 10.), 2.), Some(0));
    assert!(!translate(&mut b, &[0, 1], p(12., 16.)));
    assert!(!rotate(&mut b, &[0], 15.));
    assert!(!resize(&mut b, &[0], 0, p(14., 21.), false));
    command(&mut b, &[0, 1], Delete);
    assert_eq!(b, before);
    assert_eq!(marquee(&b, p(-1., -1.), p(600., 120.)), vec![2]);
    assert_eq!(command(&mut b, &[0, 1, 2], Delete), vec![0, 1]);
    assert_eq!(order(&b), vec![0, 1]);
    command(&mut b, &[0, 1], Lock);
    assert!(translate(&mut b, &[0, 1], p(8., 8.)));
}

#[test]
fn references_skip_literals_and_preserve_byte_offsets() {
    let s = r#"=SUM(Бюджет 1!$A$2;'План ''Проект'''::D4;B3:C4;"'Test'::A7";A2_1)"#;
    let refs = formula_refs(s)
        .into_iter()
        .map(|(range, sheet)| (&s[range], sheet))
        .collect::<Vec<_>>();
    assert_eq!(
        refs,
        vec![
            ("$A$2", Some("Бюджет 1".into())),
            ("D4", Some("План 'Проект'".into())),
            ("B3", None),
            ("C4", None)
        ]
    );
    assert!(formula_refs("A2").is_empty());
}
#[test]
fn table_crud_retargets_only_real_formulas_and_chart_links() {
    let mut b = json!({"version":1,"elements":[]});
    append(
        &mut b,
        json!({"type":"table","name":"План 1","cells":{"A1":"32"}}),
    );
    assert_eq!(b["version"], 2);
    append(
        &mut b,
        json!({"type":"table","name":"Итог","cells":{"A1":"='План 1'::A1+План 1!$B$2","A2":"План 1!B2","A3":"=\"План 1!B2\""}}),
    );
    let source = b["elements"][0]["id"].clone();
    append(&mut b, json!({"type":"chart","tableId":source}));
    assert!(!rename_table(&mut b, 0, "итог"));
    assert!(rename_table(&mut b, 0, "Счёт"));
    assert_eq!(b["elements"][1]["cells"]["A1"], "='Счёт'::A1+'Счёт'::$B$2");
    let copy = command(&mut b, &[0, 1, 2], Duplicate);
    assert_eq!(copy, vec![3, 4, 5]);
    assert_eq!(b["elements"][3]["name"], "Счёт 2");
    assert_eq!(b["elements"][5]["tableId"], b["elements"][3]["id"]);
    assert_eq!(
        b["elements"][4]["cells"]["A1"],
        "='Счёт 2'::A1+'Счёт 2'::$B$2"
    );
    command(&mut b, &[0], Delete);
    assert_eq!(b["elements"][0]["cells"]["A1"], "=#REF!+#REF!");
    assert_eq!(b["elements"][0]["cells"]["A2"], "План 1!B2");
    assert_eq!(b["elements"][0]["cells"]["A3"], "=\"План 1!B2\"");
}

#[test]
fn invalid_requests_leave_scene_unchanged() {
    let mut b = board(&["pen", "line"]);
    let before = b.clone();
    assert!(!translate(&mut b, &[4], p(4., 4.)));
    assert!(!resize(&mut b, &[1], 4, p(8., 1.), true));
    assert!(!move_point(&mut b, 1, 0, p(1., 1.), true));
    assert!(!remove_point(&mut b, 1, usize::MAX));
    command(&mut b, &[usize::MAX], Delete);
    assert_eq!(b, before);
    assert!(append(&mut b, Value::Null).is_none());
}

#[test]
fn go_clipboard_roundtrip_preserves_visible_content_not_unknown_metadata() {
    let mut b = board(&["rect", "diamond", "text", "line", "pen"]);
    command(&mut b, &[0, 1, 2], Group);
    b["elements"][0]["seed"] = 2147483647.into();
    b["elements"][0]["label"] = "Тест".into();
    b["elements"][0]["extra"] = json!({"comment":"not for clipboard"});
    b["elements"][2]["body"][0] = json!({"type":"paragraph","listStyle":"task-choice","taskState":"done","runs":[{"text":"Маяк","bold":true,"color":"#74f891"}]});
    let clip = copy(&b, &[0, 1, 2, 3, 4]).unwrap();
    assert!(clip.starts_with(COPY_PREFIX));
    assert!(!clip.contains("not for clipboard"));
    let ids = paste_clipboard(&mut b, &clip, p(0., 0.), p(1000., 500.), 2.);
    assert_eq!(ids, vec![5, 6, 7, 8, 9]);
    assert_eq!(group_members(&b, 5), vec![5, 6, 7]);
    assert_eq!(b["elements"][7]["body"], b["elements"][2]["body"]);
    assert_eq!(b["elements"][5]["label"], "Тест");
    near(corners(&b["elements"][5])[0], p(9., 9.));
    let center = p(-12000., 0.);
    let ids = paste_clipboard(&mut b, &clip, center, p(1000., 500.), 2.);
    let (a, z) = bounds(&b, &ids).unwrap();
    near((a + z) * 0.5, center);
}

#[test]
fn clipboard_is_atomic_and_rejects_sensitive_or_executable_payloads() {
    let mut b = board(&["ellipse"]);
    let before = b.clone();
    for invalid in [
        json!({"type":"credentials","entries":[{}]}),
        json!({"type":"text","sealed":"private"}),
        json!({"type":"text","body":[{"type":"credentials"}]}),
        json!({"type":"text","body":[{"type":"paragraph","runs":[{"text":"x","href":"javascript:x"}]}]}),
        json!({"type":"text","folderPath":"file:///local"}),
        json!({"type":"image","src":"https://host/image.png"}),
        json!({"type":"image","src":"data:image/svg+xml;base64,YQ=="}),
        json!({"type":"pen","points":[[-5,0],[0,1]]}),
        json!({"type":"table","cells":{"A1":{"password":"x"}}}),
        json!({"type":"rect","x":1000000000}),
    ] {
        let doc = json!({"version":2,"elements":[{"type":"line","points":[[0,0],[1,1]]},invalid]});
        assert!(copy(&doc, &[0, 1]).is_none());
        let clip = format!("{COPY_PREFIX}{doc}");
        assert!(paste_clipboard(&mut b, &clip, p(0., 0.), p(1000., 500.), 1.).is_empty());
        assert_eq!(b, before);
    }
}

#[test]
fn resize_table_keeps_visible_cell_bounds_inside_selection() {
    let mut scene = json!({"version":2,"elements":[{"type":"table","x":10,"y":12,"rows":10,"cols":8,"w":800,"h":400}]});
    assert!(resize(&mut scene, &[0], 0, p(790., 390.), false));
    let c = corners(&scene["elements"][0]);
    near(c[2], p(810., 412.));
    near(c[2] - c[0], p(8. * 72. + 30., 10. * 26. + 57.));
    assert!(!resize(&mut scene, &[0], 0, p(790., 390.), false));
}

#[test]
fn exponents_do_not_become_phantom_addresses() {
    let f = "=1E4+0.36e6+E5";
    let refs = formula_refs(f)
        .into_iter()
        .map(|(r, _)| &f[r])
        .collect::<Vec<_>>();
    assert_eq!(refs, vec!["E5"]);
}
