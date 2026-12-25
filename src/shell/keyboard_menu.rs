//! Keyboard navigation uses the same actions, in the same order, as the
//! rendered buttons. An informational or disabled row never enters the list.
use super::*;
use std::cell::Cell;

pub(crate) struct KeyboardMenu<T> {
    items: RefCell<Vec<T>>,
    active: bool,
    cursor: Option<T>,
    reveal: Cell<bool>,
    pub(crate) scroll: ScrollHandle,
}

impl<T> Default for KeyboardMenu<T> {
    fn default() -> Self {
        Self {
            items: RefCell::default(),
            active: false,
            cursor: None,
            reveal: Cell::new(false),
            scroll: ScrollHandle::new(),
        }
    }
}

impl<T: PartialEq + Clone> KeyboardMenu<T> {
    pub(crate) fn begin_frame(&self) {
        self.items.borrow_mut().clear();
    }

    pub(crate) fn active(&self) -> bool {
        self.active
    }

    pub(crate) fn focus(&mut self, item: Option<T>) {
        self.active = true;
        self.cursor = item;
        self.reveal.set(true);
    }

    pub(crate) fn leave(&mut self) {
        self.active = false;
        self.cursor = None;
    }

    pub(crate) fn current(&self) -> Option<T> {
        let items = self.items.borrow();
        if !self.active {
            return None;
        }
        match &self.cursor {
            Some(item) => items.iter().find(|i| *i == item).cloned(),
            None => items.first().cloned(),
        }
    }

    pub(crate) fn navigate(&mut self, k: &Keystroke) -> bool {
        let key = k.key.as_str();
        if !matches!(key, "up" | "down" | "home" | "end" | "tab") {
            return false;
        }
        let current = self.current();
        let items = self.items.get_mut();
        let len = items.len();
        if len != 0 {
            let i = items.iter().position(|a| Some(a) == current.as_ref());
            let back = key == "up" || key == "tab" && k.modifiers.shift;
            let next = match key {
                "home" => 0,
                "end" => len - 1,
                _ if back => i.map_or(len - 1, |i| (i + len - 1) % len),
                _ => i.map_or(0, |i| (i + 1) % len),
            };
            let item = items[next].clone();
            self.focus(Some(item));
        }
        true
    }

    pub(crate) fn row<B: Styled + ParentElement>(&self, button: B, action: &T, p: Palette) -> B {
        self.row_in(button, action, p, None)
    }

    pub(crate) fn row_in<B: Styled + ParentElement>(
        &self,
        button: B,
        action: &T,
        p: Palette,
        inner: Option<&ScrollHandle>,
    ) -> B {
        let mut items = self.items.borrow_mut();
        let selected = self.active
            && self
                .cursor
                .as_ref()
                .map_or_else(|| items.is_empty(), |a| a == action);
        items.push(action.clone());
        if !selected {
            return button;
        }
        let reveal = self.reveal.replace(false);
        let scroll = self.scroll.clone();
        let inner = inner.cloned();
        button.relative().child(
            div()
                .absolute()
                .inset_0()
                .rounded_md()
                .border_1()
                .border_color(rgb(p.outline[1]))
                .when(reveal, |d| {
                    d.child(
                        canvas(
                            move |mut bounds, w, _| {
                                for handle in inner.iter().chain([&scroll]) {
                                    let view = handle.bounds();
                                    if view.size.height <= px(0.) {
                                        continue;
                                    }
                                    let delta = if bounds.top() < view.top() {
                                        view.top() - bounds.top()
                                    } else if bounds.bottom() > view.bottom() {
                                        view.bottom() - bounds.bottom()
                                    } else {
                                        continue;
                                    };
                                    let mut offset = handle.offset();
                                    let next =
                                        (offset.y + delta).clamp(-handle.max_offset().y, px(0.));
                                    bounds.origin.y += next - offset.y;
                                    offset.y = next;
                                    handle.set_offset(offset);
                                    w.request_animation_frame();
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                }),
        )
    }
}
