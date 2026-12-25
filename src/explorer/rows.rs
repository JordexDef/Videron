//! Virtual rows shared by the folder tree and the list. Only visible rows
//! should touch note data or create controls. The decoration layer never
//! changes the measured row height used for drag targets and keyboard focus.
use super::*;

const FOLD_WIDTH: f32 = 20.;
const MAX_INDENT: usize = 6;
const INDENT_STEP: f32 = 13.;

fn indentation(depth: usize) -> f32 {
    5. + depth.min(MAX_INDENT) as f32 * INDENT_STEP
}

// Draw centred chevrons instead of relying on the baseline and fallback
// font of two unrelated Unicode characters. GPUI caches the two SVG masks.
fn chevron(closed: bool, color: u32) -> impl IntoElement {
    const RIGHT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12">
        <path d="M4.5 2.8 7.7 6 4.5 9.2" fill="none" stroke="black" stroke-width="1.4"
         stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
    const DOWN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12">
        <path d="M2.8 4.5 6 7.7 9.2 4.5" fill="none" stroke="black" stroke-width="1.4"
         stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
    svg()
        .data(if closed { RIGHT } else { DOWN }.as_bytes())
        // GPUI paints inline SVGs only when the element has its own tint.
        .text_color(rgb(color))
        .size(px(12.))
        .flex_shrink_0()
}

/// Hover tools cover the tail of a tree row. Use the same opaque fill as
/// the row below, so long names never show through the action icons.
struct RowTools {
    background: Rgba,
    secondary: u32,
    has_track: bool,
}

