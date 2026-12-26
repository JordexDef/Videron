//! The normal header reads at most four parents. Only opening the picker
//! materializes a deep path, and only visible rows read their labels.
use super::*;
use videron_map::directory::Directory;

const ROW: f32 = 32.;

pub(super) fn widths(available: f32, wide: bool, nested: bool, sharing: bool) -> (f32, f32) {
    let agent = if !sharing {
        0.
    } else if wide {
        144.
    } else {
        96.
    };
    let reserve = match (nested, wide) {
        (false, true) => 488.,
        (false, false) => 232.,
        (true, true) => 600.,
        (true, false) => 360.,
    };
    let search = (available - reserve - agent).clamp(128., 540.);
    // Include outer margins, inter-control gaps, tree toggle and view switch.
    let path = available - search - agent - if wide { 260. } else { 180. };
    (search, path.max(0.))
}

// None stands for the overflow button. When only one parent fits on a
// deep path, prefer the immediate parent to the root.
fn parts(parents: impl Iterator<Item = usize>, width: f32) -> Vec<Option<usize>> {
    let slots = if width >= 335. {
        3
    } else if width >= 242. {
        2
    } else if width >= 148. {
        1
    } else {
        0
    };
    let mut pages: Vec<_> = parents.take(slots + 1).map(Some).collect();
    if pages.len() > slots {
        if slots >= 2 {
            pages[slots] = Some(0);
            pages[slots - 1] = None;
        } else {
            pages[slots] = None;
        }
    }
    pages.reverse();
    pages
}

pub(crate) struct Ancestors {
    pages: Vec<usize>,
    left: f32,
    cursor: usize,
    scroll: UniformListScrollHandle,
}

impl Ancestors {
    fn new(index: &Directory, page: usize, left: f32) -> Option<Self> {
        let mut pages = index.path(page);
        pages.pop();
        (!pages.is_empty()).then(|| Self {
            pages,
            left,
            cursor: 0,
            scroll: Default::default(),
        })
    }

    fn step(&mut self, key: &str) {
        let last = self.pages.len() - 1;
        self.cursor = match key {
            "home" => 0,
            "end" => last,
            "up" => self.cursor.saturating_sub(1),
            "down" => (self.cursor + 1).min(last),
            _ => return,
        };
        self.scroll
            .scroll_to_item(self.cursor, ScrollStrategy::Nearest);
    }

