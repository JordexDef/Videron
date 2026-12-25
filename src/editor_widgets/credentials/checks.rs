//! Observe the real hit boxes without exporting field contents to selectors.
//! A smoke window can opt into a synthetic writer for the duration of a test.
use super::*;
use std::cell::RefCell;

pub(super) type Targets = Rc<RefCell<BTreeMap<(usize, usize, &'static str), Bounds<Pixels>>>>;

impl Credentials {
    pub(super) fn target<T: ParentElement + Styled>(
        &self,
        d: T,
        row: usize,
        entry: usize,
        key: &'static str,
    ) -> T {
        let targets = self.targets.clone();
        d.relative().child(
            canvas(
                |_, _, _| (),
                move |bounds, _, _, _| {
                    targets.borrow_mut().insert((row, entry, key), bounds);
                },
            )
            .absolute()
            .inset_0(),
        )
    }
}

impl Editor {
    pub(crate) fn check_login_point(&self, row: usize, entry: usize, key: &str) -> Point<Pixels> {
        self.check_login_bounds(row, entry, key).center()
    }

    pub(crate) fn check_login_bounds(&self, row: usize, entry: usize, key: &str) -> Bounds<Pixels> {
        self.widgets
            .credentials
            .targets
            .borrow()
            .iter()
            .find_map(|(&(r, i, k), &bounds)| {
                (row == r && entry == i && key == k).then_some(bounds)
            })
            .unwrap_or_else(|| panic!("missing login control {row}/{entry}/{key}"))
    }

    pub(crate) fn check_login_filter(&self, row: usize) -> Option<Entity<CaptionInput>> {
        self.widgets.credentials.search.get(&row).cloned()
    }

    pub(crate) fn check_login_focus(
        &self,
        row: usize,
        w: &Window,
        cx: &App,
    ) -> Option<(usize, &'static str)> {
        let state = &self.widgets.credentials;
        if let Some(b) = state.button(row).filter(|b| b.focus.is_focused(w)) {
            return Some((
                0,
                match b.action {
                    filter::Action::Add => "add",
                    filter::Action::Reset => "reset",
                },
            ));
        }
        if state
            .search
            .get(&row)
            .is_some_and(|field| field.read(cx).focus_handle(cx).is_focused(w))
        {
            return Some((0, "filter"));
        }
        let field = self.widgets.field.as_ref()?;
        if let Slot::Login { entry, key } = field.slot
            && field.row == row
            && field.input.read(cx).focus_handle(cx).is_focused(w)
        {
            return Some((entry, key));
        }
        None
    }

    pub(crate) fn check_login_focus_ring(&self, row: usize, w: &Window, cx: &App) -> bool {
        self.check_login_focus(row, w, cx).is_some() && w.last_input_was_keyboard()
    }

    pub(crate) fn check_login_revealing(&self) -> Option<(usize, usize)> {
        self.widgets
            .credentials
            .reveal
            .as_ref()
            .map(|r| (r.row, r.entry))
    }

    pub(crate) fn check_login_activate(&mut self) {
        self.widgets.credentials.test_active = true;
    }

    pub(crate) fn check_login_counts(&self, row: usize, cx: &App) -> (usize, usize) {
        let entries = self.doc.body[row]["entries"].as_array().unwrap();
        let query = self.widgets.credentials.query(row, cx);
        (
            self.visible_logins(row, entries, &query).len(),
            entries.len(),
        )
    }

    pub(crate) fn check_login_writer(&mut self, writer: impl FnMut(&str) -> bool + 'static) {
        self.widgets.plain_writer = Some(Box::new(writer));
    }

    pub(crate) fn check_login_notice(&self) -> Option<&'static str> {
        self.widgets
            .credentials
            .feedback
            .as_ref()
            .map(feedback::Feedback::message)
    }

    pub(crate) fn check_login_feedback(&self) -> Option<(usize, usize, &'static str, bool)> {
        self.widgets
            .credentials
            .feedback
            .as_ref()
            .map(|f| (f.row, f.entry, f.key, f.success()))
    }
}
