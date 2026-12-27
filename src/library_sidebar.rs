//! Fixed-height ends of the project tree. The middle owns its own scroll area.
use super::*;
use library_ui::Command;

pub(super) const TOP: f32 = 190. + 2. * 34.;

impl MapView {
    // The catalog name is a display label. Renaming a server project must
    // not modify the title in the workspace or create a history revision.
    pub(super) fn display_space_name(&self) -> String {
        self.io
            .store
            .as_ref()
            .and_then(|store| self.library.server.project_for(store.path()))
            .map(|(entry, _)| entry.name.clone())
            .unwrap_or_else(|| self.maps[FOLDERS].title.clone())
    }
    pub(super) fn library_sidebar_top(&self, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let protected = self.io.store.as_ref().is_some_and(|s| s.encrypted());
        let brand = div()
            .h(px(56.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .px(px(18.))
            .gap(px(11.))
            .text_size(px(19.))
            .font_weight(FontWeight::BOLD)
            .child(logo())
            .child("Videron");

        let name = self.display_space_name();
        let tile = div()
            .size(px(28.))
            .rounded(px(8.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(pal.accent()).alpha(0.13))
            .child(icon(
                if protected { Icon::Lock } else { Icon::Layers },
                17.,
                pal.accent(),
            ));
        let title = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .when(protected, |d| {
                d.child(
                    div()
                        .truncate()
                        .line_height(px(13.))
                        .text_size(px(10.))
                        .text_color(rgb(pal.muted))
                        .child(crate::tr("Зашифровано")),
                )
            })
            .child(
                div()
                    .truncate()
                    .line_height(px(18.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            );

        let switcher = div()
            .h(px(44.))
            .mt(px(4.))
            .mx(px(12.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .rounded(px(11.))
            .overflow_hidden()
            .bg(rgb(pal.panel))
            .shadow_sm()
            .child(
                menu_button(
                    "spaces",
                    crate::tr("Переключить пространство"),
                    None,
                    pal,
                    cx,
                )
                .flex_1()
                .min_w_0()
                .h_full()
                .pl(px(9.))
                .pr(px(6.))
                .gap(px(8.))
                .child(tile)
                .child(title)
                .child(icon(Icon::Down, 14., pal.muted)),
            )
            .child(div().w(px(1.)).h(px(20.)).bg(rgb(pal.divider())))
            .child(
                menu_button(
                    "sidebar-new-space",
                    crate::tr("Создать пространство"),
                    Some(Command::Create),
                    pal,
                    cx,
                )
                .w(px(32.))
                .flex_shrink_0()
                .h_full()
                .justify_center()
                .child(icon(Icon::Plus, 15., pal.muted)),
            );

        let heading = div()
            .mt(px(11.))
            .ml(px(24.))
            .mr(px(18.))
            .h(px(24.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(pal.muted))
            .child(div().truncate().child(crate::tr("Папки и заметки")))
            .child(
                crate::accessible_button(
                    div().id("sidebar-new-folder"),
                    "sidebar-new-folder",
                    crate::tr("Новая папка"),
                )
                .size(px(24.))
                .rounded(px(6.))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .hover(move |d| d.bg(rgb(pal.active)))
                .on_click(cx.listener(|v, _, w, cx| v.act(Action::Edit(Edit::NewFolder), w, cx)))
                .child(icon(Icon::Plus, 17., pal.muted)),
            );

        let tasks_label = crate::tr("Открытые задачи");
        let tasks = crate::accessible_button(
            div().id("sidebar-tasks"),
            "sidebar-tasks",
            tasks_label.clone(),
        )
        .relative()
        .mx(px(12.))
        .flex_shrink_0()
        .h(px(34.))
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(11.))
        .rounded_md()
        .text_size(px(13.))
        .cursor_pointer()
        .when(
            self.tasks.open || self.from_tasks() || self.task_map_active(),
            |d| d.bg(rgb(pal.active)),
        )
        .hover(move |d| d.bg(rgb(pal.active)))
        .child(icon(Icon::Tasks, 17., pal.muted))
        .child(tasks_label)
        .on_click(cx.listener(|v, _, w, cx| v.open_tasks(w, cx)));
        #[cfg(feature = "screenshots")]
        let tasks = library_checks::watch_filter(tasks, "sidebar-tasks");
        div()
            .w_full()
            .h(px(TOP))
            .flex_shrink_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .text_color(rgb(pal.text))
            .child(brand)
            .child(switcher)
            .child(div().h(px(9.)).flex_shrink_0())
            .children(self.collection_links(pal, cx))
            .child(tasks)
            .child(heading)
            .into_any_element()
    }

    pub(super) fn library_sidebar_bottom(
        &self,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let settings_label = crate::tr("Настройки");
        #[cfg(windows)]
        let update = self.updates.badge();
        #[cfg(not(windows))]
        let update = false;
        let settings = div()
            .h(px(42.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .child(
                menu_button(
                    "sidebar-settings",
                    settings_label.clone(),
                    Some(Command::Settings(settings::Section::General)),
                    pal,
                    cx,
                )
                .flex_1()
                .h(px(37.))
                .rounded(px(6.))
                .px(px(12.))
                .gap(px(11.))
                .text_size(px(12.5))
                .text_color(rgb(if pal.bg == DARK.bg {
                    0xb5b5b5
                } else {
                    pal.text
                }))
                .child(icon(Icon::Sliders, 17., pal.muted))
                .child(settings_label)
                .when(update, |d| {
                    d.aria_label(crate::tr("Настройки · Доступно обновление"))
                        .child(div().size(px(7.)).rounded_full().bg(rgb(pal.outline[1])))
                }),
            )
            .child(
                menu_button(
                    "sidebar-help",
                    crate::tr("Управление (F1 / ?)"),
                    Some(Command::Help),
                    pal,
                    cx,
                )
                .size(px(32.))
                .mr(px(4.))
                .rounded(px(6.))
                .justify_center()
                .child(icon(Icon::Help, 17., pal.muted)),
            );

        let shared = self.io.store.as_ref().is_some_and(|s| s.shared_folder());
        let sync = &self.io.shared;
        let paused = self.library.server.transfer.link.is_none()
            && self
                .io
                .store
                .as_ref()
                .and_then(|s| self.library.server.project_for(s.path()))
                .is_some_and(|(_, pause)| pause);
        let (mark, label, tint) = if shared
            && (sync.conflict.is_some()
                || sync.error.is_some()
                || sync.waiting.is_some()
                || sync.deferred.is_some()
                || sync.busy)
        {
            if sync.busy {
                (Icon::Clock, sync.label(), pal.muted)
            } else {
                (
                    Icon::Alert,
                    sync.label(),
                    if pal.bg == DARK.bg {
                        0xffca82
                    } else {
                        0x8c4d06
                    },
                )
            }
        } else if self.io.auto.feedback() == crate::autosave::Feedback::Failed {
            (
                Icon::Alert,
                "Не удалось сохранить",
                if pal.bg == DARK.bg {
                    0xf8a59c
                } else {
                    0xa92c27
                },
            )
        } else if self.io.auto.dirty() {
            (Icon::Clock, self.io.auto.feedback().label(), pal.muted)
        } else if shared && self.library.server.denied {
            (Icon::Folder, "Сохранено локально", pal.muted)
        } else if paused {
            (Icon::Clock, "Обмен приостановлен", pal.muted)
        } else if self.library.server.transfer.error
            == Some(videron_map::sync_server::Error::Protected)
        {
            (Icon::Lock, self.delivery_label(), pal.text)
        } else if self.library.server.transfer.link.is_some() {
            if self.server_delivered() {
                (
                    Icon::Check,
                    self.delivery_label(),
                    if pal.bg == DARK.bg {
                        0xa4d6b3
                    } else {
                        0x276846
                    },
                )
            } else if self
                .library
                .server
                .transfer
                .error
                .is_some_and(|e| e != videron_map::sync_server::Error::Offline)
            {
                (
                    Icon::Alert,
                    self.delivery_label(),
                    if pal.bg == DARK.bg {
                        0xffca82
                    } else {
                        0x8c4d06
                    },
                )
            } else {
                (Icon::Clock, self.delivery_label(), pal.muted)
            }
        } else if shared {
            if sync.ready {
                (
                    Icon::Check,
                    sync.label(),
                    if pal.bg == DARK.bg {
                        0xa4d6b3
                    } else {
                        0x276846
                    },
                )
            } else {
                (Icon::Folder, sync.label(), pal.muted)
            }
        } else {
            let mark = if self.io.store.as_ref().is_some_and(|s| s.encrypted()) {
                Icon::Lock
            } else if self.io.auto.saved() {
                Icon::Check
            } else if self.io.store.as_ref().is_some_and(|s| !s.library()) {
                Icon::Folder
            } else {
                Icon::Layers
            };
            (mark, "Локальное хранилище", pal.muted)
        };
        let server = &self.library.server;
        let has_server = server.access.is_some() || server.busy || server.denied;
        let server_status = crate::tr(server.status());
        let connection = menu_button(
            "sidebar-server",
            server_status.clone(),
            Some(Command::Server),
            pal,
            cx,
        )
        .h(px(30.))
        .rounded(px(6.))
        .px(px(12.))
        .gap(px(10.))
        .text_size(px(12.))
        .child(
            div()
                .size(px(7.))
                .flex_shrink_0()
                .rounded_full()
                .bg(rgb(if server.busy {
                    pal.muted
                } else if server.online() {
                    if pal.bg == DARK.bg {
                        0x86d6a5
                    } else {
                        0x287845
                    }
                } else if pal.bg == DARK.bg {
                    0xffca82
                } else {
                    0x8c4d06
                })),
        )
        .child(
            div().min_w_0().truncate().child(
                server
                    .transfer
                    .link
                    .as_ref()
                    .and_then(|l| server.projects().iter().find(|p| p.id == l.id()))
                    .map(|p| SharedString::from(p.name.clone()))
                    .unwrap_or(server_status),
            ),
        );
        // Paused, offline, editing a draft and queued states also use a
        // clock. None of those should schedule animation frames.
        let working = !self.access.menu
            && !self.io.blocked()
            && matches!(mark, Icon::Clock)
            && (sync.busy
                || self.io.auto.running
                || (!self.io.auto.dirty() && !paused && server.transfer.busy));
        let status_label = crate::tr(label);
        let status = div()
            .h(px(48.))
            .flex_shrink_0()
            .border_t_1()
            .border_color(rgb(pal.divider()))
            .flex()
            .items_center()
            .child(
                menu_button(
                    "sidebar-storage",
                    status_label.clone(),
                    Some(
                        if server.transfer.error == Some(videron_map::sync_server::Error::Protected)
                            && sync.conflict.is_none()
                        {
                            Command::Shield(space_protection::Action::Open)
                        } else if shared
                            && ((!paused && server.transfer.link.is_none())
                                || sync.waiting.is_some()
                                || sync.deferred.is_some()
                                || sync.conflict.is_some()
                                || sync.error.is_some())
                        {
                            Command::Sync
                        } else {
                            Command::Server
                        },
                    ),
                    pal,
                    cx,
                )
                .flex_1()
                .min_w_0()
                .h(px(40.))
                .rounded(px(6.))
                .pl(px(12.))
                .pr(px(6.))
                .gap(px(10.))
                .text_size(px(12.))
                .text_color(rgb(tint))
                .child(
                    if working
                        && server.transfer.busy
                        && !paused
                        && !sync.busy
                        && !self.io.auto.running
                    {
                        exchange_icon(tint, self.reduced_motion(cx))
                    } else if working {
                        crate::activity::inline("storage-progress", pal)
                            .after(150)
                            .pending(icon(Icon::Clock, 16., tint))
                            .into_any_element()
                    } else {
                        icon(mark, 17., tint).into_any_element()
                    },
                )
                .child(div().min_w_0().truncate().child(status_label)),
            );
        #[cfg(feature = "screenshots")]
        let status = library_tools::tracked(status, format!("workspace-storage-{label}"));
        div()
            .w_full()
            .h(px(if has_server { 120. } else { 90. }))
            .flex_shrink_0()
            .px(px(12.))
            .flex()
            .flex_col()
            .child(settings)
            .when(has_server, |d| d.child(connection))
            .child(status)
            .into_any_element()
    }
}

fn menu_button(
    id: &'static str,
    label: SharedString,
    action: Option<Command>,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> Stateful<Div> {
    let button = crate::accessible_button(div().id(id), id, label);
    #[cfg(feature = "screenshots")]
    let button = crate::library_checks::watch_filter(button.relative(), id);
    button
        .flex()
        .items_center()
        .cursor_pointer()
        .hover(move |d| d.bg(rgb(pal.active)))
        .on_click(cx.listener(move |v, _, w, cx| {
            v.act(Action::SessionMenu, w, cx);
            if v.access.menu
                && let Some(cmd) = &action
            {
                v.catalog_action(cmd.clone(), w, cx);
            }
        }))
}

// Native paths from the original 64-unit application mark.
fn logo() -> impl IntoElement {
    div()
        .size(px(26.))
        .rounded(px(6.))
        .flex_shrink_0()
        .border_1()
        .border_color(rgb(0x696969))
        .bg(linear_gradient(
            142.,
            linear_color_stop(rgb(0x414141), 0.),
            linear_color_stop(rgb(0x171717), 1.),
        ))
        .child(
            canvas(
                |_, _, _| (),
                |b, _, w, _| {
                    let pt =
                        |x: f32, y: f32| b.origin + point(px(x * 24. / 64.), px(y * 24. / 64.));
                    let face = linear_gradient(
                        135.,
                        linear_color_stop(rgb(0xffffff), 0.),
                        linear_color_stop(rgb(0xc4c4c4), 1.),
                    );
                    for (color, points) in [
                        (
                            Background::from(rgb(0xbcbcbc)),
                            [pt(10., 18.), pt(23., 18.), pt(33., 36.), pt(26., 48.)],
                        ),
                        (
                            face,
                            [pt(25., 47.), pt(41., 18.), pt(54., 18.), pt(33., 54.)],
                        ),
                        (
                            Background::from(rgb(0x7a7a7a)),
                            [pt(25., 47.), pt(33., 36.), pt(41., 18.), pt(26., 43.)],
                        ),
                    ] {
                        let mut path = PathBuilder::fill();
                        path.add_polygon(&points, true);
                        if let Ok(path) = path.build() {
                            w.paint_path(path, color);
                        }
                    }
                },
            )
            .size_full(),
        )
}

pub(super) enum Icon {
    Layers,
    Lock,
    Folder,
    Plus,
    Down,
    Sliders,
    Tasks,
    Help,
    Alert,
    Clock,
    Exchange,
    Check,
}

pub(super) fn icon(kind: Icon, side: f32, tint: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let scale = side / 24.;
            let pt = |x: f32, y: f32| b.origin + point(px(x * scale), px(y * scale));
            let mut path =
                PathBuilder::stroke(px(1.)).with_style(PathStyle::Stroke(StrokeOptions {
                    line_width: (1.65 * scale).max(1.),
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                }));
            let circle = |path: &mut PathBuilder, x: f32, y: f32, r: f32| {
                let radii = point(px(r * scale), px(r * scale));
                path.move_to(pt(x - r, y));
                path.arc_to(radii, px(0.), false, true, pt(x + r, y));
                path.arc_to(radii, px(0.), false, true, pt(x - r, y));
                path.close();
            };
            match kind {
                Icon::Layers => {
                    path.add_polygon(&[pt(3., 8.), pt(12., 3.), pt(21., 8.), pt(12., 13.)], true);
                    for y in [12., 16.] {
                        path.add_polygon(&[pt(3., y), pt(12., y + 5.), pt(21., y)], false);
                    }
                }
                Icon::Lock => {
                    path.add_polygon(
                        &[pt(4.5, 10.), pt(19.5, 10.), pt(19.5, 21.), pt(4.5, 21.)],
                        true,
                    );
                    path.move_to(pt(8., 10.));
                    path.line_to(pt(8., 7.));
                    path.arc_to(
                        point(px(4. * scale), px(4. * scale)),
                        px(0.),
                        false,
                        true,
                        pt(16., 7.),
                    );
                    path.line_to(pt(16., 10.));
                    path.move_to(pt(12., 15.));
                    path.line_to(pt(12., 17.));
                }
                Icon::Folder => {
                    path.add_polygon(
                        &[
                            pt(3., 5.),
                            pt(10., 5.),
                            pt(12., 7.),
                            pt(21., 7.),
                            pt(21., 19.),
                            pt(3., 19.),
                        ],
                        true,
                    );
                    path.move_to(pt(3., 10.));
                    path.line_to(pt(21., 10.));
                }
                Icon::Plus => {
                    path.move_to(pt(5., 12.));
                    path.line_to(pt(19., 12.));
                    path.move_to(pt(12., 5.));
                    path.line_to(pt(12., 19.));
                }
                Icon::Down => path.add_polygon(&[pt(6., 9.), pt(12., 15.), pt(18., 9.)], false),
                Icon::Tasks => {
                    for y in [7., 16.] {
                        path.add_polygon(&[pt(2., y), pt(4.5, y + 2.5), pt(9., y - 2.)], false);
                        path.move_to(pt(12., y));
                        path.line_to(pt(22., y));
                    }
                }
                Icon::Sliders => {
                    for (x, y) in [(10., 7.), (15., 17.)] {
                        path.move_to(pt(4., y));
                        path.line_to(pt(x - 2., y));
                        path.move_to(pt(x + 2., y));
                        path.line_to(pt(20., y));
                        circle(&mut path, x, y, 2.);
                    }
                }
                Icon::Help => {
                    circle(&mut path, 12., 12., 9.);
                    path.move_to(pt(9.7, 9.2));
                    path.arc_to(
                        point(px(2.5 * scale), px(2.5 * scale)),
                        px(0.),
                        true,
                        true,
                        pt(13.7, 11.3),
                    );
                    path.cubic_bezier_to(pt(12., 14.1), pt(12.5, 12.), pt(12., 12.6));
                    path.move_to(pt(12., 16.5));
                    path.line_to(pt(12.01, 16.5));
                }
                Icon::Alert => {
                    circle(&mut path, 12., 12., 9.);
                    path.move_to(pt(12., 7.5));
                    path.line_to(pt(12., 13.));
                    path.move_to(pt(12., 16.5));
                    path.line_to(pt(12.01, 16.5));
                }
                Icon::Exchange => {
                    path.move_to(pt(7., 19.));
                    path.line_to(pt(7., 5.));
                    path.move_to(pt(3., 9.));
                    path.line_to(pt(7., 5.));
                    path.line_to(pt(11., 9.));
                    path.move_to(pt(17., 5.));
                    path.line_to(pt(17., 19.));
                    path.move_to(pt(13., 15.));
                    path.line_to(pt(17., 19.));
                    path.line_to(pt(21., 15.));
                }
                Icon::Clock => {
                    circle(&mut path, 12., 12., 9.);
                    path.add_polygon(&[pt(12., 6.5), pt(12., 12.), pt(15., 14.)], false);
                }
                Icon::Check => path.add_polygon(&[pt(4., 12.), pt(9., 17.), pt(20., 6.)], false),
            }
            if let Ok(path) = path.build() {
                w.paint_path(path, rgb(tint));
            }
        },
    )
    .size(px(side))
    .flex_shrink_0()
}

// The label and server acknowledgement communicate the result. Motion is
// a finite hint, including when a transfer outlives both passes.
fn exchange_offset(t: f32) -> f32 {
    let v = if t < 0.45 { t / 0.45 } else { (1. - t) / 0.55 };
    -2. * v * v * (3. - 2. * v)
}

fn exchange_icon(tint: u32, reduced: bool) -> AnyElement {
    let base = div().relative().size(px(17.)).flex_shrink_0();
    let arrow = |dy: f32| {
        div()
            .absolute()
            .top(px(dy))
            .child(icon(Icon::Exchange, 17., tint))
    };
    if reduced {
        return base.child(arrow(0.)).into_any_element();
    }
    use std::time::Duration;
    let hold = Animation::new(Duration::from_millis(450)).with_steps(1);
    let pass = || Animation::new(Duration::from_secs(1)).with_max_fps(24.);
    base.with_animations(
        "server-exchange",
        vec![hold, pass(), pass()],
        move |d, i, t| {
            if i == 0 {
                d
            } else {
                d.child(div().absolute().top(px(exchange_offset(t))).child(icon(
                    Icon::Exchange,
                    17.,
                    tint,
                )))
            }
        },
    )
    .into_any_element()
}
#[cfg(test)]
mod exchange_tests {
    #[test]
    fn exchange_arrow_returns_to_rest_within_its_slot() {
        assert_eq!(super::exchange_offset(0.), 0.);
        assert_eq!(super::exchange_offset(0.45), -2.);
        assert_eq!(super::exchange_offset(1.), 0.);
        for i in 0..=100 {
            assert!((-2.0..=0.).contains(&super::exchange_offset(i as f32 / 100.)));
        }
    }
}
