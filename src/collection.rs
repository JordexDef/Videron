//! Workspace-wide lists are projections over live maps. They never own notes.
//! Store only page and slot addresses, and rebuild them with the explorer.
use super::*;
use std::cmp::Reverse;
use videron_map::{
    directory::{Directory, Item as Row},
    storage::Store,
};

mod menu;
pub(super) use menu::Menu;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum Scope {
    #[default]
    Folder,
    All,
    Pinned,
}

impl Scope {
    pub fn global(self) -> bool {
        self != Self::Folder
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Folder => "В этой папке",
            Self::All => "Все заметки",
            Self::Pinned => "Закреплённые",
        }
    }
    pub fn empty_label(self) -> &'static str {
        match self {
            Self::Folder => "Здесь пока нет заметок или вложенных папок",
            Self::All => "В этом пространстве пока нет заметок",
            Self::Pinned => "Чтобы закрепить заметку, выберите «Закрепить» в меню строки.",
        }
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct Counts {
    pub all: usize,
    pub pinned: usize,
}

impl Counts {
    fn get(&self, scope: Scope, page: &FolderMap) -> usize {
        match scope {
            Scope::All => self.all,
            Scope::Pinned => self.pinned,
            Scope::Folder => page.scene.nodes.len() + page.markers.len(),
        }
    }
}

// Read the timestamp once per matching item. No title, body or path is
// copied into the sorting keys. Equal timestamps retain stable scene order.
fn collect(
    maps: &[FolderMap],
    index: &Directory,
    scope: Scope,
    store: Option<&Store>,
) -> (Counts, Vec<Row>) {
    let mut counts = Counts::default();
    let mut order = Vec::new();
    for (page, map) in maps.iter().enumerate().filter(|(p, _)| index.contains(*p)) {
        counts.all += map.scene.nodes.len();
        for (i, n) in map.scene.nodes.iter().enumerate() {
            let pinned = n.pinned || map.scene.seated(n);
            counts.pinned += usize::from(pinned);
            if scope == Scope::All || (scope == Scope::Pinned && pinned) {
                let date = store.map_or(0, |s| videron_map::folder_tiles::modified(s, &n.id));
                order.push((Reverse(date), page, i));
            }
        }
    }
    order.sort_unstable();
    let rows = order
        .into_iter()
        .map(|(_, page, i)| Row {
            page,
            note: Some(i),
            depth: 0,
            track: None,
            column: None,
        })
        .collect();
    (counts, rows)
}

impl MapView {
    pub(super) fn refresh_collection(&mut self) {
        let maps = &self.maps[FOLDERS..];
        let nav = &mut self.explorer;
        let scope = if nav.list { nav.scope } else { Scope::Folder };
        let (counts, rows) = collect(maps, &nav.index, scope, self.io.store.as_ref());
        nav.counts = counts;
        if nav.list {
            nav.entries = if scope.global() {
                rows
            } else {
                nav.index.list_items(maps, self.idx - FOLDERS)
            };
        }
    }

