//! A new note is an action on a finished, empty search, never a search hit.
use super::*;
use crate::{library_tools, library_ui::NewBody, search_scope::Scope};
use full_text::Field;
mod grid;
use grid::GridOffer;

pub(super) struct Offer {
    page: usize,
    folder: String,
    path: String,
    kind: Kind,
    grid: Option<GridOffer>,
}

impl Offer {
    pub(super) fn selected_slot(&self) -> Option<usize> {
        self.grid.as_ref()?.choice.selected
    }
}

// Keep the same order as the search filters. The current type belongs to this
// specific offer, so changing the query cannot leave a hidden non-text default.
const TYPES: [Kind; 4] = [Kind::Text, Kind::Canvas, Kind::Data, Kind::Quick];

fn type_label(kind: Kind) -> (&'static str, &'static str, &'static str) {
    match kind {
        Kind::Text => ("search-create-text", "text", "Текст"),
        Kind::Canvas => ("search-create-canvas", "canvas", "Холст"),
        Kind::Data => ("search-create-data", "data", "Данные"),
        Kind::Quick => ("search-create-quick", "quick", "Быстрая заметка"),
    }
}

impl Search {
    pub(super) fn step_creation(&mut self, down: bool) -> bool {
        let Some(offer) = &mut self.creation else {
            return false;
        };
        if self.filters.options.kind.is_some()
            || offer
                .grid
                .as_ref()
                .is_some_and(|g| g.choice.selected.is_none())
        {
            return false;
        }
        let current = TYPES
            .iter()
            .position(|&k| k == offer.kind)
            .unwrap_or_default();
        let delta = if down { 1 } else { TYPES.len() - 1 };
        offer.kind = TYPES[(current + delta) % TYPES.len()];
        true
    }

    fn new_title(&self) -> Option<&str> {
        let f = &self.filters;
        let title = self.query.trim();
        (self.open
            && matches!(self.purpose, Purpose::Search)
            && self.matches.is_empty()
            && self.running.is_none()
            && self.error.is_none()
            && self.details.is_none()
            && !self.refresh
            && !f.pinned
            && !f.options.regex
            && matches!(f.options.field, Field::All | Field::Title)
            && !title.is_empty()
            && !title.starts_with('#')
            && title.chars().nth(500).is_none()
            && !title
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')))
        .then_some(title)
    }
}

impl MapView {
    // Called once at publication, not on every keystroke or render.
    pub(super) fn offer_creation(&self) -> Option<Offer> {
        let title = self.search.new_title()?;
        if self.idx < FOLDERS || self.archive.version.is_some() {
            return None;
        }
        let mut grid = None;
        let page = match &self.search.filters.scope {
            Scope::All => self.idx,
            Scope::Root => FOLDERS,
            Scope::Folder(id) => {
                self.maps
                    .iter()
                    .enumerate()
                    .skip(FOLDERS + 1)
                    .find(|(_, m)| m.id == *id)?
                    .0
            }
            Scope::Grid { folder, id } => {
                let page = self.maps[FOLDERS..].iter().position(|m| m.id == *folder)? + FOLDERS;
                grid = Some(GridOffer::new(self, page, *id)?);
                page
            }
        };
        let map = self.maps.get(page)?;
        if !self.explorer.index.contains(page - FOLDERS) {
            return None;
        }
        // A case-sensitive or type-filtered search can hide an existing exact
        // title. Don't offer a duplicate, or use private names as hints.
        let options = self.search.filters.options;
        if options.case_sensitive || options.kind.is_some() {
            let duplicate = |n: &videron_map::Node| {
                !n.locked && same_title(&n.title, title) && self.search_visible(n)
            };
            // The scope projection already knows the active grid's occupants.
            // Avoid rescanning every slot for each matching name in the folder.
            let taken = if grid.is_some() {
                self.search.rows.as_ref()?.iter().any(|(p, i, id)| {
                    *p == page
                        && map
                            .scene
                            .nodes
                            .get(*i)
                            .is_some_and(|n| n.id == *id && duplicate(n))
                })
            } else {
                map.scene.nodes.iter().any(duplicate)
            };
            if taken {
                return None;
            }
        }
        Some(Offer {
            page,
            grid,
            kind: options.kind.unwrap_or(Kind::Text),
            folder: map.id.clone(),
            path: if page == FOLDERS {
                crate::tr_owned("Верхний уровень")
            } else {
                self.link_path(page)
            },
        })
    }