    pub(crate) fn panel(
        &self,
        header_bottom: f32,
        w: &Window,
        pal: Palette,
        cx: &mut Context<MapView>,
    ) -> AnyElement {
        let view = cx.entity();
        let size = viewport(w);
        let top = header_bottom - 6.;
        let width = 314_f32.min(size.x - 16.);
        let left = self.left.clamp(8., (size.x - width - 8.).max(8.));
        let height = (ROW * self.pages.len().min(10) as f32).min((size.y - top - 52.).max(ROW));
        let list = uniform_list("ancestor-list", self.pages.len(), move |range, _, cx| {
            let v = view.read(cx);
            let Some(menu) = &v.explorer.ancestors else {
                return vec![];
            };
            range
                .filter_map(|i| {
                    let page = *menu.pages.get(i)?;
                    let entity = view.clone();
                    let item = div()
                        .id(("ancestor", page))
                        .relative()
                        .h(px(ROW))
                        .w_full()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .rounded_md()
                        .cursor_pointer()
                        .when(menu.cursor == i, |d| d.bg(rgb(pal.active)))
                        .hover(move |d| d.bg(rgb(pal.hover())))
                        .child(icon(
                            if page == 0 {
                                Symbol::Layers
                            } else {
                                Symbol::Folder
                            },
                            pal.muted,
                        ))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .text_ellipsis_middle()
                                .child(v.ancestor_label(page)),
                        )
                        .when(i != 0, |d| d.child(sub(pal).child(i.to_string())))
                        .on_click(move |_, w, cx| {
                            entity.update(cx, |v, cx| {
                                v.act(Action::Browse(Browse::Jump(page)), w, cx)
                            })
                        });
                    #[cfg(feature = "screenshots")]
                    let item = library_checks::watch_filter(item, format!("ancestor-{page}"));
                    Some(item)
                })
                .collect()
        })
        .track_scroll(&self.scroll)
        .h(px(height))
        .w_full();
        let panel = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .bg(rgb(pal.panel))
            .border_1()
            .border_color(rgb(pal.line))
            .text_size(px(13.))
            .rounded_lg()
            .shadow_md()
            .p(px(4.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                sub(pal)
                    .px_2()
                    .h(px(29.))
                    .flex()
                    .items_center()
                    .child(tr("Путь к папке")),
            )
            .child(list);
        let mut surface = div().absolute().inset_0().occlude();
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            surface = surface.on_mouse_down(
                button,
                cx.listener(|v, _, _, cx| {
                    v.explorer.ancestors = None;
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        }
        surface.child(panel).into_any_element()
    }
}

impl MapView {
    pub(crate) fn folder_path_active(&self) -> bool {
        self.idx > FOLDERS
            && self.library.profile.is_some()
            && self.editors.current.is_none()
            && self.preview.is_none()
            && !(self.listing() && self.explorer.scope.global())
    }

    fn ancestor_label(&self, page: usize) -> String {
        if page == 0 {
            self.display_space_name()
        } else {
            self.maps[FOLDERS + page].title.clone()
        }
    }

    pub(super) fn folder_path(&self, width: f32, pal: Palette, cx: &mut Context<Self>) -> Div {
        let pages = parts(
            self.explorer.index.ancestors(self.idx - FOLDERS).skip(1),
            width,
        );
        let mut path = row().min_w_0().flex_1().gap(px(2.));
        for page in pages {
            let step = if let Some(page) = page {
                let button = control(("crumb", page), pal, false)
                    .px(px(4.))
                    .relative()
                    .min_w_0()
                    .max_w(px(144.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_ellipsis_middle()
                            .child(self.ancestor_label(page)),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.act(Action::Browse(Browse::Jump(page)), w, cx)
                    }));
                #[cfg(feature = "screenshots")]
                let button = library_checks::watch_filter(button, format!("crumb-{page}"));
                button
            } else {
                let button = control("crumb-overflow", pal, self.explorer.ancestors.is_some())
                    .relative()
                    .w(px(26.))
                    .px_0()
                    .flex_shrink_0()
                    .child("⋯")
                    .tooltip(move |_, cx| {
                        cx.new(move |_| library_tools::Hint("Перейти к папке · Alt+↓", pal))
                            .into()
                    })
                    .on_click(cx.listener(|v, e: &ClickEvent, w, cx| {
                        v.open_ancestors(f32::from(e.position().x) - 13., w, cx)
                    }));
                #[cfg(feature = "screenshots")]
                let button = library_checks::watch_filter(button, "crumb-overflow");
                button
            };
            path = path.child(step).child(icon(Symbol::Chevron, pal.muted));
        }
        path.child(
            div()
                .min_w_0()
                .truncate()
                .text_ellipsis_middle()
                .text_color(rgb(pal.text))
                .font_weight(FontWeight::SEMIBOLD)
                .child(self.maps[self.idx].title.clone()),
        )
    }

    pub(crate) fn open_ancestors(&mut self, left: f32, w: &mut Window, cx: &mut Context<Self>) {
        if !self.folder_path_active()
            || self.io.blocked()
            || self.access.menu
            || self.shielded()
            || session::pending(cx)
            || self.explorer.selection.choosing
            || self.drawing.editing()
            || self.explorer.routes.open()
            || self.explorer.picker.is_some()
            || self.quick.showing()
            || self.explorer.naming.is_some()
            || self.draft.is_some()
            || self.grid_drag.is_some()
            || self.explorer.pane.drag.is_some()
            || self.scene().active()
            || self.drawing.active()
        {
            return;
        }
        self.tools = None;
        self.explorer.look.cancel_tap();
        self.explorer.ancestors = Ancestors::new(&self.explorer.index, self.idx - FOLDERS, left);
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(crate) fn ancestor_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = &mut self.explorer.ancestors else {
            return;
        };
        match e.keystroke.key.as_str() {
            "escape" => self.explorer.ancestors = None,
            "enter" if !e.is_held => {
                let page = menu.pages[menu.cursor];
                self.act(Action::Browse(Browse::Jump(page)), w, cx);
            }
            key => menu.step(key),
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Ancestors, Directory, FolderMap, folders, p, parts};

    #[test]
    fn breadcrumbs_shorten_deep_paths_without_scanning_or_repeating_the_root() {
        let chain = [17, 3, 7, 0];
        assert_eq!(
            parts(chain.into_iter(), 400.),
            [Some(0), None, Some(3), Some(17)]
        );
        assert_eq!(parts(chain.into_iter(), 280.), [Some(0), None, Some(17)]);
        assert_eq!(parts(chain.into_iter(), 175.), [None, Some(17)]);
        assert_eq!(parts(chain.into_iter(), 95.), [None]);
        assert_eq!(parts([17, 0].into_iter(), 280.), [Some(0), Some(17)]);
        assert_eq!(parts([0].into_iter(), 150.), [Some(0)]);
        assert_eq!(
            parts(
                (1..=4).chain(std::iter::from_fn(|| panic!("read past nearest four"))),
                400.
            ),
            [Some(0), None, Some(2), Some(1)]
        );
    }

    #[test]
    fn breadcrumbs_jump_by_identity_for_same_name_ancestors() {
        let mut maps: Vec<_> = (0..=40).map(|_| FolderMap::default()).collect();
        for i in 1..40 {
            maps[i - 1].markers.push(folders::Marker {
                target: i,
                title: "A".into(),
                count: 0,
                pinned: false,
                pos: p(0., 0.),
            });
        }
        let index = Directory::new(&maps);
        assert!(Ancestors::new(&index, 0, 0.).is_none());
        assert!(Ancestors::new(&index, 40, 0.).is_none());
        let mut menu = Ancestors::new(&index, 39, 0.).unwrap();
        assert_eq!(menu.pages, (0..39).collect::<Vec<_>>());
        for (k, i) in [
            ("end", 38),
            ("down", 38),
            ("up", 37),
            ("home", 0),
            ("up", 0),
            ("down", 1),
        ] {
            menu.step(k);
            assert_eq!(menu.pages[menu.cursor], i);
        }
    }
}
