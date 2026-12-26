//! Workspace search. Only the public projection of the current workspace participates.
//!
//! This module owns the lifetime of the popup, focus and commands.
//! `request` runs cancellable workspace queries. `picker` is the synchronous
//! path for links, tags and the read-only demo. `panel` chooses the visible
//! section and delegates virtualized rows and map actions to `results`.
use super::*;
use crate::{ink_text::CaptionInput, search_scope};
mod creation;
mod destination;
mod filters;
mod map;
mod occurrences;
mod panel;
mod picker;
mod request;
mod results;
mod shared;
pub(super) use destination::SearchReturn;
use filters::Filters;
pub(super) use map::MapSearch;
use occurrences::{Details, Resume};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use videron_map::full_text::{self, Hit, Kind, Snippet};

// Only inspect the displayed public result. Don't clone the whole journal
// into the search index just to display a timestamp.
fn entry_date(v: &MapView, hit: &Hit, at: &full_text::Target) -> Option<String> {
    if hit.kind != Kind::Quick {
        return None;
    }
    let note = v.io.store.as_ref()?.public_note(&hit.id)?;
    let created = match *at {
        full_text::Target::Block(row) => &note["body"].get(row)?["created"],
        full_text::Target::Plain => &note["created"],
        _ => return None,
    };
    editor::Editor::quick_date(created).or_else(|| editor::Editor::quick_date(&note["created"]))
}

#[derive(Default, Clone)]
enum Purpose {
    #[default]
    Search,
    Link(String),
    Tag {
        source: String,
        tag: String,
        anchor: Option<Bounds<Pixels>>,
    },
}

impl Purpose {
    fn max_width(&self) -> f32 {
        if matches!(self, Self::Tag { .. }) {
            380.
        } else {
            540.
        }
    }
}

#[derive(Default)]
pub(super) struct Search {
    pub open: bool,
    purpose: Purpose,
    restore: Option<FocusHandle>,
    tasks: Option<workspace_tasks::ReturnPoint>,
    input: Option<Entity<CaptionInput>>,
    _watch: Option<Subscription>,
    query: String,
    matches: Arc<Vec<Hit>>,
    cursor: usize,
    scroll: UniformListScrollHandle,
    rows: Option<Arc<Vec<(usize, usize, String)>>>,
    recent: Option<Arc<Vec<Hit>>>,
    running: Option<Running>,
    error: Option<&'static str>,
    creation: Option<creation::Offer>,
    // Valid only for consecutive queries sharing the exact same scope projection.
    pending_slot: Option<usize>,
    filters: Filters,
    details: Option<Details>,
    resume: Option<Resume>,
    refresh: bool,
}

// A fast confirmation belongs to the exact request in flight. Changing
// the query or filters drops it together with the old cancellation token.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Submit {
    Open,
    Locate,
    Highlight,
}

struct Running {
    cancel: Arc<AtomicBool>,
    _task: Task<()>,
    _deadline: Option<Task<()>>,
    submit: Option<Submit>,
}

const SEARCH_DEBOUNCE: Duration = Duration::from_millis(50);