impl MapView {
    // One canvas per visible nested row. No ancestor walks or one-element-
    // per-level allocation, even for an import with thousands of levels.
    fn branches(&self, index: usize, row: Row, pal: Palette) -> impl IntoElement + use<> {
        let depth = row.depth.min(MAX_INDENT);
        let next = self.explorer.rows.get(index + 1).map_or(0, |r| r.depth);
        canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                let ink = rgb(pal.muted).alpha(0.23);
                for level in 0..depth {
                    let x = indentation(level) + FOLD_WIDTH * 0.5;
                    let origin = bounds.origin + point(px(x), px(0.));
                    let height = if level < next {
                        TREE_ROW
                    } else {
                        TREE_ROW * 0.5
                    };
                    w.paint_quad(fill(Bounds::new(origin, size(px(1.), px(height))), ink));
                }
            },
        )
        .absolute()
        .inset_0()
    }

    fn row(
        &self,
        handle: Entity<Self>,
        index: usize,
        row: Row,
        tree: bool,
        pal: Palette,
        show_trends: bool,
        cx: &App,
    ) -> AnyElement {
        let page = row.page;
        if row.note.is_none() && row.track.is_some() {
            let item = self.track_row(handle, index, row, pal);
            return div()
                .relative()
                .w_full()
                .h(px(TREE_ROW))
                .child(item)
                .child(self.branches(index, row, pal))
                .into_any_element();
        }
        let map = &self.maps[FOLDERS + page];
        let note = row.note.map(|i| &map.scene.nodes[i]);
        let matched = match row.note {
            Some(i) => self.map_search_match(FOLDERS + page, i),
            None => self.map_search_folder(FOLDERS + page),
        };
        let selectable = crate::row_selection::selectable(row);
        let global = self.listing() && self.explorer.scope.global() && self.preview.is_none();
        let checked = self.explorer.selection.contains(row, &self.maps[FOLDERS..]);
        // The current folder is a location. A batch or a map selection
        // inside it should not make the folder look selected as well.
        let here = !global && FOLDERS + page == self.idx;
        let current_folder = tree && here && row.is_folder() && self.preview.is_none();
        let active = checked
            || here
                && self.explorer.selection.is_empty()
                && note.map_or(current_folder, |n| match self.preview {
                    Some(i) => row.note == Some(i),
                    None => n.selected,
                });
        let hot = note.is_none() && self.drop_folder() == Some(page);
        let hover = tree && self.explorer.paired_row(row) && self.draft.is_none();
        let color = if hot {
            pal.panel
        } else if active {
            pal.highlight
        } else if matched {
            pal.search
        } else {
            pal.text
        };
        let secondary = if hot { pal.panel } else { pal.muted };
        let selected = checked || (active && !current_folder);
        let accent = pal.accent();
        let background = if hot {
            rgb(pal.highlight)
        } else if selected {
            rgb(pal.selection())
        } else if tree && current_folder {
            rgb(pal.panel).blend(rgb(accent).alpha(0.085))
        } else if hover {
            rgb(pal.active)
        } else {
            rgb(pal.line)
        };
        // One lookup suffices for ordinary notes. A missing public record
        // can also be a new note awaiting its first save.
        let store = self.io.store.as_ref();
        let public = note
            .filter(|n| !n.locked)
            .and_then(|n| store?.public_note(&n.id));
        let private = note.is_some_and(|n| {
            n.locked || public.is_none() && store.is_some_and(|s| s.protected(&n.id))
        });
        let name = match note {
            Some(_) if private => crate::tr("Зашифрованная заметка"),
            Some(n) => SharedString::from(n.title.clone()),
            None => SharedString::from(page_title(&self.maps, page)),
        };
        let leased = note
            .filter(|_| private)
            .and_then(|n| self.visible_private_caption(&n.id, cx));
        let title = crate::protected_title::decorative_label(
            (if tree { "tree-mask" } else { "list-mask" }, index),
            private && leased.is_none(),
            color,
            || {
                leased
                    .map(|t| SharedString::from(t.to_owned()))
                    .unwrap_or_else(|| name.clone())
            },
        );
        let mut line = div()
            .id((if tree { "tree-row" } else { "list-row" }, index))
            .role(if tree {
                accesskit::Role::TreeItem
            } else {
                accesskit::Role::ListBoxOption
            })
            .aria_label(name)
            .aria_selected(active)
            .when(tree, |d| d.aria_level(row.depth + 1))
            .when(tree && self.explorer.tree_focused(index), |d| {
                d.aria_active_descendant()
            })
            .on_a11y_action(
                accesskit::Action::Click,
                row_action(&handle, index, row, tree, None),
            )
            .group("note-row")
            .relative()
            .h(px(if tree { TREE_ROW } else { LIST_ROW }))
            .w_full()
            .flex()
            .items_center()
            .text_color(rgb(color))
            .text_size(px(if tree { 13. } else { 14. }))
            .when(tree, |d| {
                d.pl(px(indentation(row.depth)))
                    .pr_2()
                    .rounded_md()
                    .when(row.depth > 0, |d| d.child(self.branches(index, row, pal)))
            })
            .when(!tree, |d| {
                d.px(px(12.)).border_b_1().border_color(rgb(pal.divider()))
            })
            .when(active || hover || hot || current_folder, |d| {
                d.bg(background)
            })
            .when(!hot && current_folder && !checked, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(6.))
                        .bottom(px(6.))
                        .w(px(2.))
                        .rounded_full()
                        .bg(rgb(accent)),
                )
            })
            .when(hover && !hot && !current_folder, |d| {
                d.child(crate::paired_hover::indicator(pal))
            })
            .when(!active && !hot, |d| d.hover(move |d| d.bg(background)))
            .when(tree && self.explorer.tree_focused(index), |d| {
                d.child(crate::tree_keys::focus_ring(pal))
            })
            // Same gutter across indentation levels. Never shorten the title
            // or shift the fold button when map search is toggled.
            .when(matched && !hot, |d| {
                #[cfg(feature = "screenshots")]
                let d = if tree {
                    let id = note.map_or(map.id.as_str(), |n| n.id.as_str());
                    crate::library_checks::watch_filter(d, format!("tree-hit-{id}"))
                } else {
                    d
                };
                let height = if tree { TREE_ROW } else { LIST_ROW };
                d.child(
                    div()
                        .absolute()
                        .left(px(3.))
                        .top(px((height - 6.) * 0.5))
                        .size(px(6.))
                        .rounded_full()
                        .when(note.is_some(), |m| m.bg(rgb(pal.search)))
                        .when(note.is_none(), |m| {
                            m.border_1().border_color(rgb(pal.search))
                        }),
                )
            });
        if tree {
            let fold = note.is_none() && has_tree_children(map);
            if fold {
                let expanded = !self.explorer.collapsed.contains(&page);
                line = line.aria_expanded(expanded).on_a11y_action(
                    if expanded {
                        accesskit::Action::Collapse
                    } else {
                        accesskit::Action::Expand
                    },
                    row_action(&handle, index, row, true, Some(Browse::Fold(page))),
                );
            }
            let h = handle.clone();
            line = line.child(
                div()
                    .flex_shrink_0()
                    .w(px(FOLD_WIDTH))
                    .h_full()
                    .flex()
                    .justify_center()
                    .items_center()
                    .id(("fold", index))
                    .when(fold, |d| {
                        d.cursor_pointer()
                            .rounded_sm()
                            .when(!hot, |d| d.hover(move |d| d.bg(rgb(pal.active))))
                            .child(chevron(self.explorer.collapsed.contains(&page), secondary))
                            .on_click(move |_, w, cx| {
                                h.update(cx, |v, cx| {
                                    v.act(Action::Browse(Browse::Fold(page)), w, cx)
                                })
                            })
                    }),
            );
        } else if selectable {
            line = line.child(list_checkbox(
                handle.clone(),
                index,
                row,
                checked,
                pal,
                secondary,
            ));
        }
        let mut label = div().flex().flex_col().min_w_0().flex_1().child(
            div()
                .truncate()
                .when(active || (!tree && note.is_none()), |d| {
                    d.font_weight(FontWeight::SEMIBOLD)
                })
                .child(title),
        );
        if !tree && let Some(n) = note {
            // Only use the public projection. Never read a parked draft, a
            // private editor or the full source of a large data note here.
            let draft = !private && self.quick.has_draft(&n.id);
            let snippet = if private {
                crate::tr_owned("Зашифровано")
            } else {
                snippet(&n.plain)
            };
            if draft || !snippet.trim().is_empty() {
                label = label.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_size(px(12.))
                        .text_color(rgb(secondary))
                        .when(draft, |d| {
                            d.child(
                                div()
                                    .truncate()
                                    .text_color(rgb(pal.highlight))
                                    .child(crate::tr("Несохранённый черновик")),
                            )
                        })
                        .child(div().min_w_0().flex_1().truncate().child(snippet)),
                );
            }
        }
        // Only folder rows carry an actual stage and column. The global
        // list delegates assignment to the row menu.
        let has_track = !tree
            && !self.explorer.scope.global()
            && (self.explorer.selection.is_empty()
                || active && self.explorer.selection.stage_source == Some(page))
            && note.is_some()
            && map.grids.iter().any(|g| g.is_track());
        // Keep a destination legible until the drop completes.
        let actions = (!hot).then(|| {
            self.row_actions(
                &handle,
                index,
                row,
                tree,
                pal,
                RowTools {
                    background,
                    secondary,
                    has_track,
                },
            )
        });
        let seated = note.is_some_and(|n| map.scene.seated(n));
        let trend = note
            .filter(|_| show_trends && !private && !hot)
            .and_then(|n| self.note_metric(&n.id))
            .and_then(|values| crate::map_metrics_ui::paint::list_trend(values, pal));
        let for_menu = handle.clone();
        let line = line
            .when(selectable, |d| {
                d.on_mouse_down(MouseButton::Right, move |e, w, cx| {
                    for_menu.update(cx, |v, cx| {
                        v.open_row_menu(row, tree, pos(e.position), w, cx)
                    });
                    cx.stop_propagation();
                })
            })
            .child(
                div()
                    .id((if tree { "tree-open" } else { "list-open" }, index))
                    .h_full()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(if tree { 6. } else { 8. }))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                        handle.update(cx, |v, cx| {
                            v.press_row(row, tree, e, w, cx);
                        })
                    })
                    .child(match note {
                        Some(n) => {
                            if private {
                                let tint = if hot {
                                    color
                                } else {
                                    note_style::icon_tint(n, pal)
                                };
                                library_sidebar::icon(library_sidebar::Icon::Lock, 15., tint)
                                    .into_any_element()
                            } else {
                                let kind = public
                                    .and_then(|record| record["type"].as_str())
                                    .unwrap_or("text");
                                let tint = if hot {
                                    color
                                } else {
                                    note_style::symbol_tint(n, kind, pal)
                                };
                                tab_icon::sized_note(kind, n.appearance.icon, tint, 15.)
                            }
                        }
                        None => {
                            let tint = if hot {
                                color
                            } else if tree && (active || current_folder) {
                                accent
                            } else if active {
                                color
                            } else {
                                pal.muted
                            };
                            library_sidebar::icon(library_sidebar::Icon::Folder, 16., tint)
                                .into_any_element()
                        }
                    })
                    .child(label)
                    .when_some(trend, |d, trend| d.child(trend))
                    .when(seated || note.is_some_and(|n| n.pinned), |d| {
                        if !tree && seated {
                            d.child(crate::library_tools::icon(
                                crate::library_tools::Icon::Grid,
                                secondary,
                            ))
                        } else {
                            d.child(crate::tab_icon::pin(secondary))
                        }
                    })
                    .when(
                        !tree && note.is_some() && self.explorer.scope.global(),
                        |d| {
                            d.child(
                                div()
                                    .max_w(relative(0.32))
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(rgb(secondary))
                                    .child(self.short_row_path(page)),
                            )
                        },
                    )
                    .when(tree && checked, |d| {
                        d.child(crate::library_tools::icon(
                            crate::library_tools::Icon::Check,
                            if hot { color } else { accent },
                        ))
                    })
                    .when(note.is_none(), |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(11.))
                                .text_color(rgb(secondary))
                                .child(if tree {
                                    (map.scene.nodes.len() + map.markers.len()).to_string()
                                } else {
                                    format!(
                                        "{}  ›",
                                        quantity(
                                            map.scene.nodes.len() + map.markers.len(),
                                            ["элемент", "элемента", "элементов"]
                                        )
                                    )
                                }),
                        )
                    }),
            );
        line.children(actions).into_any_element()
    }

    fn short_row_path(&self, page: usize) -> String {
        // Bound work by the displayed tail, even for deep imports.
        let mut parents = self.explorer.index.ancestors(page);
        let mut path: Vec<_> = parents
            .by_ref()
            .take(3)
            .take_while(|&p| p != 0 || page == 0)
            .map(|p| page_title(&self.maps, p))
            .collect();
        if parents.next().is_some_and(|p| p != 0) {
            path.push("…".to_string());
        }
        path.reverse();
        path.join("  ›  ")
    }

    fn row_actions(
        &self,
        handle: &Entity<Self>,
        index: usize,
        row: Row,
        tree: bool,
        pal: Palette,
        tools: RowTools,
    ) -> Div {
        let RowTools {
            background,
            secondary,
            has_track,
        } = tools;
        let page = row.page;
        let note = row.note.map(|i| &self.maps[FOLDERS + page].scene.nodes[i]);
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .when(tree, |d| {
                d.absolute()
                    .right(px(6.))
                    .top(px((TREE_ROW - 24.) / 2.))
                    .pl(px(2.))
                    .bg(background)
                    .invisible()
                    .group_hover("note-row", |d| d.visible())
            })
            .when(
                note.is_some() && self.explorer.selection.is_empty() && self.can_connect(),
                |d| {
                    d.when_some(note, |d, n| {
                        let id = n.id.clone();
                        let for_link = handle.clone();
                        d.child(
                            div()
                                .id((if tree { "tree-link" } else { "list-link" }, index))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap_1()
                                .h(px(24.))
                                .px_1()
                                .cursor_pointer()
                                .rounded_md()
                                .hover(move |d| d.bg(rgb(pal.active)))
                                .child(crate::library_tools::icon(
                                    crate::library_tools::Icon::Link,
                                    secondary,
                                ))
                                .when(!tree, |d| {
                                    d.child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(rgb(secondary))
                                            .child(crate::tr("Связать")),
                                    )
                                })
                                .on_click(move |_, w, cx| {
                                    cx.stop_propagation();
                                    for_link.update(cx, |v, cx| v.link_picker(id.clone(), w, cx));
                                }),
                        )
                    })
                },
            )
            .when(
                row.is_folder() && self.explorer.selection.is_empty() && self.can_offer_note(),
                |d| {
                    let for_create = handle.clone();
                    d.child(
                        div()
                            .id((if tree { "tree-create" } else { "list-create" }, index))
                            .size(px(24.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .cursor_pointer()
                            .tooltip(move |_, cx| {
                                cx.new(move |_| library_tools::Hint("Создать в папке", pal))
                                    .into()
                            })
                            .hover(move |d| d.bg(rgb(pal.active)))
                            .child(library_tools::icon(library_tools::Icon::Plus, secondary))
                            .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                                cx.stop_propagation();
                                for_create.update(cx, |v, cx| {
                                    v.folder_creation(page, pos(e.position), w, cx)
                                });
                            }),
                    )
                },
            )
            .when(has_track, |d| {
                d.child(self.stage_button(handle.clone(), row, index, pal))
            })
            .when(crate::row_selection::selectable(row), |d| {
                let more = handle.clone();
                d.child(
                    div()
                        .id((if tree { "tree-more" } else { "list-more" }, index))
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_md()
                        .text_color(rgb(secondary))
                        .cursor_pointer()
                        .hover(move |d| d.bg(rgb(pal.active)).text_color(rgb(pal.text)))
                        .child("⋯")
                        .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                            cx.stop_propagation();
                            more.update(cx, |v, cx| {
                                v.open_row_menu(row, tree, pos(e.position), w, cx)
                            });
                        }),
                )
            })
    }

    pub(super) fn rows_view(&self, tree: bool, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let count = if tree {
            self.explorer.rows.len()
        } else {
            self.explorer.entries.len()
        };
        let entity = cx.entity();
        uniform_list(
            if tree { "tree-body" } else { "list-body" },
            count,
            move |range, w, cx| {
                let v = entity.read(cx);
                let show_trends = !tree && v.map_size(w).x >= 740.;
                let rows = if tree {
                    &v.explorer.rows
                } else {
                    &v.explorer.entries
                };
                range
                    .filter_map(|i| {
                        rows.get(i)
                            .map(|&r| v.row(entity.clone(), i, r, tree, pal, show_trends, cx))
                    })
                    .collect()
            },
        )
        .track_scroll(if tree {
            &self.explorer.scroll
        } else {
            &self.explorer.list_scroll
        })
        .size_full()
        .into_any_element()
    }
}