    pub(super) fn collection_links(&self, pal: Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        [Scope::All, Scope::Pinned]
            .into_iter()
            .map(|scope| {
                let active = self.listing()
                    && self.explorer.scope == scope
                    && self.preview.is_none()
                    && !self.tasks.open;
                let number = self.explorer.counts.get(scope, &self.maps[self.idx]);
                let (id, icon) = if scope == Scope::Pinned {
                    (
                        "sidebar-pinned",
                        tab_icon::pin(if active { pal.text } else { pal.muted }),
                    )
                } else {
                    (
                        "sidebar-all",
                        library_sidebar::icon(library_sidebar::Icon::Layers, 17., pal.muted)
                            .into_any_element(),
                    )
                };
                crate::accessible_button(
                    div().id(id),
                    id,
                    format!("{} · {number}", tr(scope.label())).into(),
                )
                .aria_toggled(active.into())
                .mx(px(12.))
                .h(px(34.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(11.))
                .rounded_md()
                .cursor_pointer()
                .when(active, |d| d.bg(rgb(pal.active)))
                .hover(move |d| d.bg(rgb(pal.active)))
                .child(
                    div()
                        .w(px(17.))
                        .flex_shrink_0()
                        .flex()
                        .justify_center()
                        .child(icon),
                )
                .child(
                    div()
                        .truncate()
                        .min_w_0()
                        .flex_1()
                        .text_size(px(13.))
                        .child(tr(scope.label())),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(pal.muted))
                        .child(number.to_string()),
                )
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.act(Action::Browse(Browse::Collection(scope)), w, cx)
                }))
                .into_any_element()
            })
            .collect()
    }

    pub(super) fn collection_filters(&self, pal: Palette, cx: &mut Context<Self>) -> Div {
        let mut header = div()
            .flex()
            .items_center()
            .h(px(42.))
            .flex_shrink_0()
            .gap_1()
            .border_b_1()
            .border_color(rgb(pal.line));
        for (i, scope) in [Scope::Folder, Scope::All, Scope::Pinned]
            .into_iter()
            .enumerate()
        {
            let active = self.explorer.scope == scope;
            let count = self.explorer.counts.get(scope, &self.maps[self.idx]);
            let label = if scope == Scope::Folder && self.idx > FOLDERS {
                self.maps[self.idx].title.clone().into()
            } else {
                tr(scope.label())
            };
            header = header.child(
                div()
                    .id(("collection", i))
                    .min_w_0()
                    .h(px(28.))
                    .flex()
                    .gap_2()
                    .items_center()
                    .rounded_md()
                    .px_2()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(rgb(if active { pal.text } else { pal.muted }))
                    .when(active, |d| {
                        d.bg(rgb(pal.active)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(move |d| d.bg(rgb(pal.active)))
                    .child(div().truncate().max_w(px(185.)).child(label))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(pal.muted))
                            .child(count.to_string()),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.act(Action::Browse(Browse::Collection(scope)), w, cx)
                    })),
            );
        }
        header.when(
            self.can_offer_note() && self.explorer.selection.is_empty(),
            |d| {
                let page = if self.explorer.scope.global() {
                    0
                } else {
                    self.idx - FOLDERS
                };
                d.child(div().flex_1()).child(
                    div()
                        .id("list-create-note")
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .h(px(28.))
                        .px_2()
                        .rounded_md()
                        .text_size(px(12.))
                        .text_color(rgb(pal.text))
                        .cursor_pointer()
                        .hover(move |d| d.bg(rgb(pal.active)))
                        .child(library_tools::icon(library_tools::Icon::Plus, pal.text))
                        .child(tr("Создать"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                                cx.stop_propagation();
                                v.folder_creation(page, pos(e.position), w, cx);
                            }),
                        ),
                )
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Counts, Directory, FolderMap, Scene, Scope, collect};
    #[test]
    fn large_collection_counts_live_and_locked_rows_only_once() {
        let mut map = FolderMap::default();
        let mut node = Scene::demo().nodes.remove(0);
        node.plain.clear();
        for i in 0..10_000 {
            node.id = i.to_string();
            node.pinned = i % 5 == 0;
            node.locked = i % 10 == 0;
            map.scene.nodes.push(node.clone());
        }
        let mut detached = FolderMap::default();
        node.pinned = true;
        node.id = "detached".into();
        detached.scene.nodes.push(node);
        let maps = [map, detached];
        let index = Directory::new(&maps);
        for (scope, len) in [
            (Scope::Folder, 0),
            (Scope::All, 10_000),
            (Scope::Pinned, 2_000),
        ] {
            let (counts, rows) = collect(&maps, &index, scope, None);
            assert_eq!(
                counts,
                Counts {
                    all: 10_000,
                    pinned: 2_000
                }
            );
            assert_eq!(rows.len(), len);
            for (i, r) in rows.iter().enumerate() {
                assert_eq!(r.page, 0);
                assert_eq!(r.note, Some(if scope == Scope::Pinned { i * 5 } else { i }));
            }
        }
    }
}
