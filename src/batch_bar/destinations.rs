//! Search a preorder of attached folders and grids. Keep one parent index
//! per entry, never a copy of every path in a deeply nested project.
use super::*;

const ROW: f32 = 46.;
const PADDING: f32 = 50.;

pub(super) struct Destination {
    pub(super) page: usize,
    pub(super) grid: Option<u64>,
    title: String,
    key: String,
    kind: &'static str,
    color: Option<u32>,
    parent: Option<usize>,
    disabled: Option<&'static str>,
}

fn normalized(raw: &str) -> String {
    raw.to_lowercase()
        .replace(['\\', '›'], "/")
        .split('/')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("/")
}

fn grid_status(grid: &videron_map::grid::Grid, notes: &HashSet<&str>) -> Option<&'static str> {
    let mut free = 0;
    let mut here = 0;
    for slot in &grid.slots {
        match slot.as_deref() {
            None => free += 1,
            Some(id) if notes.contains(id) => here += 1,
            _ => {}
        }
    }
    if here == notes.len() {
        Some("Уже здесь")
    } else if free + here < notes.len() {
        Some("Недостаточно мест")
    } else {
        None
    }
}

impl FolderPicker {
    pub(super) fn collect(&mut self, view: &MapView) {
        let maps = &view.maps[FOLDERS..];
        let store = view.io.store.as_ref();
        let selection = &view.explorer.selection;
        let notes: HashSet<_> = self.selected.0.iter().map(String::as_str).collect();
        let only_notes = selection.folders.is_empty() && !notes.is_empty();
        let grids = only_notes
            && !maps.iter().any(|map| {
                map.frames
                    .iter()
                    .any(|f| f.members.iter().any(|id| notes.contains(id.as_str())))
            });
        let mut common = None;
        let mut seen = vec![false; maps.len()];
        let mut stack = vec![(0, None)];
        while let Some((page, parent)) = stack.pop() {
            if seen[page] || selection.folders.contains(&page) {
                continue;
            }
            seen[page] = true;
            let map = &maps[page];
            let title = explorer::page_title(&view.maps, page);
            let folder = self.rows.len();
            let current = if self.map {
                page == self.source
            } else {
                !view.valid_batch_target(page)
            };
            self.rows.push(Destination {
                page,
                grid: None,
                key: normalized(&title),
                title,
                kind: if page == 0 {
                    "На основную карту"
                } else {
                    "Папка"
                },
                color: map
                    .color
                    .or_else(|| store.and_then(|s| s.area_color(&map.id))),
                parent,
                disabled: current.then_some("Уже здесь"),
            });
            if only_notes
                && map
                    .scene
                    .nodes
                    .iter()
                    .any(|n| notes.contains(n.id.as_str()))
            {
                common = Some(if common.is_some() { 0 } else { folder });
            }
            if grids {
                for (ordinal, grid) in map.grids.iter().enumerate() {
                    let mut title = grid_picker::grid_title(grid, ordinal);
                    if grid.title.trim().is_empty() {
                        title.push_str(&format!("  ·  {} × {}", grid.cols, grid.rows));
                    }
                    self.rows.push(Destination {
                        page,
                        grid: Some(grid.id),
                        key: normalized(&title),
                        title,
                        kind: if grid.is_track() {
                            "Дорожка"
                        } else {
                            "Сетка"
                        },
                        color: grid
                            .color
                            .or_else(|| store.and_then(|s| s.grid_color(grid.id))),
                        parent: Some(folder),
                        disabled: grid_status(grid, &notes),
                    });
                }
            }
            let start = stack.len();
            for marker in &map.markers {
                if view.explorer.index.contains(marker.target) {
                    stack.push((marker.target, Some(folder)));
                }
            }
            stack[start..].sort_by_cached_key(|&(child, _)| {
                let name = maps[child]
                    .title
                    .chars()
                    .flat_map(char::to_lowercase)
                    .map(|c| if c == 'ё' { ('е', true) } else { (c, false) })
                    .collect::<Vec<_>>();
                std::cmp::Reverse((name, child))
            });
        }
        self.create_in = common;
    }

    fn path(&self, mut parent: Option<usize>, limit: usize, search: bool) -> String {
        let mut parts = Vec::new();
        let mut size = 0;
        while let Some(i) = parent {
            let item = &self.rows[i];
            let name = if search { &item.key } else { &item.title };
            parts.push(name.as_str());
            size += name.len() + 1;
            if size > limit {
                if !search && item.parent.is_some() {
                    parts.push("…");
                }
                break;
            }
            parent = item.parent;
        }
        parts.reverse();
        parts.join(if search { "/" } else { "  ›  " })
    }