impl Running {
    fn indicator(&self, pal: Palette) -> crate::activity::Orbit {
        // A subsequent query may start in the same frame and must own a
        // new delay. The running job keeps this identity alive.
        crate::activity::inline(("search-progress", Arc::as_ptr(&self.cancel) as usize), pal)
            .after(250)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Search {
    pub(super) fn occurrences_open(&self) -> bool {
        self.open && self.details.is_some()
    }

    fn map_action(&self) -> Submit {
        if self.query.is_empty() && !self.filters.active() {
            Submit::Locate
        } else {
            Submit::Highlight
        }
    }

    // A structural change can reuse a map index for a different folder.
    // Keep the selected identity, but discard all derived addresses.
    pub(super) fn invalidate_map(&mut self) {
        if self.open && matches!(self.purpose, Purpose::Search) {
            self.running = None;
            self.recent = None;
            self.rows = None;
            self.creation = None;
            self.pending_slot = None;
            self.matches = Arc::default();
            self.filters.picker = None;
            self.details = None;
            self.resume = None;
            self.refresh = true;
        }
    }
}

#[cfg(feature = "screenshots")]
impl Search {
    pub(super) fn check_error(&self) -> Option<&'static str> {
        self.error
    }
    pub(super) fn check_input(&self) -> Entity<CaptionInput> {
        self.input.clone().expect("search input")
    }
    pub(super) fn check_regex_controls(&self) -> (bool, bool) {
        (self.filters.expanded, self.filters.options.regex)
    }
    pub(super) fn check_hits(&self) -> Option<Vec<String>> {
        self.running
            .is_none()
            .then(|| self.matches.iter().map(|h| h.id.clone()).collect())
    }
    pub(super) fn check_selected(&self) -> Option<&str> {
        self.matches.get(self.cursor).map(|hit| hit.id.as_str())
    }
    pub(super) fn check_occurrences(&self) -> Option<(usize, usize)> {
        let d = self.details.as_ref()?;
        d.running.is_none().then_some((d.items.len(), d.cursor))
    }

    pub(super) fn check_clean(&self) -> bool {
        !self.open
            && self.input.is_none()
            && self._watch.is_none()
            && self.restore.is_none()
            && self.tasks.is_none()
            && self.matches.is_empty()
            && self.query.is_empty()
            && self.rows.is_none()
            && self.running.is_none()
            && self.recent.is_none()
            && self.error.is_none()
            && self.pending_slot.is_none()
            && self.creation.is_none()
            && self.details.is_none()
            && self.resume.is_none()
            && !self.filters.active()
            && self.filters.picker.is_none()
            && !self.filters.expanded
    }

    pub(super) fn check_deferred_open(&self) -> Arc<AtomicBool> {
        let job = self.running.as_ref().expect("pending search");
        assert!(self.open && self._watch.is_some());
        assert!(job._deadline.is_some() && matches!(job.submit, Some(Submit::Open)));
        job.cancel.clone()
    }
}

fn highlighted(text: String, range: Option<std::ops::Range<usize>>, pal: Palette) -> StyledText {
    let range = range.filter(|r| !r.is_empty() && text.get(r.clone()).is_some());
    StyledText::new(text).with_highlights(range.map(|r| {
        (
            r,
            HighlightStyle {
                background_color: Some(rgba((pal.outline[3] << 8) | 0x40).into()),
                color: Some(rgb(pal.highlight).into()),
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            },
        )
    }))
}

pub(super) fn magnifier(color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let mut path = PathBuilder::stroke(px(1.25));
            for i in 0..24 {
                let t = std::f32::consts::TAU * i as f32 / 24.;
                let p = at(5.8 + 4.4 * t.cos(), 5.8 + 4.4 * t.sin());
                if i == 0 {
                    path.move_to(p);
                } else {
                    path.line_to(p);
                }
            }
            path.close();
            path.move_to(at(9., 9.));
            path.line_to(at(13., 13.));
            if let Ok(path) = path.build() {
                w.paint_path(path, rgb(color));
            }
        },
    )
    .size(px(14.))
    .flex_shrink_0()
}

impl MapView {
    pub(super) fn workspace_query(&self) -> bool {
        matches!(self.search.purpose, Purpose::Search)
            && self.idx >= FOLDERS
            && self.io.store.is_some()
    }

    fn search_visible(&self, note: &videron_map::Node) -> bool {
        if let Some(store) = &self.io.store {
            return store.public_title(&note.id).is_some();
        }
        !note.locked
    }

    fn link_path(&self, page: usize) -> String {
        self.explorer
            .index
            .path(page - FOLDERS)
            .into_iter()
            .map(|i| crate::explorer::page_title(&self.maps, i))
            .collect::<Vec<_>>()
            .join("  ›  ")
    }

    fn search_width(&self, w: &Window) -> f32 {
        (viewport(w).x - self.sidebar(w) - 32.).clamp(150., 540.)
    }

