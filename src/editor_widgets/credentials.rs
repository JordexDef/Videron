//! Credentials are available in an unlocked private note only. Neither display,
//! search nor the clipboard uses the underlying password without an explicit action.
use super::*;
use crate::library_tools::Hint;
use std::collections::BTreeMap;

#[cfg(feature = "screenshots")]
mod checks;
mod feedback;
mod filter;

// Don't let the parent editor steal focus before the button's mouse-up.
// Losing the current input early can move a filtered row under the pointer.
fn keep_focus(_: &MouseDownEvent, w: &mut Window, _: &mut App) {
    w.prevent_default();
}

struct Reveal {
    row: usize,
    entry: usize,
    _activation: Subscription,
    _blur: Subscription,
}

fn copy_value(raw: &Value, key: &str) -> Option<String> {
    let get = |name: &str| raw[name].as_str().filter(|v| !v.is_empty());
    match key {
        "pair" => Some(format!("{}:{}", get("login")?, get("password")?)),
        "login" | "password" => get(key).map(str::to_owned),
        _ => None,
    }
}

// Unlike the focused input, an idle row has no caret to place. Use a
// constant mask so a glance at the list cannot reveal password lengths.
fn idle_field_text<'a>(key: &str, value: &'a str, revealing: bool) -> &'a str {
    if key == "password" && !revealing && !value.is_empty() {
        "••••••••"
    } else {
        value
    }
}

// Entry controls are single-line. A fixed row height lets the drag target
// be computed in constant time, including on a long, scrolled list.
const ENTRY_HEIGHT: f32 = 58.;
const GRIP_WIDTH: f32 = 24.;

fn destination(from: usize, len: usize, y: f32) -> Option<usize> {
    if len < 2 || from >= len || !y.is_finite() {
        return None;
    }
    let boundary = (y / ENTRY_HEIGHT).round().clamp(0., len as f32) as usize;
    Some(boundary - usize::from(boundary > from))
}

fn moved(block: &Value, from: usize, to: usize) -> Option<Value> {
    let count = block["entries"].as_array()?.len();
    if from == to || from.max(to) >= count {
        return None;
    }
    let mut next = block.clone();
    let entries = next["entries"].as_array_mut()?;
    if from < to {
        entries[from..=to].rotate_left(1);
    } else {
        entries[to..=from].rotate_right(1);
    }
    Some(next)
}

// Keep no text in the drag state. An ordinary OS drag could expose it
// outside Videron, especially if a password was just being edited.
struct Grip {
    row: usize,
    entry: usize,
    revision: u64,
    start_y: Pixels,
    pointer: Option<Point<Pixels>>,
    to: Option<usize>,
    _activation: Subscription,
    _blur: Subscription,
}

#[derive(Default)]
pub(super) struct Credentials {
    reveal: Option<Reveal>,
    search: BTreeMap<usize, Entity<CaptionInput>>,
    button: Option<filter::Button>,
    feedback: Option<feedback::Feedback>,
    grip: Option<Grip>,
    bounds: BTreeMap<usize, Bounds<Pixels>>,
    hover: Option<usize>,
    pub(super) scroll_to: Option<(usize, usize)>,
    #[cfg(feature = "screenshots")]
    targets: checks::Targets,
    #[cfg(feature = "screenshots")]
    test_active: bool,
}
impl Credentials {
    fn dragging(&self) -> Option<&Grip> {
        self.grip.as_ref().filter(|g| g.pointer.is_some())
    }

    pub(super) fn clear_if_stale(&mut self, body: &[Value], revision: u64) {
        let valid = |row: usize| body.get(row).is_some_and(|b| b["type"] == "credentials");
        self.search.retain(|row, _| {
            valid(*row)
                && body[*row]["entries"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty())
        });
        if self
            .button
            .as_ref()
            .is_some_and(|button| !valid(button.row))
        {
            self.button = None;
        }
        self.hover = self.hover.filter(|row| valid(*row));
        self.feedback = None;
        self.reveal = None;
        self.bounds.clear();
        if self.grip.as_ref().is_some_and(|g| g.revision != revision) {
            self.grip = None;
        }
    }
}

