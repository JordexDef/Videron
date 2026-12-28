//! Non-destructive colour sampling. Neither moving the pointer nor editing
//! a code changes the underlying ink until a single explicit commit.
use super::*;
use crate::ink_text::CaptionInput;
use videron_map::{
    ink::{Ink, InkColor},
    ink_color::{Hsv, parse_hex},
};

const FIELD: f32 = 210.;
const H: f32 = 132.;
const HUE: f32 = 234.;
const WIDTH: f32 = 264.;
const HEIGHT: f32 = 200.;

#[derive(Clone, Copy, PartialEq)]
enum Surface {
    Field,
    Hue,
}
impl Surface {
    fn hit(at: Pos) -> Option<Self> {
        if !(12. ..=12. + H).contains(&at.y) {
            return None;
        }
        if (12. ..=12. + FIELD).contains(&at.x) {
            Some(Self::Field)
        } else if (HUE..=HUE + 18.).contains(&at.x) {
            Some(Self::Hue)
        } else {
            None
        }
    }
}
pub(super) struct ColorEdit {
    pub input: Entity<CaptionInput>,
    _subscription: Subscription,
    page: usize,
    originals: Vec<Ink>,
    note: bool,
    pub hsv: Hsv,
    text: String,
    candidate: Option<u32>,
    drag: Option<Surface>,
}
impl ColorEdit {
    fn current(&self, v: &MapView) -> bool {
        let map = &v.maps[v.idx];
        !self.note
            && self.page == v.idx
            && self.originals.len() == map.selected_ink.len()
            && self
                .originals
                .iter()
                .eq(map.ink.iter().filter(|o| map.selected_ink.contains(&o.id)))
    }
    pub fn preview(&self, v: &MapView) -> Option<InkColor> {
        self.candidate
            .filter(|_| self.current(v))
            .map(InkColor::Rgb)
    }
    pub(super) fn note_color(&self) -> Option<u32> {
        self.candidate.filter(|_| self.note)
    }
    fn show(&mut self, w: &mut Window, cx: &mut Context<MapView>) {
        let rgb = self.hsv.rgb();
        let code = format!("#{rgb:06X}");
        if self.text != code {
            self.input
                .update(cx, |field, cx| field.set_display_value(&code, w, cx));
            self.text = code;
        }
        self.candidate = Some(rgb);
        cx.notify();
    }
    fn sample(&mut self, surface: Surface, at: Pos, w: &mut Window, cx: &mut Context<MapView>) {
        let y = ((at.y - 12.) / H).clamp(0., 1.);
        match surface {
            Surface::Field => {
                self.hsv.s = ((at.x - 12.) / FIELD).clamp(0., 1.);
                self.hsv.v = 1. - y;
            }
            Surface::Hue => self.hsv.h = y,
        }
        self.show(w, cx);
    }
}
impl MapView {
    pub(super) fn open_color(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let dark = self.dark(w);
        let start = if dark { DARK } else { LIGHT }.ink(self.selection_style().color);
        self.open_sampler(start, false, w, cx);
    }