    pub(super) fn create_from_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // Enter may have been queued while the input observer was still
        // waiting to schedule a newer query. Never create its predecessor.
        self.sync_search(w, cx);
        let Some(offer) = &self.search.creation else {
            return;
        };
        let page = offer.page;
        if self.archive.version.is_some()
            || self.io.store.is_none()
            || !self.explorer.index.contains(page - FOLDERS)
            || self.maps.get(page).is_none_or(|m| m.id != offer.folder)
        {
            self.search.invalidate_map();
            cx.notify();
            return;
        }
        let body = match offer.kind {
            Kind::Text => NewBody::Text(String::new()),
            Kind::Canvas => NewBody::Canvas,
            Kind::Data => NewBody::Data("text"),
            Kind::Quick => NewBody::Quick,
        };
        let Some(title) = self.search.new_title().map(str::to_owned) else {
            return;
        };
        let (point, seat) = if let Some(target) = &offer.grid {
            let Some(slot) = target.choice.selected else {
                return;
            };
            let Some(grid) = target
                .live(self, page)
                .filter(|g| g.slots.get(slot).is_some_and(Option::is_none))
            else {
                // Refresh the grid but do not queue Enter on another vacancy.
                self.search.invalidate_map();
                cx.notify();
                return;
            };
            (Some(grid.position(slot)), Some((grid.id, slot)))
        } else {
            (None, None)
        };
        self.close_search(w, cx);
        self.create_entry_at(page, title, body, point, seat, cx);
    }

    pub(super) fn creation_button(
        &self,
        offer: &Offer,
        width: f32,
        space: f32,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = self.search.query.trim();
        let typed = self.search.filters.options.kind.is_some();
        let mut content = div().flex().flex_col().gap_1().w_full();
        let mut path = offer.path.clone();
        let slot = offer.selected_slot();
        if let Some(target) = &offer.grid {
            let Some(grid) = target.live(self, offer.page) else {
                return div()
                    .p_2()
                    .child(crate::tr("Сетка изменилась. Повторите выбор"))
                    .into_any_element();
            };
            let label = crate::grid_picker::grid_title(grid, target.ordinal);
            if target.full {
                let info = div()
                    .id("search-grid-full")
                    .relative()
                    .flex()
                    .flex_col()
                    .p_2()
                    .gap_1()
                    .child(crate::tr("Свободных ячеек нет"))
                    .child(
                        div()
                            .truncate()
                            .text_color(rgb(pal.muted))
                            .child(format!("{path}  ›  {label}")),
                    );
                return crate::library_tools::tracked(info, "search-grid-full").into_any_element();
            }
            path = format!("{path}  ›  {label}");
            content = content.child(target.render(
                self,
                offer.page,
                space - if typed { 76. } else { 110. },
                pal,
                cx,
            ));
            if slot.is_none() {
                return content.into_any_element();
            }
        }
        // Each published search owns a fresh results Arc. Ignore clicks from
        // a stale frame, even when a new filter yielded the same empty list.
        let choose = |kind: Kind| {
            let results = self.search.matches.clone();
            move |v: &mut Self, _: &ClickEvent, w: &mut Window, cx: &mut Context<Self>| {
                v.sync_search(w, cx);
                if Arc::ptr_eq(&v.search.matches, &results)
                    && let Some(current) = &mut v.search.creation
                    && current.selected_slot() == slot
                {
                    current.kind = kind;
                    v.submit_search(Submit::Open, w, cx);
                }
            }
        };
        let (_, icon, label) = type_label(offer.kind);
        let button = crate::session_panel::control("search-create-note", pal, false)
            .relative()
            .w_full()
            .h(px(46.))
            .bg(rgb(pal.active))
            .child(library_tools::icon(
                library_tools::Icon::Plus,
                pal.highlight,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal.highlight))
                            .child(crate::tr_format("Создать «{name}»", &[("name", name)])),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(pal.muted))
                            .child(path),
                    ),
            )
            .when(typed, |d| {
                d.child(crate::tab_icon::note_with_icon(icon, None, pal.highlight))
                    .when(width >= 380., |d| d.child(crate::tr(label)))
            })
            .when(width >= 245., |d| {
                d.child(
                    div()
                        .px_1()
                        .rounded_sm()
                        .text_size(px(10.))
                        .text_color(rgb(pal.muted))
                        .border_1()
                        .border_color(rgb(pal.line))
                        .child("Enter"),
                )
            })
            .on_click(cx.listener(choose(offer.kind)));
        #[cfg(feature = "screenshots")]
        let button = crate::library_checks::watch_filter(button, "search-create-note");
        if typed {
            return content.child(button).into_any_element();
        }
        let types = div()
            .flex()
            .gap_1()
            .items_center()
            .w_full()
            .children(TYPES.map(|kind| {
                let (id, icon, label) = type_label(kind);
                let active = kind == offer.kind;
                let ink = if active { pal.outline[1] } else { pal.text };
                let choice = crate::session_panel::control(id, pal, false)
                    .relative()
                    .flex_grow(1.)
                    .px_1()
                    .gap_1()
                    .text_size(px(12.))
                    .whitespace_nowrap()
                    .text_color(rgb(ink))
                    .when(active, |d| {
                        d.bg(rgba(ink << 8 | 0x23))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(width >= 424. || width < 330., |d| {
                        d.child(crate::tab_icon::note_with_icon(icon, None, ink))
                    })
                    .when(width >= 330., |d| d.child(crate::tr(label)))
                    .on_click(cx.listener(choose(kind)));
                #[cfg(feature = "screenshots")]
                let choice = crate::library_checks::watch_filter(choice, id);
                choice
            }));
        content.child(button).child(types).into_any_element()
    }
}