// A note can still be active on its map without belonging to the batch.
fn list_checkbox(
    select: Entity<MapView>,
    index: usize,
    row: Row,
    checked: bool,
    pal: Palette,
    secondary: u32,
) -> impl IntoElement {
    let accent = pal.accent();
    div()
        .id(("list-check", index))
        .w(px(24.))
        .mr(px(8.))
        .h_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(
            div()
                .size(px(17.))
                .rounded(px(4.))
                .border_1()
                .border_color(rgb(if checked { accent } else { secondary }))
                .flex()
                .items_center()
                .justify_center()
                .when(checked, |d| {
                    d.bg(rgb(accent)).child(crate::library_tools::icon(
                        crate::library_tools::Icon::Check,
                        pal.panel,
                    ))
                }),
        )
        .on_mouse_down(MouseButton::Left, move |e, w, cx| {
            cx.stop_propagation();
            select.update(cx, |v, cx| {
                if v.listing() && v.preview.is_none() {
                    v.focus.focus(w, cx);
                    let mods = e.modifiers;
                    v.choose_row(
                        row,
                        false,
                        mods.shift,
                        !mods.shift || mods.control || mods.platform,
                    );
                    cx.notify();
                }
            });
        })
}

fn snippet(plain: &str) -> String {
    let mut chars = plain.chars();
    let mut text: String = chars
        .by_ref()
        .take(320)
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    if chars.next().is_some() && !text.trim().is_empty() {
        text.push('…');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{FOLD_WIDTH, MAX_INDENT, indentation, snippet};

    #[test]
    fn very_deep_folders_leave_room_for_text_on_the_narrowest_tree() {
        let label_space = 200. - indentation(usize::MAX) - FOLD_WIDTH - 16. - 6. - 8.;
        assert!(label_space > 60.);
        assert_eq!(indentation(usize::MAX), indentation(MAX_INDENT));
    }

    #[test]
    fn list_preview_stops_after_320_unicode_characters_without_splitting_a_scalar() {
        let text = "д".repeat(319);
        assert_eq!(snippet(&format!("{text}\n")), format!("{text} "));
        assert_eq!(snippet(&format!("{text}🌱!")), format!("{text}🌱…"));
        assert!(snippet(&"\n".repeat(400)).trim().is_empty());
    }
}
