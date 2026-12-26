use super::*;
use crate::{library_tools::Hint, session_panel::control};

impl MapView {
    pub(crate) fn map_tiles_button(
        &self,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        control("show-folder-tiles", pal, false)
            .absolute()
            .top(px(18.))
            .right(px(104.))
            .occlude()
            .border_1()
            .border_color(rgb(pal.line))
            .bg(rgb(pal.panel))
            .shadow_sm()
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(pal.text))
            .h(px(35.))
            .px_3()
            .child(icon(Icon::Grid, pal.text))
            .child(crate::tr("Плитки"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|v, _, w, cx| {
                if let Some(view) = v.explorer.tiles.view {
                    v.set_folder_view(
                        FolderView {
                            tiles: true,
                            ..view
                        },
                        w,
                        cx,
                    );
                }
            }))
    }

    pub(super) fn compact_tile_toolbar(&self, width: f32) -> bool {
        // Floating folders also fit their 144 px view switch beside the sorting controls.
        let minimum = if self.folder_layout_in_header() {
            548.
        } else {
            692.
        };
        width < minimum
    }

    pub(super) fn tile_toolbar(&self, width: f32, pal: Palette, cx: &mut Context<Self>) -> Div {
        let view = self.explorer.tiles.view.unwrap();
        let selection = &self.explorer.selection;
        let summary = if selection.is_empty() {
            quantity(
                self.explorer.entries.len(),
                ["элемент", "элемента", "элементов"],
            )
        } else {
            crate::tr_format(
                "Выбрано: {count}",
                &[(
                    "count",
                    &(selection.notes.len() + selection.folders.len()).to_string(),
                )],
            )
        };
        let count = div()
            .text_color(rgb(pal.muted))
            .text_size(px(12.))
            .truncate()
            .child(summary);
        let segment = || {
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .p(px(2.))
                .rounded_lg()
                .border_1()
                .border_color(rgb(pal.line))
                .bg(rgb(pal.panel))
        };
        let compact = self.compact_tile_toolbar(width);
        let mode = (!self.folder_layout_in_header()).then(|| {
            segment()
                .child(
                    control("folder-tiles", pal, true)
                        .w(px(72.))
                        .child(crate::tr("Плитки")),
                )
                .child(
                    library_tools::tracked(control("folder-map", pal, false), "folder-map")
                        .w(px(66.))
                        .child(crate::tr("Карта"))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.set_folder_view(
                                FolderView {
                                    tiles: false,
                                    ..view
                                },
                                w,
                                cx,
                            );
                        })),
                )
        });
        let sort = segment()
            .child(
                library_tools::tracked(control("tiles-name", pal, !view.by_date), "tiles-name")
                    .w(px(80.))
                    .child(crate::tr("По имени"))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.set_folder_view(
                            FolderView {
                                by_date: false,
                                ..view
                            },
                            w,
                            cx,
                        );
                    })),
            )
            .child(
                library_tools::tracked(control("tiles-date", pal, view.by_date), "tiles-date")
                    .w(px(108.))
                    .child(crate::tr("По изменению"))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.set_folder_view(
                            FolderView {
                                by_date: true,
                                ..view
                            },
                            w,
                            cx,
                        );
                    })),
            );
        let mut size = segment();
        for (id, symbol, to, tip) in [
            (
                "tiles-minus",
                Icon::Minus,
                view.size.saturating_sub(1),
                "Мельче  −",
            ),
            ("tiles-size", Icon::Grid, 1, "Средний размер  0"),
            (
                "tiles-plus",
                Icon::Plus,
                (view.size + 1).min(2),
                "Крупнее  +",
            ),
        ] {
            let enabled = to != view.size;
            size = size.child(
                library_tools::tracked(control(id, pal, false), id)
                    .w(px(32.))
                    .px_0()
                    .tooltip(move |_, cx| cx.new(move |_| Hint(tip, pal)).into())
                    .child(icon(symbol, if enabled { pal.text } else { pal.muted }))
                    .when(enabled, |d| {
                        d.on_click(cx.listener(move |v, _, w, cx| {
                            v.set_folder_view(FolderView { size: to, ..view }, w, cx)
                        }))
                    })
                    .when(!enabled, |d| d.cursor_default().opacity(0.55)),
            );
        }
        let create = div()
            .id("create-in-tiles")
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .w(px(44.))
            .h(px(34.))
            .gap_0()
            .px_0()
            .tooltip(move |_, cx| cx.new(move |_| Hint("Создать в папке", pal)).into())
            .bg(rgb(pal.text))
            .hover(move |d| d.bg(rgb(pal.muted)))
            .child(icon(Icon::Plus, pal.bg))
            .child(icon(Icon::Down, pal.bg))
            .on_click(cx.listener(|v, _, w, cx| {
                v.focus.focus(w, cx);
                v.tools = (v.tools != Some(ToolsMenu::Create)).then_some(ToolsMenu::Create);
                cx.notify();
            }));
        #[cfg(feature = "screenshots")]
        let create = crate::library_checks::watch_filter(create.relative(), "quick-create-menu");
        let line = || div().w_full().flex().items_center().gap_3();
        let mut bar = div()
            .flex()
            .flex_shrink_0()
            .flex_col()
            .gap_2()
            .px(px(16.))
            .py(px(12.))
            .border_b_1()
            .border_color(rgb(pal.line))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let left = line()
            .children(mode)
            .when(self.can_connect() && self.idx > FOLDERS, |bar| {
                bar.child(self.metric_button(map_metrics_ui::Target::Folder(self.idx), pal, cx))
            })
            .child(div().min_w_0().flex_1().overflow_hidden().child(count));
        if compact {
            bar = bar
                .child(left.child(create))
                .child(line().justify_between().child(sort).child(size));
        } else {
            bar = bar.child(left.child(sort).child(size).child(create));
        }
        bar
    }
}
