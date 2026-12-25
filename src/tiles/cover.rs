use super::*;
use crate::map_motion::Motion;

#[derive(IntoElement)]
pub(super) struct Preview {
    pub index: usize,
    pub active: bool,
    pub hovered: bool,
    pub ready: bool,
    pub tint: u32,
    pub symbol: AnyElement,
    pub pal: Palette,
}

impl RenderOnce for Preview {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let i = self.index;
        let hover = self.hovered && !w.last_input_was_touch() && !cx.has_active_drag();
        let t = Motion::Cover.sample(("cover-motion", i), if hover { 1. } else { 0. }, w, cx);
        let pal = self.pal;
        let border = if self.active {
            rgb(pal.outline[1])
        } else {
            rgb(pal.line).blend(rgb(self.tint).opacity(0.78 * t))
        };
        let shadow = BoxShadow {
            color: rgba(0x00000011).opacity(t).into(),
            offset: point(px(0.), px(3. * t)),
            blur_radius: px(10. * t),
            spread_radius: px(0.),
            inset: false,
        };
        #[cfg(feature = "screenshots")]
        let alpha = shadow.color.a;
        // Reserve the entire cover and caption before the decoder starts.
        // Only the image moves, leaving the hit target and caption stationary.
        let cover = div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(2. - 2. * t))
            .bottom(px(2. * t))
            .rounded_lg()
            .overflow_hidden()
            .border_1()
            .border_color(border)
            .bg(rgb(if self.ready { pal.bg } else { pal.panel }))
            .when(t > 0., |d| d.shadow(vec![shadow]))
            .flex()
            .items_center()
            .justify_center()
            .child(self.symbol);
        #[cfg(feature = "screenshots")]
        let cover = cover.when(tracking(), |d| {
            TRACE.with(|trace| {
                trace
                    .borrow_mut()
                    .as_mut()
                    .unwrap()
                    .visible
                    .insert(i, (self.ready, border, alpha));
            });
            crate::library_checks::watch_filter(d, format!("tile-cover-{i}"))
        });
        div().relative().flex_1().min_h_0().w_full().child(cover)
    }
}

#[cfg(feature = "screenshots")]
#[derive(Default)]
pub(crate) struct Trace {
    pub decodes: Vec<usize>,
    pub visible: HashMap<usize, (bool, Rgba, f32)>,
}

#[cfg(feature = "screenshots")]
thread_local! {
    pub(crate) static TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

#[cfg(feature = "screenshots")]
pub(super) fn tracking() -> bool {
    TRACE.with(|trace| trace.borrow().is_some())
}