    pub(super) fn open_sampler(
        &mut self,
        start: u32,
        note: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dark = self.dark(w);
        let text = format!("#{start:06X}");
        let input = cx.new(|cx| {
            let mut field = CaptionInput::single_line(text.clone(), cx).compact(88.);
            field.dark = dark;
            field
        });
        let subscription = cx.observe(&input, |_, _, cx| cx.notify());
        w.prevent_default();
        input.read(cx).focus_handle(cx).focus(w, cx);
        let map = &self.maps[self.idx];
        self.color_edit = Some(ColorEdit {
            input,
            _subscription: subscription,
            page: self.idx,
            note,
            originals: map
                .ink
                .iter()
                .filter(|o| !note && map.selected_ink.contains(&o.id))
                .cloned()
                .collect(),
            hsv: Hsv::from_rgb(start),
            text,
            candidate: Some(start),
            drag: None,
        });
    }
    pub(super) fn sync_color(&mut self, cx: &App) {
        if let Some(edit) = &mut self.color_edit {
            let value = edit.input.read(cx).value();
            if value != edit.text {
                edit.text = value;
                edit.candidate = parse_hex(&edit.text);
                if let Some(rgb) = edit.candidate {
                    edit.hsv = Hsv::from_rgb(rgb);
                }
            }
        }
    }
    fn finish_color(&mut self, save: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.sync_color(cx);
        let Some(edit) = &self.color_edit else {
            return;
        };
        let candidate = edit.candidate;
        if save && candidate.is_none() {
            edit.input.read(cx).focus_handle(cx).focus(w, cx);
            cx.notify();
            return;
        }
        let note = edit.note;
        let current = edit.current(self);
        self.color_edit = None;
        self.focus.focus(w, cx);
        if note {
            if save && let Some(dialog) = &mut self.note_style {
                dialog.style.color = candidate;
            }
        } else if save && !current {
            self.notice = Some("Рисунок изменился. Выберите цвет заново");
        } else if save && let Some(rgb) = candidate {
            self.act(Action::Ink(InkAction::Color(InkColor::Rgb(rgb))), w, cx);
        }
        cx.notify();
    }
    pub(super) fn color_origin(&self, w: &Window) -> Pos {
        if self.note_style.is_some() {
            let size = viewport(w);
            let (left, width) = self.style_panel_layout(w);
            return p(
                left + (width - WIDTH) * 0.5,
                (size.y * 0.5 - 8.).min(size.y - HEIGHT - 8.).max(8.),
            );
        }
        let view = self.extent(w);
        let mid = self.center(w);
        let bottom = mid.y + view.y * 0.5 - if view.x < 880. { 98. } else { 66. };
        p(
            (mid.x - WIDTH * 0.5 + if view.x < 880. { -70. } else { 96. })
                .clamp(8., (viewport(w).x - WIDTH - 8.).max(8.)),
            (bottom - HEIGHT).max(8.),
        )
    }
    pub(super) fn color_motion(
        &mut self,
        e: &MouseMoveEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = pos(e.position) - self.color_origin(w);
        let edit = self.color_edit.as_mut().unwrap();
        if edit.drag.is_some() && e.pressed_button != Some(MouseButton::Left) {
            self.finish_color(false, w, cx);
        } else if let Some(s) = edit
            .drag
            .or_else(|| Surface::hit(at).filter(|_| e.pressed_button.is_none()))
        {
            edit.sample(s, at, w, cx);
        }
    }
    pub(super) fn release_color(&mut self, point: Pos, w: &mut Window, cx: &mut Context<Self>) {
        let at = point - self.color_origin(w);
        let edit = self.color_edit.as_mut().unwrap();
        if let Some(s) = edit.drag.take() {
            edit.sample(s, at, w, cx);
            if s == Surface::Field {
                self.finish_color(true, w, cx);
            }
        }
    }
    pub(super) fn color_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        self.sync_color(cx);
        let edit = self.color_edit.as_mut().unwrap();
        let field = edit.input.read(cx).focus_handle(cx);
        let step = if k.modifiers.shift { 0.1 } else { 0.01 };
        match k.key.as_str() {
            "escape" => self.finish_color(false, w, cx),
            "enter" => self.finish_color(true, w, cx),
            "space" if !field.is_focused(w) => self.finish_color(true, w, cx),
            "tab" => {
                if field.is_focused(w) {
                    self.focus.focus(w, cx);
                } else {
                    field.focus(w, cx);
                }
                cx.notify();
            }
            dir @ ("up" | "down" | "left" | "right") => {
                self.focus.focus(w, cx);
                let value = if matches!(dir, "left" | "right") {
                    &mut edit.hsv.s
                } else {
                    &mut edit.hsv.v
                };
                *value = (*value
                    + if matches!(dir, "left" | "down") {
                        -step
                    } else {
                        step
                    })
                .clamp(0., 1.);
                edit.show(w, cx);
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
    pub(super) fn color_panel(
        &self,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let edit = self.color_edit.as_ref().unwrap();
        let hsv = edit.hsv;
        let origin = self.color_origin(w);
        let pure = |h| rgb(Hsv { h, s: 1., v: 1. }.rgb());
        let dot = |x: f32, y: f32| {
            div()
                .absolute()
                .left(px(x - 6.))
                .top(px(y - 6.))
                .size(px(12.))
                .rounded_full()
                .border_2()
                .border_color(rgb(0xffffff))
                .shadow_md()
                .bg(rgb(hsv.rgb()))
        };
        let field = div()
            .absolute()
            .left(px(12.))
            .top(px(12.))
            .w(px(FIELD))
            .h(px(H))
            .cursor(CursorStyle::Crosshair)
            .rounded_md()
            .bg(linear_gradient(
                90.,
                linear_color_stop(rgb(0xffffff), 0.),
                linear_color_stop(pure(hsv.h), 1.),
            ))
            .child(div().absolute().inset_0().rounded_md().bg(linear_gradient(
                180.,
                linear_color_stop(rgba(0x00000000), 0.),
                linear_color_stop(rgb(0x000000), 1.),
            )))
            .child(dot(hsv.s * FIELD, (1. - hsv.v) * H));
        let hue = div()
            .absolute()
            .left(px(HUE))
            .top(px(12.))
            .w(px(18.))
            .h(px(H))
            .cursor(CursorStyle::Crosshair)
            .flex()
            .flex_col()
            .children((0..6).map(|i| {
                div()
                    .flex_1()
                    .when(i == 0, |d| d.rounded_t_md())
                    .when(i == 5, |d| d.rounded_b_md())
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(pure(i as f32 / 6.), 0.),
                        linear_color_stop(pure((i + 1) as f32 / 6.), 1.),
                    ))
            }))
            .child(
                div()
                    .absolute()
                    .left(px(-2.))
                    .top(px(hsv.h * H - 3.))
                    .w(px(22.))
                    .h(px(6.))
                    .rounded_sm()
                    .border_2()
                    .border_color(rgb(0xffffff))
                    .shadow_md(),
            );
        let valid = edit.candidate.is_some();
        let controls = div()
            .absolute()
            .left(px(12.))
            .right(px(12.))
            .bottom(px(11.))
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .size(px(23.))
                    .rounded_md()
                    .bg(rgb(hsv.rgb()))
                    .border_1()
                    .border_color(rgb(pal.line)),
            )
            .child(
                div()
                    .px_1()
                    .rounded_md()
                    .bg(rgb(pal.bg))
                    .border_1()
                    .border_color(rgb(if valid { pal.highlight } else { pal.outline[3] }))
                    .child(edit.input.clone()),
            )
            .child(
                div()
                    .id("color-save")
                    .flex()
                    .flex_1()
                    .h(px(30.))
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .bg(rgb(pal.active))
                    .text_color(rgb(pal.highlight))
                    .when(valid, |d| {
                        d.cursor_pointer()
                            .hover(move |d| d.bg(rgb(pal.highlight)).text_color(rgb(pal.panel)))
                            .on_click(cx.listener(|v, _, w, cx| v.finish_color(true, w, cx)))
                    })
                    .child(crate::tr(if valid {
                        "Применить"
                    } else {
                        "Нужно 6 цифр"
                    })),
            );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, w, cx| {
                if v.color_edit.is_some() {
                    v.color_motion(e, w, cx);
                }
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| v.finish_color(false, w, cx)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(origin.x))
                    .top(px(origin.y))
                    .w(px(WIDTH))
                    .h(px(HEIGHT))
                    .rounded_lg()
                    .shadow_lg()
                    .bg(rgb(pal.panel))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            let at = pos(e.position) - origin;
                            if let Some(s) = Surface::hit(at) {
                                v.focus.focus(w, cx);
                                let edit = v.color_edit.as_mut().unwrap();
                                edit.drag = Some(s);
                                edit.sample(s, at, w, cx);
                            }
                        }),
                    )
                    .child(field)
                    .child(hue)
                    .child(controls)
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded_lg()
                            .border_1()
                            .border_color(rgb(pal.line)),
                    ),
            )
            .into_any_element()
    }
}
