//! Block actions are local to the editor. A grip click must not share the
//! release of a drag, and a menu must never keep acting on a removed row.
use super::*;
use crate::session_panel::control;

#[derive(Default)]
pub(super) struct Grip {
    pub(super) click: Option<Point<Pixels>>,
    pub(super) focused: Option<usize>,
    return_to_grip: bool,
    moved: bool,
    invalid: bool,
}

pub(super) fn near(a: Point<Pixels>, b: Point<Pixels>) -> bool {
    (a.x - b.x).abs().max((a.y - b.y).abs()) < px(4.)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockAction {
    Up,
    Down,
    Before,
    Image,
    Remove,
}
impl BlockAction {
    fn label(self) -> &'static str {
        match self {
            Self::Up => "Переместить выше",
            Self::Down => "Переместить ниже",
            Self::Before => "Вставить абзац выше",
            Self::Image => "Подпись и размер",
            Self::Remove => "Удалить блок",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Up => "block-up",
            Self::Down => "block-down",
            Self::Before => "block-before",
            Self::Image => "block-image",
            Self::Remove => "block-remove",
        }
    }

    fn enabled(self, row: usize, n: usize) -> bool {
        row < n
            && match self {
                Self::Up => row > 0,
                Self::Down => row + 1 < n,
                _ => true,
            }
    }

    fn list(image: bool) -> &'static [Self] {
        use self::BlockAction::*;
        if image {
            &[Up, Down, Before, Image, Remove]
        } else {
            &[Up, Down, Before, Remove]
        }
    }
}

fn label(row: usize, n: usize) -> String {
    crate::tr_format(
        "Блок {position} из {total}",
        &[
            ("position", &(row + 1).to_string()),
            ("total", &n.to_string()),
        ],
    )
}

fn menu_anchor(start: f32, end: f32, room: f32, height: f32, beside: bool) -> f32 {
    let last = (room - height - 4.).max(4.);
    let above = start - height - 2.;
    let below = end + 2.;
    let y = if beside {
        start
    } else if below <= last {
        below
    } else if above >= 4. {
        above
    } else {
        // A tall block fills the viewport. Keep its grip and first line clear.
        start + 32.
    };
    y.clamp(4., last)
}

// The Go editor reads src and alt and fits to the note. An omitted width
// keeps its original behavior. Never change raster bytes or canvas geometry.
fn width_input(s: &str) -> Result<Option<u32>, ()> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    s.parse::<u32>()
        .ok()
        .filter(|n| (1..=16_384).contains(n))
        .map(Some)
        .ok_or(())
}

fn picture_edit(block: &Value, alt: &str, width: Option<u32>) -> Option<Value> {
    if block["type"] != "image" {
        return None;
    }
    let old = block["alt"].as_str().unwrap_or_default();
    if old == alt && Editor::picture_width(block) == width {
        return None;
    }
    let mut next = block.clone();
    if old != alt {
        if next.get("fileName").is_none()
            && !old.contains(['/', '\\'])
            && old.rsplit_once('.').is_some_and(|(_, ext)| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "jpg" | "jpeg" | "gif" | "png" | "avif" | "bmp" | "webp"
                )
            })
        {
            next["fileName"] = old.into();
        }
        next["alt"] = alt.into();
    }
    if let Some(width) = width {
        next["displayWidth"] = width.into();
    } else {
        next.as_object_mut()?.remove("displayWidth");
    }
    Some(next)
}

impl Editor {
    pub(crate) fn picture_width(b: &Value) -> Option<u32> {
        b["displayWidth"]
            .as_u64()
            .filter(|w| (1..=16_384).contains(w))
            .map(|n| n as u32)
    }

    fn select_block(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.resume(w, cx);
        if self.doc.caret.row != row || self.doc.anchor.row != row {
            let at = Pos { row, byte: 0 };
            self.select_to(at, false, w, cx);
        }
    }

