//! Note details use directed, public map links. Scene edges merge both
//! directions and include neighbours inferred from shared tags.
use super::*;
use crate::{
    explorer::{icon, page_title},
    session_panel::control,
};
use std::collections::HashSet;
use videron_map::{directory::Directory, storage::Store};

#[derive(Clone, Copy)]
enum Row {
    Heading(&'static str, usize),
    Note(usize, usize, bool),
}

fn rows(store: &Store, maps: &[FolderMap], directory: &Directory, id: &str) -> Vec<Row> {
    let targets: HashSet<_> = store.public_links(id).collect();
    let mut outgoing = Vec::new();
    let mut incoming = Vec::new();
    for (page, map) in maps.iter().enumerate() {
        if !directory.contains(page) {
            continue;
        }
        for (index, note) in map.scene.nodes.iter().enumerate() {
            if note.id == id {
                continue;
            }
            if targets.contains(note.id.as_str()) {
                outgoing.push(Row::Note(page, index, true));
            }
            if store.public_links(&note.id).any(|to| to == id) {
                incoming.push(Row::Note(page, index, false));
            }
        }
    }
    let mut all = Vec::new();
    for (name, links) in [("Исходящие", outgoing), ("Входящие", incoming)] {
        if !links.is_empty() {
            all.push(Row::Heading(name, links.len()));
            all.extend(links);
        }
    }
    all
}

impl MapView {
    pub(super) fn editor_links(&self, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let (Some(id), Some(store), Some(page)) = (
            self.preview_id(),
            &self.io.store,
            self.idx.checked_sub(FOLDERS),
        ) else {
            return div().into_any_element();
        };
        let popup = div()
            .id("editor-links-panel")
            .absolute()
            .right(px(12.))
            .top(px(2.))
            .w(px(320.))
            .max_w(relative(0.94))
            .max_h(relative(0.96))
            .flex()
            .flex_col()
            .p_2()
            .gap_1()
            .rounded_lg()
            .shadow_lg()
            .border_1()
            .border_color(rgb(pal.line))
            .bg(rgb(pal.panel))
            .text_size(px(13.))
            .text_color(rgb(pal.text))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if self.location.is_some() {
            return self.links_overlay(popup.child(self.location_contents(pal, cx)), cx);
        }
        let rows = rows(store, &self.maps[FOLDERS..], &self.explorer.index, id);
        let len = rows.len();
        let entity = cx.entity();
        let source = id.to_owned();
        let list =
            uniform_list("editor-link-list", len, move |range, _, cx| {
                let v = entity.read(cx);
                range
                    .filter_map(|i| {
                        let row = div()
                            .h(px(42.))
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2();
                        match rows[i] {
                            Row::Heading(label, count) => Some(
                                row.text_color(rgb(pal.muted))
                                    .text_size(px(12.))
                                    .child(crate::tr(label))
                                    .child(count.to_string())
                                    .into_any_element(),
                            ),
                            Row::Note(page, index, outgoing) => {
                                let n = v.maps.get(FOLDERS + page)?.scene.nodes.get(index)?;
                                let target = entity.clone();
                                let expected = n.id.clone();
                                let remove = entity.clone();
                                let from = source.clone();
                                let to = expected.clone();
                                Some(
                                    row.id(("editor-link", i))
                                        .cursor_pointer()
                                        .rounded_md()
                                        .hover(move |s| s.bg(rgb(pal.active)))
                                        .child(icon(false, pal.muted))
                                        .child(
                                            div()
                                                .min_w_0()
                                                .flex_1()
                                                .flex()
                                                .flex_col()
                                                .child(div().truncate().child(
                                                    crate::protected_title::label(
                                                        ("link-mask", i),
                                                        n.locked,
                                                        pal.text,
                                                        || n.title.clone(),
                                                    ),
                                                ))
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .text_size(px(11.))
                                                        .text_color(rgb(pal.muted))
                                                        .child(page_title(&v.maps, page)),
                                                ),
                                        )
                                        .when(outgoing, |d| {
                                            d.child(
                                                crate::library_tools::tracked(
                                                    div().id(("remove-link", i)),
                                                    format!("remove-link-{i}"),
                                                )
                                                .rounded_md()
                                                .py_1()
                                                .px_2()
                                                .text_size(px(11.))
                                                .text_color(rgb(pal.muted))
                                                .hover(move |d| {
                                                    d.bg(rgb(pal.line)).text_color(rgb(pal.text))
                                                })
                                                .child(crate::tr("Убрать"))
                                                .on_click(move |_, w, cx| {
                                                    cx.stop_propagation();
                                                    remove.update(cx, |v, cx| {
                                                        v.change_connection(
                                                            &from, &to, false, w, cx,
                                                        )
                                                    })
                                                }),
                                            )
                                        })
                                        .on_click(move |_, w, cx| {
                                            target.update(cx, |v, cx| {
                                                if v.maps
                                                    .get(FOLDERS + page)
                                                    .and_then(|m| m.scene.nodes.get(index))
                                                    .is_some_and(|n| n.id == expected)
                                                {
                                                    v.links_panel = false;
                                                    v.follow_editor_link(page, index, w, cx);
                                                }
                                            })
                                        })
                                        .into_any_element(),
                                )
                            }
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .size_full();

        // The current private note is available only while it is unlocked.
        // Never look up other notes' hidden titles, tags or text.
        let tags = self
            .io
            .private
            .as_ref()
            .filter(|n| n.id() == id)
            .and_then(|n| n.editor_note())
            .or_else(|| store.public_note(id))
            .and_then(|n| n["tags"].as_array());
        let path = self.explorer.index.path(page);
        let folder = page_title(&self.maps, page);
        let parent = path
            .get(..path.len().saturating_sub(1))
            .unwrap_or_default()
            .iter()
            .rev()
            .take(3)
            .rev()
            .map(|&page| page_title(&self.maps, page))
            .collect::<Vec<_>>()
            .join("  ›  ");
        let popup = popup
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .pl_2()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::tr("Папка и связи")),
                    )
                    .child(
                        crate::library_tools::tracked(
                            control("editor-links-close", pal, false),
                            "editor-links-close",
                        )
                        .child("×")
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.close_details();
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .id("editor-parent-folder")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .bg(rgb(pal.bg))
                    .hover(move |s| s.bg(rgb(pal.active)))
                    .child(icon(true, pal.muted))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .when(!parent.is_empty(), |d| {
                                d.child(
                                    div()
                                        .truncate()
                                        .text_size(px(11.))
                                        .text_color(rgb(pal.muted))
                                        .child(parent),
                                )
                            })
                            .child(div().truncate().child(folder))
                            .when_some(
                                editor_location::detail(&self.maps[self.idx], id),
                                |d, cell| {
                                    d.child(
                                        div()
                                            .truncate()
                                            .text_size(px(11.))
                                            .text_color(rgb(pal.muted))
                                            .child(cell),
                                    )
                                },
                            ),
                    )
                    .child(div().text_color(rgb(pal.muted)).child("›"))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.links_panel = false;
                        v.act(Action::Browse(Browse::Jump(page)), w, cx)
                    })),
            )
            .when(self.editors.current.is_some(), |d| {
                d.child(self.change_location_button(pal, cx))
            })
            .when_some(tags.filter(|tags| !tags.is_empty()), |d, tags| {
                d.child(
                    div()
                        .id("editor-tag-list")
                        .max_h(px(80.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .py_1()
                        .children(tags.iter().filter_map(|t| t.as_str()).enumerate().map(
                            |(i, tag)| {
                                let tag = tag.trim_start_matches('#').to_lowercase();
                                div()
                                    .id(("side-tag", i))
                                    .cursor_pointer()
                                    .hover(move |d| d.bg(rgb(pal.hover())))
                                    .rounded_md()
                                    .bg(rgb(pal.active))
                                    .max_w_full()
                                    .truncate()
                                    .px_2()
                                    .py_1()
                                    .text_size(px(12.))
                                    .child(format!("#{tag}"))
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.open_tag(tag.clone(), None, w, cx)
                                    }))
                            },
                        )),
                )
            })
            .child(
                crate::library_tools::tracked(
                    control("add-note-link", pal, false),
                    "add-note-link",
                )
                .w_full()
                .flex_shrink_0()
                .bg(rgb(pal.active))
                .child(crate::tr("＋  Добавить связь"))
                .on_click(cx.listener(|v, _, w, cx| {
                    if let Some(source) = v.preview_id().map(String::from) {
                        v.link_picker(source, w, cx)
                    }
                })),
            )
            .when(len > 0, |d| {
                d.child(div().h(px(len.min(8) as f32 * 42.)).min_h_0().child(list))
            })
            .when(len == 0, |d| {
                d.child(
                    div()
                        .p_2()
                        .text_color(rgb(pal.muted))
                        .child(crate::tr("Связей с другими заметками нет")),
                )
            });
        self.links_overlay(popup, cx)
    }

    fn links_overlay(&self, popup: Stateful<Div>, cx: &mut Context<Self>) -> AnyElement {
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(58.))
            .bottom_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, _, cx| {
                    v.links_panel = false;
                    cx.notify();
                }),
            )
            .child(popup)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Directory, Row, Store, rows};
    #[test]
    fn editor_distinguishes_directions_across_folders_and_ignores_shared_tags() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("library.json");
        let file = Store::create_personal(&path)
            .unwrap()
            .store
            .add_demo()
            .unwrap();
        let maps = &file.file.maps;
        let dir = Directory::new(maps);
        let contents = |id| {
            rows(&file.store, maps, &dir, id)
                .into_iter()
                .map(|r| match r {
                    Row::Heading(name, count) => format!("{name} {count}"),
                    Row::Note(page, index, _) => maps[page].scene.nodes[index].id.clone(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(contents("brief"), ["Исходящие 2", "palette", "poster"]);
        assert_eq!(
            contents("review"),
            ["Исходящие 1", "done", "Входящие 1", "draft"]
        );
        assert_eq!(contents("blue"), ["Входящие 1", "poster"]);
    }
}
