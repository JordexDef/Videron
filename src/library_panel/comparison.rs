//! Keep rows aligned across the two versions. Only the summaries produced
//! by the storage worker enter GPUI. User titles are never translation keys.
use super::*;
use std::{borrow::Cow, sync::Arc};
use videron_map::legacy_content::Drawing;
use videron_map::storage::{Fragment, SharedConflict};

fn button(
    id: &'static str,
    action: Command,
    p: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    session_panel::password_control(id, p)
        .on_click(cx.listener(move |v, _, w, cx| v.catalog_action(action.clone(), w, cx)))
}

fn field(text: &Cow<'static, str>) -> SharedString {
    match text {
        Cow::Borrowed(s) => crate::tr(s),
        Cow::Owned(s) => s.clone().into(),
    }
}

fn fragment(value: &Fragment, p: Palette, tone: u32) -> Div {
    let highlights = value.mark.clone().map(|range| {
        (
            range,
            HighlightStyle {
                background_color: Some(tint(tone, 0x38).into()),
                color: Some(rgb(p.highlight).into()),
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            },
        )
    });
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .px_2()
        .py_1()
        .text_size(px(13.))
        .line_height(px(19.))
        .when(matches!(value.text, Cow::Borrowed(_)), |d| {
            d.text_color(rgb(p.muted))
        })
        .child(StyledText::new(field(&value.text)).with_highlights(highlights))
}

// Cache converted thumbnails for the lifetime of this rendered scene only.
// The state owns the drawing, keeping the key unique until it is discarded.
#[derive(IntoElement)]
struct CanvasPreview {
    scene: Arc<Drawing>,
    pictures: Arc<Vec<Option<::image::RgbaImage>>>,
    palette: Palette,
}

impl RenderOnce for CanvasPreview {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = ("sync-canvas", Arc::as_ptr(&self.scene) as usize);
        let cover = w.use_keyed_state(key, cx, |_, _| {
            let images = self
                .pictures
                .iter()
                .map(|pic| {
                    pic.as_ref()
                        .map(|p| Arc::new(RenderImage::new([::image::Frame::new(p.clone())])))
                })
                .collect();
            crate::tile_preview::Cover::Scene(self.scene, Arc::new(images), false)
        });
        cover.read(cx).render(self.palette)
    }
}

fn jump(forward: bool, p: Palette, cx: &mut Context<MapView>) -> crate::session_panel::Control {
    let (id, caption, symbol) = if forward {
        ("sync-diff-next", "Следующее отличие", Symbol::Chevron)
    } else {
        ("sync-diff-prev", "Предыдущее отличие", Symbol::Back)
    };
    crate::accessible_button(
        session_panel::password_control(id, p),
        id,
        crate::tr(caption),
    )
    .child(icon(symbol, p.text))
    .on_click(cx.listener(move |v, _, _, cx| {
        let watch = &mut v.io.shared;
        if let Some(c) = &mut watch.conflict {
            let diff = &mut c.comparison;
            let n = diff.rows.len();
            if n > 1 {
                diff.cursor = if forward {
                    (diff.cursor + 1) % n
                } else {
                    (diff.cursor + n - 1) % n
                };
                watch.comparison_scroll.scroll_to_top_of_item(diff.cursor);
                cx.notify();
            }
        }
    }))
}