    pub(super) fn show_block_menu(
        &mut self,
        row: usize,
        from_grip: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if row >= self.doc.body.len() {
            return;
        }
        self.select_block(row, w, cx);
        self.menu = Some(Menu::Block(row));
        self.feedback.menu(true);
        self.grip.return_to_grip = from_grip;
        self.choice = BlockAction::list(self.doc.body[row]["type"] == "image")
            .iter()
            .position(|a| a.enabled(row, self.doc.body.len()))
            .unwrap_or(0);
        let scroll = ScrollHandle::new();
        // The title is the first child, followed by one child per action.
        scroll.scroll_to_item(self.choice + 1);
        self.menu_scroll = Some(scroll);
        cx.notify();
    }

    pub(crate) fn show_picture_menu(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.doc.body.get(row).is_none_or(|b| b["type"] != "image") {
            return;
        }
        self.select_block(row, w, cx);
        self.menu = Some(Menu::Image(row));
        self.feedback.menu(true);
        let b = &self.doc.body[row];
        let value = b["alt"].as_str().unwrap_or_default().to_owned();
        let width = Self::picture_width(b)
            .map(|w| w.to_string())
            .unwrap_or_default();
        let caption = cx.new(|cx| {
            CaptionInput::single_line(value, cx)
                .placeholder("Подпись")
                .limit(2048)
        });
        let size = cx.new(|cx| {
            CaptionInput::single_line(width, cx)
                .placeholder("Авто")
                .limit(12)
        });
        cx.observe(&size, |v, input, cx| {
            if v.grip.invalid
                && v.replace.as_ref() == Some(&input)
                && width_input(input.read(cx).as_str()).is_ok()
            {
                v.grip.invalid = false;
                cx.notify();
            }
        })
        .detach();
        self.replace = Some(size);
        caption.update(cx, |f, cx| f.focus_and_select(w, cx));
        self.query = Some(caption);
        cx.notify();
    }

    fn apply_picture(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.menu != Some(Menu::Image(row)) {
            return;
        }
        let (Some(q), Some(f)) = (&self.query, &self.replace) else {
            return;
        };
        let Ok(width) = width_input(f.read(cx).as_str()) else {
            self.grip.invalid = true;
            f.update(cx, |input, cx| input.focus_and_select(w, cx));
            cx.notify();
            return;
        };
        let next = self
            .doc
            .body
            .get(row)
            .and_then(|b| picture_edit(b, q.read(cx).as_str().trim(), width));
        self.resume(w, cx);
        if let Some(next) = next {
            self.doc.update(row, next);
            self.reset_picture_zoom(row);
            self.changed(cx);
        }
    }

    pub(super) fn move_from_grip(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from == to || from.max(to) >= self.doc.body.len() {
            return;
        }
        self.doc.move_block(from, to);
        self.changed(cx);
        self.landed(to, cx);
        self.grip.focused = Some(to);
        self.grip.moved = true;
        if self.windowed.list.is_none() {
            self.scroll.scroll_to_item(to);
        }
    }

    fn block_command(
        &mut self,
        action: BlockAction,
        row: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !action.enabled(row, self.doc.body.len()) {
            return;
        }
        self.resume(w, cx);
        match action {
            BlockAction::Image => return self.show_picture_menu(row, w, cx),
            BlockAction::Up | BlockAction::Down => {
                let to = if action == BlockAction::Up {
                    row - 1
                } else {
                    row + 1
                };
                return self.move_from_grip(row, to, cx);
            }
            BlockAction::Before => self.doc.insert_paragraph(row),
            BlockAction::Remove => self.doc.remove(row),
        }
        self.changed(cx);
    }

    pub(super) fn block_shortcut(
        &mut self,
        key: &str,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_quick() || self.drag.is_some() || self.menu.is_some() {
            return false;
        }
        let m = e.keystroke.modifiers;
        let row = self.doc.caret.row;
        let grip = self.grip.focused == Some(row);
        let plain = m == Modifiers::default();
        let direct = m.alt && !m.shift && !m.control && !m.platform;
        match key {
            "f10" if m.shift && !m.alt && !m.control && !m.platform => {
                self.show_block_menu(row, grip, w, cx)
            }
            "up" | "down" if direct || grip && plain => {
                self.block_command(
                    if key == "up" {
                        BlockAction::Up
                    } else {
                        BlockAction::Down
                    },
                    row,
                    w,
                    cx,
                );
            }
            "delete" | "backspace" if grip && plain => {
                if !e.is_held {
                    self.block_command(BlockAction::Remove, row, w, cx);
                }
            }
            "enter" | "space" if grip && plain => self.show_block_menu(row, true, w, cx),
            "escape" if grip => self.resume(w, cx),
            _ => {
                if self.grip.focused.take().is_some() {
                    cx.notify();
                }
                return false;
            }
        }
        true
    }