    pub(super) fn filter(&mut self) {
        self.cursor = None;
        self.scroll = Default::default();
        self.matches.clear();
        if !self.naming {
            let term = normalized(&self.query);
            let mut found = vec![false; self.rows.len()];
            let mut exact = Vec::new();
            for (i, row) in self.rows.iter().enumerate() {
                found[i] = term.is_empty()
                    || row.key.contains(&term)
                    || row.parent.is_some_and(|parent| found[parent])
                    || term.contains('/')
                        && self
                            .path(Some(i), term.len() + row.key.len(), true)
                            .contains(&term);
                if found[i] {
                    if row.key == term {
                        exact.push(i);
                    } else {
                        self.matches.push(i);
                    }
                }
            }
            if !exact.is_empty() {
                exact.append(&mut self.matches);
                self.matches = exact;
            }
        }
        self.shown = self.matches.len().min(PAGE);
    }

    pub(super) fn more(&self) -> bool {
        self.shown < self.matches.len()
    }
    pub(super) fn len(&self) -> usize {
        self.shown + usize::from(self.more()) + usize::from(self.create_in.is_some())
    }
    pub(super) fn enabled(&self, i: usize) -> bool {
        if i >= self.len() {
            return false;
        }
        if i < self.shown {
            return self.rows[self.matches[i]].disabled.is_none();
        }
        (self.more() && i == self.shown)
            || (!self.naming && self.query.is_empty())
            || board::folder_name(&self.query).is_ok()
    }
    pub(super) fn default_action(&self) -> Option<usize> {
        // Never file into a similarly named folder when the exact match
        // is the current destination or has insufficient capacity.
        if self.shown != 0 && self.rows[self.matches[0]].key == normalized(&self.query) {
            return self.enabled(0).then_some(0);
        }
        (0..self.len()).find(|&i| self.enabled(i))
    }
    pub(super) fn navigate(&self, cursor: Option<usize>, key: &str, shift: bool) -> Option<usize> {
        let len = self.len();
        if key == "home" {
            return (0..len).find(|&i| self.enabled(i));
        }
        if key == "end" {
            return (0..self.shown)
                .rev()
                .find(|&i| self.enabled(i))
                .or_else(|| (self.shown..len).find(|&i| self.enabled(i)));
        }
        let reverse = key == "up" || key == "tab" && shift;
        let start = cursor.unwrap_or(len);
        (1..=len)
            .map(|step| {
                if reverse {
                    (start + len + 1 - step) % (len + 1)
                } else {
                    (start + step) % (len + 1)
                }
            })
            .find(|&i| i == len || self.enabled(i))
            .filter(|&i| i != len)
    }