    pub(super) fn open_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.start_search(Purpose::Search, w, cx)
    }
    pub(super) fn link_picker(&mut self, source: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.can_connect() {
            self.start_search(Purpose::Link(source), w, cx);
        }
    }
    pub(super) fn open_tag(
        &mut self,
        tag: String,
        anchor: Option<Bounds<Pixels>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.preview_id().map(String::from) else {
            return;
        };
        self.start_search(
            Purpose::Tag {
                source,
                tag,
                anchor,
            },
            w,
            cx,
        );
    }
    fn start_search(&mut self, purpose: Purpose, w: &mut Window, cx: &mut Context<Self>) {
        if self.search.open
            || (self.tasks.open && !matches!(purpose, Purpose::Search))
            || self.io.blocked()
            || self.access.menu
            || self.shielded()
            || session::pending(cx)
            || self.explorer.naming.is_some()
            || self.drawing.editing()
            || self.archive.open
            || self.scene().active()
            || self.draft.is_some()
            || self.grid_drag.is_some()
            || self.explorer.pane.drag.is_some()
        {
            return;
        }
        self.tools = None;
        self.connect = None;
        self.explorer.picker = None;
        let width = self.search_width(w).min(purpose.max_width()) - 94.;
        let tasks = self.tasks.open.then(|| self.suspend_tasks(w, cx));
        let returning =
            tasks.is_none() && matches!(purpose, Purpose::Search) && self.can_return_search();
        let saved = returning
            .then(|| self.search_return.resume())
            .flatten()
            .or_else(|| {
                if tasks.is_none() && matches!(purpose, Purpose::Search) {
                    self.map_resume()
                } else {
                    None
                }
            });
        let text = saved.as_ref().map(|s| s.text.clone()).unwrap_or_default();
        let restore = w.focused(cx);
        let dark = self.dark(w);
        let input = cx.new(|cx| {
            let mut field = CaptionInput::single_line(text.clone(), cx).compact(width);
            field.dark = dark;
            field.list_navigation()
        });
        let watch = cx.observe_in(&input, w, |v, _, w, cx| v.sync_search(w, cx));
        w.prevent_default();
        input.read(cx).focus_handle(cx).focus(w, cx);
        self.search = Search {
            open: true,
            tasks,
            purpose,
            restore,
            input: Some(input),
            _watch: Some(watch),
            ..Default::default()
        };
        if let Some(resume) = saved {
            self.search.filters = resume.filters.copy_conditions();
            self.search.resume = Some(resume);
        }
        let query = if self.search.filters.options.regex {
            text
        } else {
            text.trim().to_owned()
        };
        self.request_search(query, false, w, cx);
        if matches!(self.search.purpose, Purpose::Tag { .. }) && self.search.matches.len() == 1 {
            self.pick_search(0, w, cx);
        }
        cx.notify();
    }

    fn capture_map_resume(&self, i: usize, cx: &App) -> Option<Resume> {
        let s = &self.search;
        let hit = s.matches.get(i)?;
        let note = self.io.store.as_ref()?.public_note(&hit.id)?;
        Some(Resume {
            id: hit.id.clone(),
            text: s.input.as_ref()?.read(cx).as_str().to_owned(),
            filters: s.filters.copy_conditions(),
            scroll: s.scroll.clone(),
            selected: s
                .details
                .as_ref()
                .filter(|_| i == s.cursor)
                .map(Details::selection),
            modified: note["modified"].as_u64(),
        })
    }

    fn cancel_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let tasks = self.search.tasks.take();
        self.close_search(w, cx);
        if let Some(point) = tasks {
            self.resume_tasks(point, w, cx);
        }
    }

    fn close_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let previous = self.search.restore.take();
        self.search = Search::default();
        previous.as_ref().unwrap_or(&self.focus).focus(w, cx);
        cx.notify();
    }

    fn sync_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &self.search.input else {
            return;
        };
        let text = input.read(cx).as_str();
        let text = if self.search.filters.options.regex {
            text
        } else {
            text.trim()
        };
        if self.search.query == text {
            return;
        }
        let query = if self.workspace_query() {
            text.to_owned()
        } else {
            text.to_lowercase()
        };
        if self.search.query != query {
            self.search.filters.picker = None;
            self.search.resume = None;
            self.request_search(query, true, w, cx);
            cx.notify();
        }
    }

    #[cfg(feature = "screenshots")]
    pub(super) fn check_query(
        &mut self,
        text: &str,
        expected: &[&str],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.search.input.as_ref().expect("Ctrl+K search input");
        assert!(input.read(cx).focus_handle(cx).is_focused(w));
        input.update(cx, |field, cx| {
            field.replace_text_in_range(Some(0..usize::MAX), text, w, cx);
        });
        self.sync_search(w, cx);
        let actual: Vec<_> = self
            .search
            .matches
            .iter()
            .map(|hit| hit.id.as_str())
            .collect();
        assert_eq!(actual, expected);
    }

    fn pick_search(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.search.running.is_some() || self.search.refresh {
            return;
        }
        if self.idx >= FOLDERS
            && !search_scope::available(
                &self.maps[FOLDERS..],
                &self.explorer.index,
                &self.search.filters.scope,
            )
        {
            self.search.invalidate_map();
            cx.notify();
            return;
        }
        if self
            .search
            .details
            .as_ref()
            .is_some_and(|d| d.running.is_some() || d.items.is_empty())
        {
            return;
        }
        let Some(hit) = self.search.matches.get(i) else {
            return;
        };
        let (page, index, id) = (hit.page, hit.index, hit.id.clone());
        let destination = self.capture_destination(i, cx);
        let purpose = std::mem::take(&mut self.search.purpose);
        self.close_search(w, cx);
        if self.shielded() || session::pending(cx) || self.io.blocked() {
            return;
        }
        if self
            .maps
            .get(page)
            .and_then(|map| map.scene.nodes.get(index))
            .is_none_or(|note| {
                note.id != id
                    || (!matches!(purpose, Purpose::Link(_)) && !self.search_visible(note))
            })
        {
            return;
        }
        if let Purpose::Link(from) = purpose {
            self.change_connection(&from, &id, true, w, cx);
        } else if let Purpose::Tag { tag, .. } = purpose {
            self.links_panel = false;
            self.open_tag_note(&id, &tag, w, cx);
        } else {
            self.navigate(page, Some(index));
            self.show_destination(destination, w, cx);
        }
    }

    fn submit_search(&mut self, action: Submit, w: &mut Window, cx: &mut Context<Self>) {
        if !self.search.open || self.shielded() || session::pending(cx) || self.io.blocked() {
            return;
        }
        if self.search.refresh {
            self.request_search(self.search.query.clone(), false, w, cx);
        }
        let s = &mut self.search;
        if s.filters.picker.is_some() {
            return;
        }
        // Restoring a page of matches can start an inner request just as
        // the outer one finishes. Keep the requested action through both.
        if let Some(job) = s
            .running
            .as_mut()
            .or_else(|| s.details.as_mut()?.running.as_mut())
        {
            job.submit = Some(action);
            return;
        }
        let row = s.cursor;
        if action == Submit::Open && s.creation.is_some() {
            self.create_from_search(w, cx);
            return;
        }
        if s.matches.get(row).is_none() || s.error.is_some() {
            return;
        }
        match action {
            Submit::Open => self.pick_search(row, w, cx),
            Submit::Locate => self.project_search_on_map(Some(row), w, cx),
            Submit::Highlight => self.project_search_on_map(None, w, cx),
        }
    }

    pub(super) fn search_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        // A quick Enter can precede the input observer, just like in the tab picker.
        self.sync_search(w, cx);
        let map_shortcut = k.key == "enter"
            && (k.modifiers.control || k.modifiers.platform)
            && !k.modifiers.alt
            && !k.modifiers.shift
            && self.workspace_query()
            && self.archive.version.is_none();
        if self.scope_key(k, w, cx)
            || self.grid_creation_key(k)
            || (!map_shortcut && self.occurrence_key(k, w, cx))
        {
            w.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let s = &mut self.search;
        match k.key.as_str() {
            "escape" | "tab" => self.cancel_search(w, cx),
            "enter" if map_shortcut || k.modifiers == Modifiers::default() => {
                let action = if map_shortcut {
                    s.map_action()
                } else {
                    Submit::Open
                };
                self.submit_search(action, w, cx);
            }
            "up" | "down"
                if k.modifiers == Modifiers::default() && s.step_creation(k.key == "down") => {}
            "up" | "down" | "pageup" | "pagedown" if s.running.is_some() => {}
            "home" | "end" if s.query.is_empty() && !s.matches.is_empty() => {
                s.cursor = if k.key == "home" {
                    0
                } else {
                    s.matches.len() - 1
                };
                s.scroll.scroll_to_item(s.cursor, ScrollStrategy::Nearest);
            }
            "up" | "down" | "pageup" | "pagedown" if !s.matches.is_empty() => {
                let step = if k.key.starts_with("page") { 6 } else { 1 };
                s.cursor = if k.key.ends_with("up") {
                    s.cursor.saturating_sub(step)
                } else {
                    (s.cursor + step).min(s.matches.len() - 1)
                };
                s.scroll.scroll_to_item(s.cursor, ScrollStrategy::Nearest);
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Search, Submit};

    #[test]
    fn map_shortcut_locates_recent_or_highlights_current_results() {
        let mut s = Search::default();
        assert!(s.map_action() == Submit::Locate);
        s.filters.expanded = true;
        assert!(s.map_action() == Submit::Locate);
        s.filters.pinned = true;
        assert!(s.map_action() == Submit::Highlight);
        s.filters.pinned = false;
        s.query = "остров".into();
        assert!(s.map_action() == Submit::Highlight);
    }
}