pub(super) fn panel(
    c: &SharedConflict,
    scroll: &ScrollHandle,
    busy: bool,
    server: bool,
    p: Palette,
    cx: &mut Context<MapView>,
) -> Div {
    let item = match c.key.split(':').next() {
        Some("note") => "Заметка",
        Some("area") => "Папка",
        Some("ink") => "Рисунок",
        Some("route") => "Маршрут",
        _ => "Настройка",
    };
    let number = c.position() + 1;
    let total = c.position() + c.count;
    let multiple = total > 1;
    let tone = [p.outline[1], p.outline[3]];
    let mut versions = row();
    for (i, (id, title, text)) in [
        ("sync-local", "На этом компьютере", &c.local),
        (
            "sync-remote",
            if server {
                "С сервера"
            } else {
                "Из общей папки"
            },
            &c.remote,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let remote = i == 1;
        let selected = c.selected() == Some(remote);
        let deleted = c.comparison.deleted[i];
        let stamp = c.comparison.modified_ms[i]
            .map(crate::backup_ui::date)
            .filter(|v| v != "—");
        let preview = super::sealed_preview::control(c, remote, busy, p, cx);
        let action = if selected {
            "Выбрано"
        } else if deleted {
            "Подтвердить удаление"
        } else if multiple {
            "Выбрать"
        } else if remote {
            "Принять эту"
        } else {
            "Оставить эту"
        };
        let card = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_1()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(if selected { tone[i] } else { p.line }))
            .when(selected, |d| d.bg(tint(tone[i], 0x12)))
            .child(sub(p).text_color(rgb(tone[i])).child(crate::tr(title)))
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(field(text)),
            )
            .when_some(stamp, |card, time| {
                card.child(sub(p).truncate().child(time))
            })
            .children(preview)
            .child(
                button(id, Command::SyncChoose(remote), p, cx)
                    .bg(rgb(p.active))
                    .when(deleted, |d| d.text_color(rgb(danger(p))))
                    .when(selected, |d| {
                        d.text_color(rgb(tone[i]))
                            .child(icon(Symbol::Check, tone[i]))
                    })
                    .child(crate::tr(action)),
            );
        versions = versions.child(card);
    }
    let mut panel = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            row()
                .justify_between()
                .child(crate::tr_format(
                    "{item} · Выберите версию",
                    &[("item", &crate::tr(item))],
                ))
                .child(sub(p).child(format!("{number} / {total}"))),
        )
        .child(versions);
    if !c.comparison.rows.is_empty() {
        let n = c.comparison.rows.len();
        if n > 1 {
            panel = panel.child(
                row()
                    .justify_between()
                    .child(sub(p).child(crate::tr("Отличия")))
                    .child(
                        row()
                            .gap_1()
                            .child(jump(false, p, cx))
                            .child(sub(p).child(format!("{} / {n}", c.comparison.cursor + 1)))
                            .child(jump(true, p, cx)),
                    ),
            );
        }
        let mut details = div()
            .id(("sync-diff", c.position()))
            .track_scroll(scroll)
            .max_h(px(240.))
            .overflow_y_scroll();
        for (index, change) in c.comparison.rows.iter().enumerate() {
            let focus = n > 1 && c.comparison.cursor == index;
            let preview = c.comparison.previews.iter().find(|v| v.row == index);
            details = details.child(
                div()
                    .when(focus, |d| d.bg(tint(p.outline[1], 0x12)))
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(
                        sub(p)
                            .px_2()
                            .flex()
                            .gap_1()
                            .when(focus, |d| {
                                d.text_color(rgb(p.highlight))
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .child(crate::tr(change.label))
                            .when(!change.at.is_empty(), |d| {
                                d.child(format!("· {}", change.at))
                            }),
                    )
                    .child(
                        row()
                            .items_start()
                            .child(fragment(&change.sides[0], p, tone[0]))
                            .child(fragment(&change.sides[1], p, tone[1])),
                    )
                    .when_some(preview, |d, preview| {
                        d.child(row().px_1().py_1().children([0, 1].map(|i| {
                            let scene = preview.drawings[i].clone();
                            div()
                                .flex_1()
                                .min_w_0()
                                .h(px(124.))
                                .overflow_hidden()
                                .rounded_md()
                                .when_some(scene, |d, scene| {
                                    d.child(CanvasPreview {
                                        scene,
                                        pictures: preview.images[i].clone(),
                                        palette: p,
                                    })
                                })
                        })))
                    }),
            );
        }
        panel = panel.child(details);
        if c.comparison.more {
            panel = panel.child(sub(p).child(crate::tr_format(
                "Показаны первые {count} отличий",
                &[("count", &c.comparison.rows.len().to_string())],
            )));
        }
    }
    let mut nav = row()
        .when(c.position() > 0, |r| {
            r.child(button("sync-previous", Command::SyncPrevious, p, cx).child(crate::tr("Назад")))
        })
        .child(div().flex_1())
        .child(button("sync-later", Command::SyncLater, p, cx).child(crate::tr("Решить позже")));
    if busy {
        nav = nav
            .child(crate::activity::inline("conflict-progress", p))
            .child(sub(p).child(crate::tr("Сверяю папку…")));
    } else if multiple {
        let next = if c.count == 1 {
            "Применить решения"
        } else {
            "Далее"
        };
        nav = nav.child(
            button("sync-confirm", Command::SyncConfirm, p, cx)
                .when(c.selected().is_none(), |d| d.opacity(0.45).cursor_default())
                .bg(rgb(p.active))
                .text_color(rgb(p.highlight))
                .font_weight(FontWeight::SEMIBOLD)
                .child(crate::tr(next)),
        );
    }
    panel
        .child(if multiple && c.count == 1 && c.deletion_count() > 0 {
            sub(p).text_color(rgb(danger(p))).child(crate::tr_format(
                "После синхронизации на всех устройствах будут применены выбранные версии. К удалению · {count}.",
                &[("count", &c.deletion_count().to_string())],
            ))
        } else {
            sub(p).child(crate::tr(if multiple {
                "Версия сохраняется целиком. До применения решений можно вернуться назад."
            } else {
                "Выбранная версия будет сохранена целиком."
            }))
        })
        .child(nav)
}