    fn row(&self, i: usize, pal: Palette, active: bool, entity: Entity<MapView>) -> Stateful<Div> {
        let enabled = self.enabled(i);
        let (title, path, status, glyph) = if i < self.shown {
            let item = &self.rows[self.matches[i]];
            let color = item.color.unwrap_or(pal.muted);
            let glyph = if item.grid.is_some() {
                library_tools::icon(
                    if item.kind == "Дорожка" {
                        library_tools::Icon::Stages
                    } else {
                        library_tools::Icon::Grid
                    },
                    color,
                )
                .into_any_element()
            } else {
                icon(Icon::Folder, 16., color).into_any_element()
            };
            let mut path = tr_owned(item.kind);
            if item.parent.is_some() {
                path.push_str("  ·  ");
                path.push_str(&self.path(item.parent, 320, false));
            }
            (item.title.clone(), path, item.disabled, glyph)
        } else if self.more() && i == self.shown {
            (
                tr_owned("Показать ещё"),
                String::new(),
                None,
                library_tools::icon(library_tools::Icon::Down, pal.muted).into_any_element(),
            )
        } else {
            let title = if self.query.is_empty() {
                tr_owned("Новая папка")
            } else {
                tr_format("Создать «{name}»", &[("name", &self.query)])
            };
            (
                title,
                self.path(self.create_in, 320, false),
                None,
                library_tools::icon(library_tools::Icon::Plus, pal.highlight).into_any_element(),
            )
        };
        let row = div()
            .id(("batch-target", i))
            .w_full()
            .h(px(ROW))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .when(active && enabled, |d| d.bg(rgb(pal.active)))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .hover(move |d| d.bg(rgb(pal.hover())))
                    .on_click(move |_, w, cx| {
                        entity.update(cx, |v, cx| v.choose_destination(i, w, cx))
                    })
            })
            .when(!enabled, |d| d.text_color(rgb(pal.muted)))
            .child(glyph)
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(div().truncate().text_ellipsis_middle().child(title))
                    .when(!path.is_empty(), |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_ellipsis_middle()
                                .text_size(px(11.))
                                .text_color(rgb(pal.muted))
                                .child(path),
                        )
                    }),
            )
            .when_some(status, |d, status| {
                d.child(div().flex_shrink_0().text_size(px(11.)).child(tr(status)))
            });
        #[cfg(feature = "screenshots")]
        let row = library_checks::watch_filter(row.relative(), format!("destination-{i}"));
        row
    }

    pub(crate) fn panel(
        &self,
        view: &MapView,
        w: &Window,
        pal: Palette,
        cx: &mut Context<MapView>,
    ) -> AnyElement {
        let size = pos(point(w.viewport_size().width, w.viewport_size().height));
        let width = (size.x - 16.).clamp(1., 374.);
        let input = self.input.as_ref().unwrap();
        input.update(cx, |field, cx| {
            field.resize((width - 34.).max(1.), pal.bg == DARK.bg, cx)
        });
        let focused = input.focus_handle(cx).is_focused(w);
        let active = if focused {
            self.default_action()
        } else {
            self.cursor
        };
        let count = self.len();
        let entity = cx.entity();
        let list = uniform_list("batch-targets", count, move |range, _, cx| {
            let Some(picker) = entity.read(cx).destinations() else {
                return vec![];
            };
            range
                .filter(|&i| i < picker.len())
                .map(|i| picker.row(i, pal, active == Some(i), entity.clone()))
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.scroll)
        .size_full();
        let anchor = if self.map {
            let (at, above) = view.selection_anchor(w);
            view.center(w) - view.extent(w) * 0.5 + at + p(0., if above { -20. } else { 20. })
        } else {
            let bottom = if view.library.profile.is_none() {
                FOOTER + 16.
            } else if !view.listing() && view.map_size(w).x < 820. {
                72.
            } else {
                20.
            };
            p((size.x + view.sidebar(w)) * 0.5, size.y - bottom - 20.)
        };
        let left = (anchor.x - width * 0.5).clamp(8., (size.x - width - 8.).max(8.));
        let height = (ROW * count.clamp(1, 7) as f32)
            .min((anchor.y.max(size.y - anchor.y) - PADDING - 38.).max(ROW));
        let top = if anchor.y + 26. + PADDING + height <= size.y - 8. {
            anchor.y + 26.
        } else {
            anchor.y - 26. - PADDING - height
        }
        .clamp(8., (size.y - height - PADDING - 8.).max(8.));
        let panel =
            surface(pal)
                .absolute()
                .top(px(top))
                .left(px(left))
                .w(px(width))
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .h(px(34.))
                        .px_2()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(if focused { pal.highlight } else { pal.line }))
                        .child(input.clone()),
                )
                .child(div().h(px(height)).when(count > 0, |d| d.child(list)).when(
                    count == 0,
                    |d| {
                        d.flex()
                            .items_center()
                            .px_2()
                            .text_color(rgb(pal.muted))
                            .child(tr("Нет совпадений"))
                    },
                ));
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| {
                    v.close_destinations(w, cx);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|v, _, w, cx| {
                    v.close_destinations(w, cx);
                    cx.stop_propagation();
                }),
            )
            .child(panel)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    fn row(name: &str, parent: Option<usize>, disabled: Option<&'static str>) -> Destination {
        Destination {
            key: normalized(name),
            title: name.into(),
            parent,
            disabled,
            kind: "Папка",
            color: None,
            grid: None,
            page: 0,
        }
    }

    #[test]
    fn exact_match_beats_substrings_and_disabled_rows_never_receive_enter() {
        let mut picker = FolderPicker {
            rows: vec![
                row("Главная", None, Some("Уже здесь")),
                row("Зимний порт", Some(0), None),
                row("Архив", Some(0), None),
                row("Порт", Some(2), Some("Недостаточно мест")),
                row("Док", Some(3), None),
            ],
            create_in: Some(0),
            query: "ПОРТ".into(),
            ..Default::default()
        };
        picker.filter();
        assert_eq!(picker.matches, [3, 1, 4]);
        assert_eq!(picker.default_action(), None);
        assert_eq!(picker.navigate(None, "down", false), Some(1));
        assert_eq!(picker.navigate(Some(1), "up", false), None);
        assert_eq!(picker.navigate(None, "up", false), Some(3));
        assert_eq!(picker.navigate(Some(3), "down", false), None);
        picker.query = "архив  ›  порт / до".into();
        picker.filter();
        assert_eq!(picker.matches, [4]);
        assert_eq!(picker.default_action(), Some(0));
    }

    #[test]
    fn search_includes_entries_beyond_the_first_48_before_expanding_the_list() {
        let mut picker = FolderPicker {
            rows: (0..135)
                .map(|i| row(&format!("Папка {i}"), None, None))
                .collect(),
            ..Default::default()
        };
        picker.filter();
        assert_eq!(picker.shown, 48);
        assert!(picker.more() && picker.enabled(48));
        picker.query = "папка 121".into();
        picker.filter();
        assert_eq!(picker.shown, 1);
        assert_eq!(picker.matches, [121]);
        assert!(!picker.more());
    }
}
