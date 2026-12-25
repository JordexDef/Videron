use super::*;
use crate::map_motion::Motion;

pub(super) enum Kind {
    Menu,
    Insert { touch: bool },
}

#[derive(IntoElement)]
pub(super) struct Button {
    pub grid: u64,
    pub index: usize,
    pub kind: Kind,
    pub at: Pos,
    pub show: bool,
    pub over: bool,
    pub pal: Palette,
}

impl RenderOnce for Button {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let (role, target) = match self.kind {
            Kind::Menu => ("stage-edit", if self.show { 1. } else { 0. }),
            Kind::Insert { touch } => (
                "stage-plus",
                if touch || w.last_input_was_touch() {
                    0.76
                } else if self.show {
                    1.
                } else {
                    0.
                },
            ),
        };
        let (opacity, background) = w.with_id(("stage-track", self.grid as usize), |w| {
            let opacity = Motion::Stage.sample((role, self.index), target, w, cx);
            let background = if matches!(self.kind, Kind::Menu) {
                Motion::Stage.sample(
                    ("stage-menu-bg", self.index),
                    if self.over { 1. } else { 0. },
                    w,
                    cx,
                )
            } else {
                0.
            };
            (opacity, background)
        });
        #[cfg(feature = "screenshots")]
        OPACITY.with(|v| v.borrow_mut().insert((role, self.index), opacity));
        if opacity <= 0. {
            return Empty.into_any_element();
        }
        let pal = self.pal;
        let base = block(self.at, 20., 20.)
            .opacity(opacity)
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center();
        let button = match self.kind {
            Kind::Menu => base
                .rounded_md()
                .bg(rgb(pal.panel).opacity(background))
                .child("⋯"),
            Kind::Insert { .. } => base
                .rounded_full()
                .text_size(px(15.))
                .border_1()
                .border_color(rgb(if self.over { pal.highlight } else { pal.line }))
                .text_color(rgb(if self.over { pal.panel } else { pal.highlight }))
                .bg(rgb(if self.over { pal.highlight } else { pal.panel }))
                .child("+"),
        };
        #[cfg(feature = "screenshots")]
        let button = crate::library_checks::watch_filter(button, format!("{role}-{}", self.index));
        button.into_any_element()
    }
}

pub(super) fn dots(color: u32, _column: Option<usize>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            #[cfg(feature = "screenshots")]
            if _column == Some(0) {
                DOTS.with(|dots| dots.borrow_mut().clear());
            }
            for x in [4.5, 9.5] {
                for y in [2., 7., 12.] {
                    let center = bounds.origin + point(px(x), px(y));
                    let rect =
                        Bounds::new(center - point(px(1.25), px(1.25)), size(px(2.5), px(2.5)));
                    w.paint_quad(quad(
                        rect,
                        px(1.25),
                        rgb(color),
                        px(0.),
                        rgb(color),
                        BorderStyle::Solid,
                    ));
                    #[cfg(feature = "screenshots")]
                    if _column == Some(0) {
                        DOTS.with(|dots| dots.borrow_mut().push(center));
                    }
                }
            }
        },
    )
    .flex_shrink_0()
    .size(px(14.))
}

#[cfg(feature = "screenshots")]
thread_local! {
    pub(crate) static OPACITY: RefCell<HashMap<(&'static str, usize), f32>> = RefCell::default();
    pub(crate) static DOTS: RefCell<Vec<Point<Pixels>>> = const { RefCell::new(Vec::new()) };
}