    pub(super) fn block_menu_key(
        &mut self,
        row: usize,
        key: &str,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let m = e.keystroke.modifiers;
        if key == "escape" || key == "f10" && m.shift {
            // Esc returns to the control that opened the menu. A keyboard
            // invocation from selected text must keep the selection editable.
            let restore_grip = self.grip.return_to_grip && row < self.doc.body.len();
            self.resume(w, cx);
            if restore_grip {
                self.grip.focused = Some(row);
            }
            return true;
        }
        if self.menu == Some(Menu::Image(row)) {
            match key {
                "tab" => {
                    let a = self.query.as_ref().unwrap();
                    let b = self.replace.as_ref().unwrap();
                    let next = if a.read(cx).focus_handle(cx).is_focused(w) {
                        b
                    } else {
                        a
                    };
                    next.update(cx, |v, cx| v.focus_and_select(w, cx));
                }
                "enter" if !e.is_held => self.apply_picture(row, w, cx),
                _ => return false,
            }
            return true;
        }
        if crate::shortcuts::command(&e.keystroke) {
            self.resume(w, cx);
            return false;
        }
        let n = self.doc.body.len();
        if row >= n {
            self.resume(w, cx);
            return true;
        }
        let actions = BlockAction::list(self.doc.body[row]["type"] == "image");
        let allowed = |i: usize| actions[i].enabled(row, n);
        match key {
            "up" | "down" if m.alt => self.block_command(
                if key == "up" {
                    BlockAction::Up
                } else {
                    BlockAction::Down
                },
                row,
                w,
                cx,
            ),
            "up" | "down" | "tab" => {
                let step = if key == "up" || key == "tab" && m.shift {
                    actions.len() - 1
                } else {
                    1
                };
                for _ in actions {
                    self.choice = (self.choice + step) % actions.len();
                    if allowed(self.choice) {
                        break;
                    }
                }
            }
            "home" => self.choice = (0..actions.len()).find(|&i| allowed(i)).unwrap_or(0),
            "end" => self.choice = actions.len() - 1,
            "enter" | "space" if !e.is_held => self.block_command(actions[self.choice], row, w, cx),
            "delete" if !e.is_held => self.block_command(BlockAction::Remove, row, w, cx),
            _ => {}
        }
        if let Some(scroll) = &self.menu_scroll {
            scroll.scroll_to_item(self.choice + 1);
        }
        cx.notify();
        true
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_grip(&self, w: &Window) -> (Option<usize>, Option<usize>) {
        assert!(self.focus.is_focused(w));
        let menu = match self.menu {
            Some(Menu::Block(row)) => Some(row),
            _ => None,
        };
        (menu, self.grip.focused)
    }

    pub(super) fn grip_status(&self, w: &Window, _cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.menu.is_some() {
            return None;
        }
        let mut announcement = None;
        let hint = if self.whole_copy.is_some() {
            let key = if cfg!(target_os = "macos") {
                "⌘C"
            } else {
                "Ctrl+C"
            };
            format!(
                "{}    {key}   ·   Esc",
                crate::tr("Весь текст без учётных данных")
            )
        } else if let Some(row) = self.body_focus(w) {
            let block = &self.doc.body[row];
            let activate = navigation::indents(block)
                || block["type"] == "drawing"
                || self.private && block["type"] == "credentials";
            let enter = if activate { "   ·   Enter" } else { "" };
            format!(
                "{}    Tab   ·   {}{enter}",
                label(row, self.doc.body.len()),
                crate::shortcuts::label("Shift+Tab")
            )
        } else {
            let row = self.grip.focused.filter(|&row| self.doc.caret.row == row)?;
            let count = self.doc.body.len();
            if self.grip.moved {
                announcement = Some(crate::tr_format(
                    "Блок перемещён на позицию {position} из {total}",
                    &[
                        ("position", &(row + 1).to_string()),
                        ("total", &count.to_string()),
                    ],
                ));
            }
            let keys = match (row > 0, row + 1 < count) {
                (true, true) => "↑ ↓   ·   Esc",
                (true, false) => "↑   ·   Esc",
                (false, true) => "↓   ·   Esc",
                (false, false) => "Esc",
            };
            format!("{}    {keys}", label(row, count))
        };
        Some(
            div()
                .id("editor-block-status")
                .accessibility_id("editor-block-status")
                .role(accesskit::Role::Status)
                .aria_label(SharedString::from(
                    announcement.unwrap_or_else(|| hint.clone()),
                ))
                .a11y_synthetic_children(|node| {
                    node.parent_node().set_live(accesskit::Live::Polite)
                })
                .absolute()
                .bottom_3()
                .right_3()
                .shadow_sm()
                .rounded_md()
                .bg(rgb(self.pal.panel))
                .border_1()
                .border_color(rgb(self.pal.line))
                .py_1()
                .px_2()
                .text_size(px(12.))
                .text_color(rgb(self.pal.highlight))
                .child(hint)
                .into_any_element(),
        )
    }

    pub(super) fn block_menu(
        &mut self,
        row: usize,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editing = self.menu == Some(Menu::Image(row));
        let p = self.pal;
        let width = (if editing { 338f32 } else { 224f32 }).min((self.width - 12.).max(96.));
        let margin = (self.width - self.content_width()) * 0.5;
        let left = if editing && let Some(shown) = self.displayed_picture_width(row) {
            margin + shown + 14.
        } else {
            margin
        }
        .clamp(4., (self.width - width - 4.).max(4.));
        let image = self.doc.body.get(row).is_some_and(|b| b["type"] == "image");
        let actions = BlockAction::list(image);
        let viewport = if self.windowed.list.is_some() {
            self.viewport
        } else {
            self.scroll.bounds()
        };
        let room = f32::from(viewport.size.height).max(130.);
        let estimate = if editing {
            236.
        } else {
            42. + actions.len() as f32 * 33.
        };
        let anchor = self.positions.get(&row).map_or(4., |bounds| {
            let start = f32::from(bounds.top() - viewport.top());
            let end = f32::from(bounds.bottom() - viewport.top());
            let beside_image = image && left > margin && editing;
            menu_anchor(start, end, room, estimate, beside_image)
        });
        let top = self.chrome.top() + if self.chrome.active() { 0. } else { 44. } + anchor;
        let title = if editing {
            crate::tr("Подпись и размер").to_string()
        } else {
            label(row, self.doc.body.len())
        };
        let mut panel = div()
            .id("block-actions")
            .opacity(self.feedback.menu_opacity)
            .when_some(self.menu_scroll.as_ref(), |d, scroll| {
                d.track_scroll(scroll)
            })
            .max_h(px((room - 8.).max(88.)))
            .overflow_y_scroll()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .flex()
            .flex_col()
            .p_1()
            .gap(px(2.))
            .bg(rgb(p.panel))
            .rounded_lg()
            .border_1()
            .border_color(rgb(p.line))
            .shadow_md()
            .occlude()
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_shrink_0()
                    .px_2()
                    .py_1()
                    .text_size(px(12.))
                    .text_color(rgb(p.muted))
                    .child(title),
            );
        if editing {
            for (i, f) in [
                self.query.as_ref().unwrap().clone(),
                self.replace.as_ref().unwrap().clone(),
            ]
            .into_iter()
            .enumerate()
            {
                f.update(cx, |v, cx| {
                    v.resize((width - 36.).max(48.), p.bg == crate::DARK.bg, cx)
                });
                let border = if i == 1 && self.grip.invalid {
                    p.danger()
                } else if f.read(cx).focus_handle(cx).is_focused(w) {
                    p.accent()
                } else {
                    p.line
                };
                panel = panel
                    .child(
                        div()
                            .flex_shrink_0()
                            .px_2()
                            .text_size(px(12.))
                            .child(crate::tr(if i == 0 {
                                "Подпись"
                            } else {
                                "Ширина, пиксели"
                            })),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .bg(rgb(p.bg))
                            .px_2()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(border))
                            .child(f),
                    );
            }
            if self.grip.invalid {
                panel = panel.child(
                    div()
                        .px_2()
                        .text_size(px(12.))
                        .text_color(rgb(p.danger()))
                        .child(crate::tr(
                            "Введите ширину от 1 до 16 384 или оставьте поле пустым",
                        )),
                );
            }
            panel = panel.child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .mt_1()
                    .justify_end()
                    .gap_1()
                    .child(
                        crate::accessible_button(
                            control("block-cancel", p, false),
                            "block-cancel",
                            crate::tr("Отмена"),
                        )
                        .child(crate::tr("Отмена"))
                        .on_click(cx.listener(|v, _, w, cx| v.resume(w, cx))),
                    )
                    .child(
                        crate::accessible_button(
                            crate::session_panel::filled_action("block-done", p),
                            "block-done",
                            crate::tr("Готово"),
                        )
                        .child(crate::tr("Готово"))
                        .on_click(cx.listener(move |v, _, w, cx| v.apply_picture(row, w, cx))),
                    ),
            );
        } else {
            for (i, &action) in actions.iter().enumerate() {
                let enabled = action.enabled(row, self.doc.body.len());
                let button = if enabled {
                    control(action.key(), p, i == self.choice).on_click(
                        cx.listener(move |v, _, w, cx| v.block_command(action, row, w, cx)),
                    )
                } else {
                    crate::session_panel::disabled_control(action.key(), p)
                };
                let button = button
                    .justify_start()
                    .flex_shrink_0()
                    .child(crate::tr(action.label()))
                    .role(accesskit::Role::MenuItem)
                    .accessibility_id(action.key())
                    .aria_selected(i == self.choice)
                    .aria_label(crate::tr(action.label()));
                #[cfg(feature = "screenshots")]
                let button = crate::library_checks::watch_filter(button.relative(), action.key());
                panel = panel.child(button);
            }
        }
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("close-block-menu")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _, w, cx| v.resume(w, cx)),
                    ),
            )
            .child(panel)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{BlockAction, Editor, menu_anchor, picture_edit, width_input};

    #[test]
    fn block_menu_clears_the_row_and_stays_inside_the_viewport() {
        assert_eq!(menu_anchor(24., 68., 540., 174., false), 70.);
        assert_eq!(menu_anchor(449., 500., 540., 174., false), 273.);
        assert_eq!(menu_anchor(80., 300., 540., 236., true), 80.);
        assert_eq!(menu_anchor(-640., 800., 540., 174., false), 4.);
        assert_eq!(menu_anchor(40., 72., 130., 174., false), 4.);
    }
    use serde_json::json;

    #[test]
    fn block_actions_follow_row_boundaries() {
        assert!(!BlockAction::Up.enabled(0, 3));
        assert!(BlockAction::Down.enabled(0, 3));
        assert!(BlockAction::Up.enabled(2, 3));
        assert!(!BlockAction::Down.enabled(2, 3));
        assert!(!BlockAction::Remove.enabled(3, 3));
        assert!(!BlockAction::list(false).contains(&BlockAction::Image));
        assert!(BlockAction::list(true).contains(&BlockAction::Image));
    }

    #[test]
    fn picture_width_validates_and_round_trips_go_image() {
        for s in ["-1", "0", "16.2", "0x80", "16385", "999999999999"] {
            assert!(width_input(s).is_err());
        }
        assert_eq!(width_input("  "), Ok(None));
        assert_eq!(width_input(" 16384 "), Ok(Some(16384)));
        let old =
            json!({"type":"image","src":"data:image/png;base64,abc","alt":"one.png","other":42});
        assert!(picture_edit(&old, "one.png", None).is_none());
        let next = picture_edit(&old, "Диаграмма", Some(160)).unwrap();
        assert_eq!(next["src"], old["src"]);
        assert_eq!(next["other"], 42);
        assert_eq!(next["alt"], "Диаграмма");
        assert_eq!(next["fileName"], "one.png");
        assert_eq!(Editor::picture_width(&next), Some(160));
        let auto = picture_edit(&next, "", None).unwrap();
        assert_eq!(auto["alt"], "");
        assert_eq!(auto["fileName"], "one.png");
        assert!(auto.get("displayWidth").is_none());
        assert!(picture_edit(&json!({"type":"drawing"}), "", Some(36)).is_none());
    }
}