#[cfg(not(feature = "screenshots"))]
impl Credentials {
    fn target<T>(&self, d: T, _: usize, _: usize, _: &'static str) -> T {
        d
    }
}

impl Editor {
    fn hide_secret(&mut self, cx: &mut Context<Self>) {
        if self.widgets.credentials.reveal.take().is_some() {
            cx.notify();
        }
    }

    fn reveal_secret(&mut self, row: usize, entry: usize, w: &mut Window, cx: &mut Context<Self>) {
        let active = w.is_window_active();
        #[cfg(feature = "screenshots")]
        let active = active || (self.widgets.credentials.test_active && session::smoke(cx));
        if !self.private || !active || session::pending(cx) {
            return;
        }
        if self
            .widgets
            .credentials
            .reveal
            .as_ref()
            .is_some_and(|r| (r.row, r.entry) == (row, entry))
        {
            self.hide_secret(cx);
            return;
        }
        self.widgets.field = None;
        self.focus.focus(w, cx);
        let at = crate::editor_doc::Pos { row, byte: 0 };
        self.doc.select(at, at);
        let activation = cx.observe_window_activation(w, |v, w, cx| {
            if !w.is_window_active() {
                v.hide_secret(cx);
            }
        });
        let blur = cx.on_blur(&self.focus, w, |v, _, cx| v.hide_secret(cx));
        self.widgets.credentials.reveal = Some(Reveal {
            row,
            entry,
            _activation: activation,
            _blur: blur,
        });
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn begin_login_drag(
        &mut self,
        row: usize,
        entry: usize,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        w.prevent_default();
        if !self.private
            || session::pending(cx)
            || self
                .widgets
                .field
                .as_ref()
                .is_some_and(|f| f.input.read(cx).composing())
        {
            return;
        }
        self.widgets.field = None;
        self.widgets.credentials.reveal = None;
        self.focus.focus(w, cx);
        let at = crate::editor_doc::Pos { row, byte: 0 };
        self.doc.select(at, at);
        let activation = cx.observe_window_activation(w, |v, w, cx| {
            if !w.is_window_active() {
                v.clear_login_grip(cx);
            }
        });
        let blur = cx.on_blur(&self.focus, w, |v, _, cx| v.clear_login_grip(cx));
        self.widgets.credentials.grip = Some(Grip {
            row,
            entry,
            revision: self.doc.revision(),
            start_y: event.position.y,
            pointer: Some(event.position),
            to: Some(entry),
            _activation: activation,
            _blur: blur,
        });
        cx.notify();
    }

    fn clear_login_grip(&mut self, cx: &mut Context<Self>) {
        if self.widgets.credentials.grip.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn cancel_login_drag(&mut self, cx: &mut Context<Self>) {
        if self.widgets.credentials.dragging().is_some() {
            self.clear_login_grip(cx);
        }
    }

    fn login_target(&self, point: Point<Pixels>) -> Option<usize> {
        let g = self.widgets.credentials.grip.as_ref()?;
        let bounds = self.widgets.credentials.bounds.get(&g.row)?;
        if !self.scroll.bounds().contains(&point)
            || point.x < bounds.left() - px(16.)
            || point.x > bounds.right() + px(16.)
            || point.y < bounds.top() - px(16.)
            || point.y > bounds.bottom() + px(16.)
        {
            return None;
        }
        let count = self.doc.body.get(g.row)?["entries"].as_array()?.len();
        destination(g.entry, count, f32::from(point.y - bounds.top()))
    }

    pub(crate) fn login_drag_motion(
        &mut self,
        event: &MouseMoveEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(g) = self.widgets.credentials.dragging() else {
            return false;
        };
        if !event.dragging() || g.revision != self.doc.revision() || session::pending(cx) {
            self.clear_login_grip(cx);
            return false;
        }
        let to = self.login_target(event.position);
        let g = self.widgets.credentials.grip.as_mut().unwrap();
        g.pointer = Some(event.position);
        let viewport = self.scroll.bounds();
        let edge = event.position.y < viewport.top() + px(22.)
            || event.position.y > viewport.bottom() - px(filter::FOOTER + 22.);
        if g.to != to || (to.is_some() && edge) {
            g.to = to;
            cx.notify();
        }
        cx.stop_propagation();
        true
    }

    pub(crate) fn finish_login_drag(
        &mut self,
        event: &MouseUpEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(g) = self.widgets.credentials.dragging() else {
            return false;
        };
        cx.stop_propagation();
        let entry = g.entry;
        let to = self.login_target(event.position);
        if let Some(to) = to {
            let g = self.widgets.credentials.grip.as_mut().unwrap();
            g.pointer = None;
            g.to = None;
            if to != entry {
                self.move_login(to, cx);
            }
            cx.notify();
        } else {
            self.clear_login_grip(cx);
        }
        true
    }

    pub(crate) fn login_grip_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(g) = &self.widgets.credentials.grip else {
            return false;
        };
        if event.keystroke.key == "escape" {
            self.clear_login_grip(cx);
            return true;
        }
        if g.pointer.is_none() && event.keystroke.modifiers == Modifiers::default() {
            let delta = match event.keystroke.key.as_str() {
                "up" => -1,
                "down" => 1,
                _ => 0,
            };
            if delta != 0 {
                if let Some(to) = g.entry.checked_add_signed(delta) {
                    self.move_login(to, cx);
                }
                return true;
            }
        }
        // Other shortcuts (including undo) follow the normal editor route.
        self.clear_login_grip(cx);
        false
    }

    fn move_login(&mut self, to: usize, cx: &mut Context<Self>) {
        let Some(g) = &self.widgets.credentials.grip else {
            return;
        };
        let row = g.row;
        if !self.private
            || session::pending(cx)
            || self.doc.revision() != g.revision
            || !self.widgets.credentials.query(row, cx).is_empty()
        {
            self.clear_login_grip(cx);
            return;
        }
        let Some(next) = moved(&self.doc.body[row], g.entry, to) else {
            return;
        };
        self.doc.update(row, next);
        let grip = self.widgets.credentials.grip.as_mut().unwrap();
        grip.entry = to;
        grip.revision = self.doc.revision();
        if let Some(bounds) = self.widgets.credentials.bounds.get(&row) {
            let viewport = self.scroll.bounds();
            let top = bounds.top() + px(to as f32 * ENTRY_HEIGHT);
            let above = viewport.top() - top;
            let below = viewport.bottom() - top - px(ENTRY_HEIGHT + filter::FOOTER);
            let delta = above.max(px(0.)) + below.min(px(0.));
            if delta != px(0.) {
                self.scroll
                    .set_offset(point(px(0.), self.scroll.offset().y + delta));
            }
        }
        self.changed(cx);
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_login_grip(&self, row: usize, entry: usize) -> Point<Pixels> {
        let bounds = self.widgets.credentials.bounds[&row];
        bounds.origin
            + point(
                px(4. + GRIP_WIDTH / 2.),
                px((entry as f32 + 0.5) * ENTRY_HEIGHT),
            )
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_login_drag(&self) -> Option<(usize, usize, usize)> {
        let g = self.widgets.credentials.dragging()?;
        Some((g.row, g.entry, g.to?))
    }

    fn paint_login_rows(
        &mut self,
        row: usize,
        index: Option<usize>,
        bounds: Bounds<Pixels>,
        w: &mut Window,
    ) {
        self.widgets.credentials.bounds.insert(row, bounds);
        if self
            .widgets
            .credentials
            .scroll_to
            .is_some_and(|(r, _)| r == row)
        {
            self.widgets.credentials.scroll_to = None;
            if let Some(i) = index {
                let viewport = self.scroll.bounds();
                let top = bounds.top() + px(i as f32 * ENTRY_HEIGHT);
                let above = viewport.top() - top;
                let below = viewport.bottom() - top - px(ENTRY_HEIGHT + filter::FOOTER);
                let delta = above.max(px(0.)) + below.min(px(0.));
                if delta != px(0.) {
                    let offset = self.scroll.offset();
                    self.scroll.set_offset(point(
                        offset.x,
                        (offset.y + delta).clamp(-self.scroll.max_offset().y, px(0.)),
                    ));
                    w.request_animation_frame();
                }
            }
        }
        let Some(g) = self.widgets.credentials.dragging().filter(|g| g.row == row) else {
            return;
        };
        let Some(pt) = g.pointer else { return };
        // A click near the edge should focus the grip for keyboard input,
        // never start scrolling or move a row on its own.
        if (pt.y - g.start_y).abs() < px(4.) {
            return;
        }
        let to = self.login_target(pt);
        if to != g.to {
            self.widgets.credentials.grip.as_mut().unwrap().to = to;
            w.request_animation_frame();
        }
        let viewport = self.scroll.bounds();
        let delta = if to.is_none() {
            return;
        } else if pt.y < viewport.top() + px(22.) && bounds.top() < viewport.top() {
            (viewport.top() - bounds.top()).min(px(10.))
        } else if pt.y > viewport.bottom() - px(filter::FOOTER + 22.)
            && bounds.bottom() > viewport.bottom() - px(filter::FOOTER)
        {
            (viewport.bottom() - px(filter::FOOTER) - bounds.bottom()).max(px(-10.))
        } else {
            return;
        };
        let offset = self.scroll.offset();
        let y = (offset.y + delta).clamp(-self.scroll.max_offset().y, px(0.));
        if y != offset.y {
            self.scroll.set_offset(point(offset.x, y));
            w.request_animation_frame();
        }
    }

    pub(super) fn credentials_view(
        &mut self,
        row: usize,
        pal: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(entries) = self.doc.body[row]["entries"].as_array() else {
            return div().child(crate::tr("Блок недоступен")).into_any_element();
        };
        let state = &self.widgets.credentials;
        #[cfg(feature = "screenshots")]
        state.targets.borrow_mut().retain(|(r, _, _), _| *r != row);
        let query = state.query(row, cx);
        let visible = self.visible_logins(row, entries, &query);
        let count = (visible.len(), entries.len());
        let reorder = entries.len() > 1 && query.is_empty() && entries.iter().all(Value::is_object);
        let grip = state.grip.as_ref().filter(|g| g.row == row);
        let focused = self
            .widgets
            .field
            .as_ref()
            .is_some_and(|field| field.row == row)
            || grip.is_some()
            || state.button(row).is_some()
            || state
                .search
                .get(&row)
                .is_some_and(|field| field.read(cx).focus_handle(cx).is_focused(w));
        let show_title =
            entries.is_empty() || !query.is_empty() || state.hover == Some(row) || focused;
        let owner = cx.entity();
        let scroll_to = state
            .scroll_to
            .filter(|(r, _)| *r == row)
            .and_then(|(_, i)| visible.iter().position(|v| *v == i));
        // The three fields share the remaining width. Keep at least 64 px of
        // text per field before resorting to horizontal scrolling.
        let mut list = div().relative().flex().flex_col().min_w(px(428.)).child(
            canvas(
                |_, _, _| (),
                move |bounds, _, w, cx| {
                    owner.update(cx, |v, _| v.paint_login_rows(row, scroll_to, bounds, w));
                },
            )
            .absolute()
            .inset_0(),
        );
        for entry in visible {
            let raw = &entries[entry];
            let feedback = state
                .feedback
                .as_ref()
                .filter(|f| f.row == row && f.entry == entry);
            let mut line = div()
                .id(("editor-login-line", entry))
                .h(px(ENTRY_HEIGHT))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap_1()
                .px_1()
                .py_1()
                .border_t_1()
                .border_color(rgb(pal.line));
            let revealing = self
                .widgets
                .credentials
                .reveal
                .as_ref()
                .is_some_and(|s| s.row == row && s.entry == entry);
            if reorder {
                let active = grip.is_some_and(|g| g.entry == entry);
                let dragging = active && grip.is_some_and(|g| g.pointer.is_some());
                line = line
                    .relative()
                    .when(dragging, |d| d.bg(rgb(pal.panel)))
                    .child(
                        control("login-grip", pal, active)
                            .w(px(GRIP_WIDTH))
                            .px_0()
                            .flex_shrink_0()
                            .text_size(px(15.))
                            .text_color(rgb(if active { pal.text } else { pal.muted }))
                            .cursor(if dragging {
                                CursorStyle::ClosedHand
                            } else {
                                CursorStyle::OpenHand
                            })
                            .child("⠿")
                            .tooltip(move |_, cx| {
                                cx.new(|_| Hint("Перетащите запись или нажмите ↑ и ↓", pal))
                                    .into()
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |v, e, w, cx| {
                                    v.begin_login_drag(row, entry, e, w, cx);
                                }),
                            )
                            .when(active, |d| {
                                d.on_mouse_down_out(
                                    cx.listener(|v, _, _, cx| v.clear_login_grip(cx)),
                                )
                            }),
                    );
                if let Some(g) = grip
                    && g.to == Some(entry)
                    && !active
                {
                    let marker = div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .h(px(2.))
                        .when(g.entry > entry, |d| d.top_0())
                        .when(g.entry < entry, |d| d.bottom_0())
                        .bg(rgb(pal.outline[1]));
                    #[cfg(feature = "screenshots")]
                    let marker = crate::library_checks::watch_filter(marker, "login-insertion");
                    line = line.child(marker);
                }
            } else if entries.len() > 1 {
                // Keep the text columns aligned when filtering hides the handle.
                line = line.child(div().w(px(GRIP_WIDTH)).flex_shrink_0());
            }
            for (key, label) in [
                ("resource", "Ресурс"),
                ("login", "Логин"),
                ("password", "Пароль"),
            ] {
                let slot = Slot::Login { entry, key };
                let active = self
                    .widgets
                    .field
                    .as_ref()
                    .filter(|f| f.row == row && f.slot == slot);
                let value = raw[key].as_str().unwrap_or("");
                let ring = active.is_some() && w.last_input_was_keyboard();
                let mut field = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .px_1()
                    .rounded_md()
                    .border_1()
                    .border_color(if ring { rgb(pal.outline[1]) } else { rgba(0) })
                    .when(active.is_some(), |d| d.bg(rgb(pal.panel)))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(pal.muted))
                            .child(crate::tr(label)),
                    );
                if let Some(f) = active {
                    field = field
                        .capture_key_down(cx.listener(Self::field_keys))
                        .child(f.input.clone());
                } else {
                    let text = idle_field_text(key, value, revealing);
                    field = field
                        .cursor(CursorStyle::IBeam)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |v, _, w, cx| {
                                cx.stop_propagation();
                                v.hide_secret(cx);
                                v.begin_field(row, slot, w, cx);
                            }),
                        )
                        .child(
                            div()
                                .truncate()
                                .line_height(px(28.))
                                .text_size(px(15.))
                                .h(px(28.))
                                .child(text.to_owned()),
                        );
                }
                let id = match key {
                    "resource" => "resource-field",
                    "login" => "login-field",
                    _ => "password-field",
                };
                line = line.child(state.target(field, row, entry, id));
                if key == "password" {
                    let label = if revealing {
                        "Скрыть пароль"
                    } else {
                        "Показать пароль"
                    };
                    let reveal = control("login-reveal", pal, revealing)
                        .size(px(26.))
                        .px_0()
                        .flex_shrink_0()
                        .role(accesskit::Role::Button)
                        .aria_label(crate::tr(label))
                        .aria_toggled(revealing.into())
                        .when(value.is_empty(), |d| d.invisible())
                        .tooltip(move |_, cx| cx.new(|_| Hint(label, pal)).into())
                        .child(crate::ink_text::eye(if revealing {
                            pal.text
                        } else {
                            pal.muted
                        }))
                        .on_mouse_down(MouseButton::Left, keep_focus)
                        .on_click(
                            cx.listener(move |v, _, w, cx| v.reveal_secret(row, entry, w, cx)),
                        )
                        .when(revealing, |d| {
                            d.on_mouse_down_out(cx.listener(|v, _, _, cx| v.hide_secret(cx)))
                        });
                    line = line.child(state.target(reveal, row, entry, "reveal"));
                }
                if key != "resource" {
                    line =
                        line.child(self.copy_control(row, entry, key, !value.is_empty(), pal, cx));
                }
            }
            let pair = ["login", "password"]
                .iter()
                .all(|key| raw[*key].as_str().is_some_and(|v| !v.is_empty()));
            let remove = control("remove-login", pal, false)
                .size(px(26.))
                .px_0()
                .flex_shrink_0()
                .role(accesskit::Role::Button)
                .aria_label(crate::tr("Убрать запись"))
                .tooltip(move |_, cx| cx.new(|_| Hint("Убрать запись", pal)).into())
                .text_color(rgb(pal.muted))
                .child("−")
                .on_mouse_down(MouseButton::Left, keep_focus)
                .on_click(cx.listener(move |v, _, w, cx| v.remove_login(row, entry, w, cx)));
            line = line
                .relative()
                .child(self.copy_control(row, entry, "pair", pair, pal, cx))
                .child(state.target(remove, row, entry, "remove"));
            if let Some(f) = feedback {
                let message = crate::tr(f.message());
                // Only an action name is announced. Never send the value to
                // AccessKit. The line's geometry stays fixed on a failed write.
                let status = div()
                    .id("copy-status")
                    .absolute()
                    .role(accesskit::Role::Status)
                    .aria_label(message.clone())
                    .a11y_synthetic_children(|node| {
                        node.parent_node().set_live(accesskit::Live::Polite)
                    })
                    .when(f.success(), |d| d.size(px(1.)))
                    .when(!f.success(), |d| {
                        d.top_0()
                            .right_1()
                            .px_1()
                            .bg(rgb(pal.panel))
                            .text_color(rgb(pal.outline[3]))
                            .line_height(px(13.))
                            .text_size(px(11.))
                            .child(message)
                    });
                line = line.child(status);
            }
            list = list.child(line);
        }
        if count.0 == 0 {
            list = list.child(
                div()
                    .py_2()
                    .px_3()
                    .text_size(px(13.))
                    .text_color(rgb(pal.muted))
                    .child(crate::tr(if entries.is_empty() {
                        "Пока нет записей"
                    } else {
                        "Записи не найдены"
                    })),
            );
        }
        // Reserve the header once. Only opacity changes when the pointer
        // enters or a field gains focus, never the positions of the rows.
        let title = div()
            .h(px(26.))
            .px_2()
            .flex()
            .items_center()
            .bg(rgb(pal.panel))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(pal.text))
            .child(crate::tr("Логины и пароли"));
        let title = if !show_title {
            title.invisible().into_any_element()
        } else if crate::display::reduced_motion(cx) {
            title.into_any_element()
        } else {
            let fade = Animation::new(std::time::Duration::from_millis(120));
            title
                .with_animation(("login-title", row), fade, |d, t| d.opacity(t))
                .into_any_element()
        };
        let footer = self.login_footer(row, count, pal, w, cx);
        div()
            .id(("editor-credentials", row))
            .relative()
            .w_full()
            .rounded_md()
            .border_1()
            .border_color(rgb(pal.line))
            .role(accesskit::Role::Group)
            .aria_label(crate::tr("Логины и пароли"))
            .on_hover(cx.listener(move |v, over: &bool, _, cx| {
                let state = &mut v.widgets.credentials;
                if *over {
                    state.hover = Some(row);
                } else if state.hover == Some(row) {
                    state.hover = None;
                }
                cx.notify();
            }))
            .capture_key_down(cx.listener(move |v, e, w, cx| {
                if v.login_shortcut(row, e, w, cx) {
                    w.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .child(title)
            .child(
                div()
                    .id("login-scroll")
                    .w_full()
                    .overflow_x_scroll()
                    .child(list),
            )
            .child(div().h(px(filter::FOOTER)))
            .child(footer)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn idle_password_mask_does_not_disclose_length() {
        use super::idle_field_text;
        for value in ["x", "длинный тестовый пароль"] {
            assert_eq!(idle_field_text("password", value, false), "••••••••");
            assert_eq!(idle_field_text("password", value, true), value);
            assert_eq!(idle_field_text("login", value, false), value);
        }
        assert_eq!(idle_field_text("password", "", false), "");
    }

    #[test]
    fn copy_pair_preserves_colons_and_skips_empty_fields() {
        let mut raw = serde_json::json!({"login":"user","password":" a:b "});
        assert_eq!(
            super::copy_value(&raw, "pair").as_deref(),
            Some("user: a:b ")
        );
        raw["login"] = "".into();
        assert_eq!(super::copy_value(&raw, "pair"), None);
        assert_eq!(
            super::copy_value(&raw, "password").as_deref(),
            Some(" a:b ")
        );
    }

    #[test]
    fn moving_credentials_keeps_whole_entries_and_is_one_undo() {
        let block = serde_json::json!({"type":"credentials","entries":[{"resource":"a","login":"u","password":"test-a"},{"resource":"b","login":"v","password":"test-b"}]});
        assert!(super::moved(&block, 0, 0).is_none());
        assert!(super::moved(&block, 1, 2).is_none());
        let mut doc = crate::editor_doc::Doc::new(vec![block.clone()]);
        doc.update(0, super::moved(&block, 0, 1).unwrap());
        assert_eq!(doc.body[0]["entries"][1], block["entries"][0]);
        doc.undo(false);
        assert_eq!(doc.body[0], block);
    }

    #[test]
    fn arbitrary_moves_insert_at_the_boundary_preserving_neighbors_and_metadata() {
        let block = serde_json::json!({"type":"credentials","metadata":{"id":"fixture"},"entries":[
            {"resource":"A","login":"same","password":"one","extra":{"id":12}},
            {"resource":"B","login":"same","password":"two"},
            {"resource":"C","login":"same","password":"three"},
            {"resource":"D","login":"same","password":"four"}
        ]});
        let mut doc = crate::editor_doc::Doc::new(vec![block.clone()]);
        let mut edited = block.clone();
        edited["entries"][0]["login"] = "changed".into();
        doc.update_field(0, edited.clone(), 42);
        let moved = super::moved(&edited, 0, 3).unwrap();
        assert_eq!(moved["metadata"], block["metadata"]);
        for (now, before) in [1, 2, 3, 0].into_iter().enumerate() {
            assert_eq!(moved["entries"][now], edited["entries"][before]);
        }
        assert_eq!(super::moved(&moved, 3, 0).unwrap(), edited);
        doc.update(0, moved.clone());
        doc.undo(false);
        assert_eq!(doc.body[0], edited);
        doc.undo(false);
        assert_eq!(doc.body[0], block);
        doc.undo(true);
        assert_eq!(doc.body[0], edited);
        doc.undo(true);
        assert_eq!(doc.body[0], moved);
    }

    #[test]
    fn pointer_chooses_nearest_gap_skipping_the_source_row() {
        let at = |from, y| super::destination(from, 4, y * super::ENTRY_HEIGHT);
        assert_eq!(at(1, -0.1), Some(0));
        assert_eq!(at(1, 0.49), Some(0));
        assert_eq!(at(1, 0.51), Some(1));
        assert_eq!(at(1, 2.49), Some(1));
        assert_eq!(at(1, 2.51), Some(2));
        assert_eq!(at(1, 4.1), Some(3));
        assert_eq!(at(4, 0.), None);
        assert_eq!(at(1, f32::NAN), None);
        assert_eq!(super::destination(0, 1, 0.), None);
    }
}
