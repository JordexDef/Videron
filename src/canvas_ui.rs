use super::*;
fn glyph(k: Tool, c: u32) -> AnyElement {
    match k {
        Tool::Select => icon(Icon::Select, c).into_any_element(),
        Tool::Hand => icon(Icon::Hand, c).into_any_element(),
        Tool::Table => icon(Icon::Grid, c).into_any_element(),
        Tool::Draw("pen") => icon(Icon::Pen, c).into_any_element(),
        Tool::Draw("text") => div()
            .text_size(px(17.))
            .font_weight(FontWeight::MEDIUM)
            .child("T")
            .into_any_element(),
        _ => canvas(
            |_, _, _| (),
            move |r, _, w, _| {
                let at = |x, y| r.origin + point(px(x), px(y));
                let mut path = PathBuilder::stroke(px(1.35));
                match k {
                    Tool::Draw("ellipse") => {
                        let radii = point(px(6.6), px(6.6));
                        path.move_to(at(1.4, 8.));
                        path.arc_to(radii, px(0.), false, true, at(14.6, 8.));
                        path.arc_to(radii, px(0.), false, true, at(1.4, 8.));
                    }
                    Tool::Draw("diamond") => {
                        path.add_polygon(&[at(8., 1.), at(15., 8.), at(8., 15.), at(1., 8.)], true)
                    }
                    Tool::Draw("line") => path.add_polygon(&[at(1., 13.), at(15., 3.)], false),
                    Tool::Draw("arrow") => {
                        path.add_polygon(&[at(1., 8.), at(15., 8.)], false);
                        path.add_polygon(&[at(10., 3.), at(15., 8.), at(10., 13.)], false);
                    }
                    Tool::Erase => {
                        path.add_polygon(
                            &[
                                at(6., 14.),
                                at(1., 9.),
                                at(9., 1.),
                                at(15., 7.),
                                at(8., 14.),
                            ],
                            true,
                        );
                        path.add_polygon(&[at(5., 5.), at(11., 11.)], false);
                    }
                    _ => {
                        path.add_polygon(
                            &[at(1.5, 1.5), at(14.5, 1.5), at(14.5, 14.5), at(1.5, 14.5)],
                            true,
                        );
                        if k == Tool::Task {
                            path.add_polygon(&[at(4., 8.), at(7., 11.), at(12., 5.)], false);
                        }
                    }
                };
                if let Ok(path) = path.build() {
                    w.paint_path(path, rgb(c));
                }
            },
        )
        .size(px(16.))
        .into_any_element(),
    }
}
const TOOLS: &[(Tool, &str, &str)] = &[
    (Tool::Select, "Выделение   V", ""),
    (Tool::Hand, "Рука   H", ""),
    (Tool::Draw("rect"), "Прямоугольник   R", ""),
    (Tool::Draw("diamond"), "Ромб   D", ""),
    (Tool::Draw("ellipse"), "Эллипс   O", ""),
    (Tool::Draw("arrow"), "Стрелка   A", ""),
    (Tool::Draw("line"), "Линия   L", ""),
    (Tool::Draw("pen"), "Перо   P", ""),
    (Tool::Draw("text"), "Текстовая область   T", "Текст"),
    (Tool::Task, "Задача   B", "Задача"),
    (Tool::Table, "Таблица   S", "Таблица"),
    (Tool::Erase, "Ластик   E", ""),
];
fn btn(
    id: &'static str,
    label: &'static str,
    p: Palette,
    on: bool,
) -> crate::session_panel::Control {
    let button = control(id, p, on)
        .gap_1()
        .tooltip(move |_, cx| cx.new(|_| Hint(label, p)).into());
    #[cfg(feature = "screenshots")]
    let button = crate::library_checks::watch_filter(button.relative(), id);
    button
}
impl Editor {
    fn board_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let pal = self.pal;
        let s = self.state();
        let sep = || div().mx_1().w(px(1.)).h(px(18.)).bg(rgb(pal.line));
        let mut d = div()
            .flex()
            .flex_shrink_0()
            .flex_wrap()
            .justify_center()
            .items_center()
            .py(px(6.))
            .gap(px(2.))
            .bg(rgb(pal.bg))
            .border_b_1()
            .border_color(rgb(pal.line));
        d = if self.is_workbook() {
            // A workbook appends read-only charts after its navigable sheets.
            let count = items(self.scene())
                .iter()
                .take_while(|e| e["type"] == "table")
                .count();
            let index = s
                .selection
                .first()
                .and_then(|&i| {
                    if i < count {
                        Some(i)
                    } else {
                        // A secondary click can select a read-only chart.
                        items(self.scene()).get(i)?["tableId"]
                            .as_str()?
                            .parse::<usize>()
                            .ok()
                            .filter(|&source| source < count)
                    }
                })
                .unwrap_or(0);
            let arrow =
                |next| {
                    let (id, tip, label, target) = if next {
                        (
                            "workbook-next",
                            "Следующая таблица",
                            "›",
                            (index + 1) % count,
                        )
                    } else {
                        (
                            "workbook-prev",
                            "Предыдущая таблица",
                            "‹",
                            (index + count - 1) % count,
                        )
                    };
                    btn(id, tip, pal, false)
                        .text_size(px(20.))
                        .child(label)
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.focus_workbook_sheet(target, (0, 0), w, cx)
                        }))
                };
            d.child(icon(Icon::Grid, pal.muted))
                .child(
                    div()
                        .px_1()
                        .text_size(px(13.))
                        .child(crate::tr("Таблицы заметки")),
                )
                .when(count > 1, |d| {
                    d.child(arrow(false))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(pal.muted))
                                .child(format!("{} / {}", index + 1, count)),
                        )
                        .child(arrow(true))
                })
                .child(sep())
        } else {
            self.drawing_tools(d, cx)
        };
        self.common_board_tools(d, cx)
    }
    fn drawing_tools(&self, mut d: Div, cx: &mut Context<Self>) -> Div {
        let pal = self.pal;
        let s = self.state();
        let sep = || div().mx_1().w(px(1.)).h(px(18.)).bg(rgb(pal.line));
        for (i, &(t, label, name)) in TOOLS.iter().enumerate() {
            if matches!(i, 2 | 8 | 11) {
                d = d.child(sep());
            }
            let active = t == s.tool;
            d = d.child(
                control(("canvas-tool", i), pal, active)
                    .gap_1()
                    .px(px(if self.width < 720. { 5. } else { 8. }))
                    .tooltip(move |_, cx| cx.new(|_| Hint(label, pal)).into())
                    .child(glyph(t, if active { pal.text } else { pal.muted }))
                    .when(self.width > 820. && !name.is_empty(), |d| {
                        d.child(crate::tr(name))
                    })
                    .on_click(cx.listener(move |v, _, w, cx| v.choose(t, w, cx))),
            );
        }
        d = d
            .child(
                btn(
                    "canvas-files",
                    "Изображения, папки и рисунки Excalidraw",
                    pal,
                    s.files,
                )
                .child(crate::tr("Файл ▾"))
                .on_click(cx.listener(|v, _, w, cx| {
                    let show = !v.state().files;
                    v.choose(Tool::Select, w, cx);
                    v.state_mut().files = show;
                    v.state_mut().image_issue = None;
                    v.widgets.notice = None;
                    v.message = None;
                    cx.notify();
                })),
            )
            .child(sep())
            .child(
                btn("style-panel", "Оформление и действия", pal, s.styles)
                    .child(icon(Icon::Sliders, pal.text))
                    .when(self.width > 910., |d| d.child(crate::tr("Стиль")))
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.finish_edit(w, cx);
                        v.state_mut().files = false;
                        v.state_mut().styles = !v.state().styles;
                        cx.notify();
                    })),
            );
        d
    }
    fn common_board_tools(&self, mut d: Div, cx: &mut Context<Self>) -> AnyElement {
        let pal = self.pal;
        let s = self.state();
        d = d.child(
            btn(
                "canvas-find",
                if self.is_workbook() {
                    "Найти в таблицах   Ctrl+F"
                } else {
                    "Найти на холсте   Ctrl+F"
                },
                pal,
                s.find.is_some(),
            )
            .child(crate::library_search::magnifier(if s.find.is_some() {
                pal.highlight
            } else {
                pal.muted
            }))
            .on_click(cx.listener(|v, _, w, cx| {
                if v.state().find.is_some() {
                    v.close_canvas_find(true, w, cx)
                } else {
                    v.open_canvas_find(false, w, cx)
                }
            })),
        );
        for redo in [false, true] {
            d = d.child(
                btn(
                    if redo { "canvas-redo" } else { "canvas-undo" },
                    if redo {
                        "Повторить   Ctrl+Y"
                    } else {
                        "Отменить   Ctrl+Z"
                    },
                    pal,
                    false,
                )
                .child(icon(Icon::History(redo), pal.muted))
                .opacity(if self.doc.can_replay(redo) { 1. } else { 0.35 })
                .on_click(cx.listener(move |v, _, w, cx| v.undo_from_toolbar(redo, w, cx))),
            );
        }
        d.into_any_element()
    }
    fn board_style_ui(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pal = self.pal;
        let state = self.state();
        if state.files {
            let popup = div()
                .absolute()
                .top_2()
                .right_3()
                .occlude()
                .bg(rgb(pal.panel))
                .rounded_lg()
                .border_1()
                .border_color(rgb(pal.line))
                .shadow_md()
                .p_2()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    control("canvas-image", pal, false)
                        .child(crate::tr("Добавить изображения…"))
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.choose(Tool::Select, w, cx);
                            v.pick_file(true, cx);
                        })),
                )
                .child(
                    control("canvas-folder", pal, false)
                        .child(crate::tr("Ссылка на папку…"))
                        .on_click(cx.listener(|v, _, w, cx| v.pick_canvas_folder(w, cx))),
                )
                .child(
                    control("canvas-import", pal, false)
                        .child(crate::tr("Рисунок Excalidraw или Obsidian…"))
                        .on_click(cx.listener(|v, _, w, cx| v.exchange(false, w, cx))),
                )
                .child(
                    div()
                        .mt_1()
                        .pt_1()
                        .border_t_1()
                        .border_color(rgb(pal.line))
                        .child(
                            control("canvas-export", pal, false)
                                .child(crate::tr("Экспорт .excalidraw…"))
                                .on_click(cx.listener(|v, _, w, cx| v.exchange(true, w, cx))),
                        ),
                )
                .child(
                    div()
                        .px_2()
                        .text_xs()
                        .text_color(rgb(pal.muted))
                        .child(crate::tr("Файл без шифрования")),
                );
            return Some(popup.into_any_element());
        }
        if !state.styles {
            return None;
        }
        let sel = &state.selection;
        let first = sel.first().map_or(&state.style, |i| self.object(*i));
        let text = first["type"] == "text" || state.tool == Tool::Draw("text");
        let mut panel = div()
            .id("canvas-styles")
            .absolute()
            .top_3()
            .left_3()
            .occlude()
            .bg(rgb(pal.panel))
            .rounded_lg()
            .border_1()
            .border_color(rgb(pal.line))
            .shadow_md()
            .p_2()
            .w(px(232.))
            .max_h(px((f32::from(self.viewport.size.height) - 56.).max(120.)))
            .overflow_y_scroll()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pl_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::tr(if sel.is_empty() {
                        "Новые объекты"
                    } else {
                        "Оформление"
                    }))
                    .child(
                        control("end-style", pal, false)
                            .child("×")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.state_mut().styles = false;
                                cx.notify()
                            })),
                    ),
            );
        let label = |s: &'static str| {
            div()
                .pl_2()
                .pt_2()
                .pb_1()
                .text_size(px(11.))
                .text_color(rgb(pal.muted))
                .child(crate::tr(s))
        };
        let row = || div().flex().items_center().gap_1().px_1();
        for (key, name) in if text {
            [("frameBackground", "Фон"), ("frameBorder", "Рамка")]
        } else {
            [("stroke", "Обводка"), ("fill", "Заливка")]
        } {
            let mut colors = row();
            for (j, hex) in [
                "auto", "#fbfbfb", "#303238", "#ea7577", "#eaa246", "#65b78e", "#5994db",
                "#a78ae0", "none",
            ]
            .into_iter()
            .enumerate()
            {
                if key == "stroke" && hex == "none" {
                    continue;
                }
                let value = if j == 0 { Value::Null } else { hex.into() };
                let active = first[key] == value;
                colors = colors.child(
                    div()
                        .id((key, j))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(19.))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(if active { pal.text } else { pal.line }))
                        .cursor_pointer()
                        .bg(rgb(rgb_code(&value).unwrap_or(pal.bg)))
                        .when(j == 0, |d| d.child("A"))
                        .when(j == 8, |d| d.child("∕"))
                        .on_click(
                            cx.listener(move |v, _, _, cx| v.set_style(key, value.clone(), cx)),
                        ),
                );
            }
            panel = panel.child(label(name)).child(colors);
        }
        if text {
            panel = panel.child(
                control("no-frame", pal, false)
                    .child(crate::tr("Только текст"))
                    .on_click(cx.listener(|v, _, _, cx| {
                        let mut b = v.scene().clone();
                        let sel = v.state().selection.clone();
                        for &i in &sel {
                            let e = &mut b["elements"][i];
                            if e["type"] == "text" && e["locked"] != true {
                                e["frameBackground"] = "none".into();
                                e["frameBorder"] = "none".into();
                            }
                        }
                        if sel.is_empty() {
                            v.state_mut().style["frameBackground"] = "none".into();
                            v.state_mut().style["frameBorder"] = "none".into();
                        }
                        v.commit_board(b, sel, None, cx);
                    })),
            );
        }
        if text && state.profile.is_some() {
            panel = panel.child(
                control("canvas-save-default", pal, false)
                    .child(crate::tr("Сохранить по умолчанию"))
                    .on_click(cx.listener(|v, _, _, cx| {
                        let s = v.state();
                        if let Some(profile) = s.profile.as_ref() {
                            let el = s.selection.first().map_or(&s.style, |i| v.object(*i));
                            if let Err(msg) = profile.set_canvas_style(el) {
                                v.widgets.notice = Some(msg);
                            } else {
                                let style = profile.canvas_style();
                                let state = v.state_mut();
                                state.frame_style = style;
                                if let Some(obj) = state.style.as_object_mut() {
                                    for k in ["frameBorder", "frameBackground", "fontSize"] {
                                        obj.remove(k);
                                    }
                                }
                                state.styles = false;
                            }
                            cx.notify();
                        }
                    })),
            );
        }
        let mut choices = if text {
            vec![(
                "fontSize",
                "Размер",
                vec![
                    ("14", json!(14)),
                    ("16", json!(16)),
                    ("20", json!(20)),
                    ("24", json!(24)),
                    ("32", json!(32)),
                ],
            )]
        } else {
            vec![
                (
                    "lineWidth",
                    "Толщина",
                    vec![
                        ("1", json!(1)),
                        ("2", json!(2)),
                        ("4", json!(4)),
                        ("8", json!(8)),
                        ("12", json!(12)),
                    ],
                ),
                (
                    "strokeStyle",
                    "Линия",
                    vec![
                        ("━━", json!("solid")),
                        ("– – –", json!("dashed")),
                        ("·····", json!("dotted")),
                    ],
                ),
                (
                    "fillStyle",
                    "Заливка",
                    vec![
                        ("Сплошная", json!("solid")),
                        ("///", json!("hachure")),
                        ("▦", json!("cross-hatch")),
                    ],
                ),
                (
                    "roughness",
                    "Контур",
                    vec![
                        ("Ровный", json!(0)),
                        ("Эскиз", json!(1)),
                        ("От руки", json!(2)),
                    ],
                ),
            ]
        };
        let corners = if sel.is_empty() && matches!(state.tool, Tool::Draw("rect" | "diamond")) {
            Some(first["rounded"].as_bool().unwrap_or(true))
        } else {
            cm::corner_style(first)
        };
        if corners.is_some() {
            choices.insert(
                0,
                (
                    "rounded",
                    "Углы",
                    vec![("Острые", json!(false)), ("Скруглённые", json!(true))],
                ),
            );
        }
        if text || first["label"].is_string() {
            choices.push((
                "fontFamily",
                "Шрифт",
                vec![
                    ("От руки", json!(5)),
                    ("Печатный", json!(2)),
                    ("Моно", json!(3)),
                ],
            ));
        }
        if text {
            choices.push((
                "textAlign",
                "Выравнивание",
                vec![
                    ("Слева", json!("left")),
                    ("Центр", json!("center")),
                    ("Справа", json!("right")),
                ],
            ));
        }
        for (key, title, opts) in choices {
            let mut buttons = row().flex_wrap();
            for (j, (caption, value)) in opts.into_iter().enumerate() {
                let active = match key {
                    "rounded" => value.as_bool() == corners,
                    "fontFamily" => match first[key].as_u64() {
                        Some(1 | 5) => value == 5,
                        Some(3 | 8) => value == 3,
                        _ => value == 2,
                    },
                    "textAlign" if first[key].is_null() => value == "left",
                    _ => first[key] == value,
                };
                let button = control((key, j), pal, active)
                    .child(crate::tr(caption))
                    .on_click(cx.listener(move |v, _, _, cx| v.set_style(key, value.clone(), cx)));
                #[cfg(feature = "screenshots")]
                let button = crate::library_checks::watch_filter(
                    button.relative(),
                    format!("canvas-style-{key}-{j}"),
                );
                buttons = buttons.child(button);
            }
            panel = panel.child(label(title)).child(buttons);
        }
        if !sel.is_empty() {
            panel = panel.child(label("Слои и объекты"));
            let mut actions = div().flex().flex_wrap().gap_1();
            for (j, (title, cmd)) in [
                ("Выше", Command::Forward),
                ("Ниже", Command::Backward),
                ("На передний план", Command::Front),
                ("На задний план", Command::Back),
                (
                    if cm::locked(self.scene(), sel) {
                        "Разблокировать"
                    } else {
                        "Заблокировать"
                    },
                    Command::Lock,
                ),
                ("Дублировать", Command::Duplicate),
                ("Сгруппировать", Command::Group),
                ("Разгруппировать", Command::Ungroup),
                ("Удалить", Command::Delete),
            ]
            .into_iter()
            .enumerate()
            {
                actions = actions.child(
                    control(("item-action", j), pal, false)
                        .child(crate::tr(title))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.board_action(cmd, w, cx);
                            v.state_mut().styles = false;
                        })),
                );
            }
            panel = panel.child(actions);
        }
        panel = panel
            .child(label("Холст"))
            .child(
                control("keep-tool", pal, state.sticky)
                    .child(crate::tr("Запомнить инструмент"))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.state_mut().sticky = !v.state().sticky;
                        cx.notify()
                    })),
            )
            .child(
                control("canvas-dots", pal, !state.grid_off)
                    .child(crate::tr("Точки фона"))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.state_mut().grid_off = !v.state().grid_off;
                        cx.notify()
                    })),
            );
        Some(panel.into_any_element())
    }
    fn canvas_footer(&self, cx: &mut Context<Self>) -> Div {
        let pal = self.pal;
        let s = self.state();
        let mut footer = div()
            .absolute()
            .bottom_3()
            .right_3()
            .flex()
            .items_center()
            .rounded_lg()
            .p_1()
            .border_1()
            .border_color(rgb(pal.line))
            .bg(rgb(pal.panel))
            .occlude();
        for (j, (ico, tip, scale)) in [
            (Icon::Minus, "Уменьшить", 1. / 1.2),
            (Icon::Plus, "Увеличить", 1.2),
            (Icon::Fit, "Весь холст   F", 0.),
        ]
        .into_iter()
        .enumerate()
        {
            if j == 1 {
                footer = footer.child(
                    control("zoom-reset", pal, false)
                        .child(format!("{:.0}%", s.camera.zoom * 100.))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.state_mut().camera.zoom = 1.;
                            cx.notify()
                        })),
                );
            }
            footer = footer.child(
                control(("canvas-zoom", j), pal, false)
                    .child(icon(ico, pal.muted))
                    .tooltip(move |_, cx| cx.new(|_| Hint(tip, pal)).into())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if scale == 0. {
                            v.fit_board()
                        } else {
                            v.board_zoom(Pos::default(), scale)
                        }
                        cx.notify()
                    })),
            );
        }
        footer
    }
    pub(crate) fn canvas_ui(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // A replaced focus target may leave the rendered tree before GPUI
        // dispatches its blur event. Never keep panning across such a switch.
        if self.state().space && !self.focus.is_focused(w) {
            self.release_board_hand(cx);
        }
        let pal = self.pal;
        let owner = cx.entity();
        let find_bar = self.canvas_find_bar(w, cx);
        let chrome = self.chrome;
        let sheet = self.canvas_sheet_bar(cx);
        let styles = self.board_style_ui(cx);
        let editing = self.frame_ui(cx);
        let s = self.state();
        let pointer = match s.tool {
            Tool::Hand => CursorStyle::OpenHand,
            Tool::Select => CursorStyle::Arrow,
            _ => CursorStyle::Crosshair,
        };
        let canvas = div()
            .id("canvas-paper")
            .on_hover(cx.listener(|v, over: &bool, _, cx| {
                if !over && v.state_mut().chart_hover.take().is_some() {
                    cx.notify();
                }
            }))
            .relative()
            .size_full()
            .cursor(pointer)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::board_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::board_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::board_down))
            .on_scroll(cx.listener(Self::board_scroll))
            .on_pinch(cx.listener(Self::board_pinch))
            .on_drop(cx.listener(|v, paths: &ExternalPaths, w, cx| {
                cx.stop_propagation();
                if !v.is_workbook() {
                    v.finish_edit(w, cx);
                    v.import_paths(paths.paths(), 0, cx);
                }
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        // A sheet drag keeps ownership over the formula strip
                        // and zoom controls, even though they occlude the paper.
                        let cells = matches!(
                            owner.read(cx).state().drag.as_ref().map(|g| &g.kind),
                            Some(Motion::Cells(_))
                        );
                        if cells {
                            let editor = owner.downgrade();
                            w.on_mouse_event::<MouseMoveEvent>(move |event, phase, w, cx| {
                                if phase == DispatchPhase::Capture
                                    && event.pressed_button == Some(MouseButton::Left)
                                {
                                    let _ = editor.update(cx, |v, cx| {
                                        if v.board.as_ref().is_some_and(|s| {
                                            matches!(
                                                s.drag.as_ref().map(|g| &g.kind),
                                                Some(Motion::Cells(_))
                                            )
                                        }) {
                                            v.board_move(event, w, cx);
                                        }
                                    });
                                }
                            });
                        }
                        w.with_content_mask(Some(ContentMask { bounds }), |w| {
                            owner.update(cx, |v, cx| {
                                v.reveal_canvas_find(bounds, w);
                                v.paint_board(bounds, w, cx)
                            })
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .when(
                items(self.scene()).is_empty()
                    && s.drag.is_none()
                    && self.scene()["strokes"].is_null(),
                |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(pal.muted))
                            .child(crate::tr(if s.tool == Tool::Select {
                                "Выберите инструмент сверху или перетащите изображение"
                            } else {
                                "Нажмите или потяните на холсте"
                            })),
                    )
                },
            );
        let selected = !self.is_workbook()
            && !s.selection.is_empty()
            && s.drag.is_none()
            && !s.styles
            && editing.is_none()
            && sheet.is_none();
        let single = s.selection.len() == 1;
        let grouped = s.selection.iter().any(|i| {
            self.object(*i)["groupIds"]
                .as_array()
                .is_some_and(|v| !v.is_empty())
        });
        let edit = single
            && matches!(
                self.object(s.selection[0])["type"].as_str(),
                Some("text" | "rect" | "ellipse" | "diamond" | "table")
            );
        let actions = div()
            .absolute()
            .bottom_3()
            .left_3()
            .flex()
            .items_center()
            .rounded_lg()
            .p_1()
            .border_1()
            .border_color(rgb(pal.line))
            .bg(rgb(pal.panel))
            .occlude()
            .when(edit, |d| {
                d.child(
                    control("edit-object", pal, false)
                        .child(crate::tr(
                            if self.object(s.selection[0]).get("folderPath").is_some() {
                                "Открыть папку"
                            } else {
                                "Изменить"
                            },
                        ))
                        .on_click(cx.listener(|v, _, w, cx| {
                            if let [i] = v.state().selection.as_slice() {
                                v.edit_object(*i, w, cx);
                            }
                        })),
                )
            })
            .when(!single, |d| {
                d.child(
                    control("group-object", pal, false)
                        .child(crate::tr(if grouped {
                            "Разгруппировать"
                        } else {
                            "Сгруппировать"
                        }))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.board_action(
                                if grouped {
                                    Command::Ungroup
                                } else {
                                    Command::Group
                                },
                                w,
                                cx,
                            )
                        })),
                )
            })
            .child(
                control("board-duplicate", pal, false)
                    .child(crate::tr("Дублировать"))
                    .on_click(cx.listener(|v, _, w, cx| v.board_action(Command::Duplicate, w, cx))),
            )
            .child(
                control("board-delete", pal, false)
                    .child(crate::tr("Удалить"))
                    .on_click(cx.listener(|v, _, w, cx| v.board_action(Command::Delete, w, cx))),
            );
        div()
            .id("canvas-editor")
            .relative()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(pal.bg))
            .text_color(rgb(pal.text))
            .text_size(px(13.))
            .capture_key_down(cx.listener(Self::canvas_find_key))
            .on_key_down(cx.listener(Self::board_key))
            .on_key_up(cx.listener(|v, e: &KeyUpEvent, _, cx| {
                if e.keystroke.key == "space" {
                    v.release_board_hand(cx);
                }
            }))
            .on_mouse_move(cx.listener(Self::board_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::board_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::board_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::board_up))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::board_up))
            .when(!chrome.active(), |d| d.child(self.board_bar(cx)))
            .children(find_bar)
            .child(
                div()
                    .flex_1()
                    .relative()
                    .min_h_0()
                    .overflow_hidden()
                    .child(canvas)
                    .when(editing.is_none(), |d| d.child(self.canvas_footer(cx)))
                    .when(selected, |d| d.child(actions))
                    .when(s.chain.is_some(), |d| {
                        d.child(
                            div()
                                .absolute()
                                .top_2()
                                .left_3()
                                .py_1()
                                .px_2()
                                .rounded_md()
                                .bg(rgb(pal.panel))
                                .child(crate::tr(
                                    "Щелчок — вершина     Enter — закончить     Esc — отменить",
                                )),
                        )
                    })
                    .children(self.chart_hint())
                    .children(editing)
                    .children(styles)
                    .when_some(sheet, |d, sheet| {
                        d.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .occlude()
                                .bg(rgb(pal.bg))
                                .child(sheet),
                        )
                    })
                    .when_some(self.canvas_file_notice(), |d, msg| {
                        d.child(
                            control("canvas-warning", pal, false)
                                .absolute()
                                .top_2()
                                .left_2()
                                .bg(rgb(pal.panel))
                                .max_w(px(520.))
                                .truncate()
                                .child(msg)
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.message = None;
                                    v.state_mut().image_issue = None;
                                    v.widgets.notice = None;
                                    cx.notify()
                                })),
                        )
                    }),
            )
            .children(chrome.overlay(|| self.board_bar(cx)))
            .into_any_element()
    }
    #[cfg(feature = "screenshots")]
    pub(crate) fn check_surface(&self) -> Bounds<Pixels> {
        self.viewport
    }
}