fn same_title(existing: &str, query: &str) -> bool {
    existing
        .trim()
        .chars()
        .flat_map(char::to_lowercase)
        .eq(query.chars().flat_map(char::to_lowercase))
}

#[cfg(test)]
mod tests {
    use super::{Field, Kind, Purpose, Scope, Search, filters, same_title};

    fn query(text: &str) -> Search {
        Search {
            query: text.into(),
            open: true,
            ..Default::default()
        }
    }

    #[test]
    fn only_a_single_plain_title_within_the_note_limit() {
        assert_eq!(query("  Отчёт №1  ").new_title(), Some("Отчёт №1"));
        assert!(query(&"📌".repeat(500)).new_title().is_some());
        assert!(query(&"📌".repeat(501)).new_title().is_none());
        for invalid in ["", "  ", " #Итоги", "a\0b", "a\nb", "a\rb", "a\u{2028}b"] {
            assert!(query(invalid).new_title().is_none());
        }
        assert!(same_title("  Ёлка ИТОГИ", "ёлка итоги"));
        assert!(!same_title("Ёлка ИТОГИ", "ёлка"));
    }

    #[test]
    fn arrows_choose_a_type_only_on_an_unrestricted_offer() {
        let mut s = query("План");
        assert!(!s.step_creation(true));
        s.creation = Some(super::Offer {
            page: 0,
            folder: String::new(),
            path: String::new(),
            kind: Kind::Text,
            grid: None,
        });
        for (down, expected) in [
            (false, Kind::Quick),
            (true, Kind::Text),
            (true, Kind::Canvas),
            (true, Kind::Data),
        ] {
            assert!(s.step_creation(down));
            assert_eq!(s.creation.as_ref().unwrap().kind, expected);
        }
        s.filters.options.kind = Some(Kind::Data);
        assert!(!s.step_creation(true));
        assert_eq!(s.creation.as_ref().unwrap().kind, Kind::Data);
        s.invalidate_map();
        assert!(!s.step_creation(true));
    }

    #[test]
    fn creation_only_for_completed_global_searches_and_compatible_filters() {
        let mut s = query("План");
        s.filters.options.kind = Some(Kind::Text);
        s.filters.options.field = Field::Title;
        s.filters.options.case_sensitive = true;
        for scope in [Scope::Root, Scope::Folder("work".into()), Scope::All] {
            s.filters.scope = scope;
            assert_eq!(s.new_title(), Some("План"));
        }
        for invalid in [Field::Body, Field::Tags] {
            s.filters.options.field = invalid;
            assert!(s.new_title().is_none());
        }
        s.filters.options.field = Field::All;
        for kind in super::TYPES {
            s.filters.options.kind = Some(kind);
            assert_eq!(s.new_title(), Some("План"));
        }
        s.filters.options.kind = None;
        s.filters.scope = Scope::Grid {
            folder: String::new(),
            id: 1,
        };
        assert_eq!(s.new_title(), Some("План"));
        s.filters.scope = Scope::All;
        s.filters.options.regex = true;
        assert!(s.new_title().is_none());
        s.filters.options.regex = false;
        s.filters.pinned = true;
        assert!(s.new_title().is_none());
        s.filters.pinned = false;
        s.refresh = true;
        assert!(s.new_title().is_none());
        s.refresh = false;
        s.error = Some(filters::MISSING);
        assert!(s.new_title().is_none());
        s.error = None;
        s.purpose = Purpose::Link("id".into());
        assert!(s.new_title().is_none());
    }
}
