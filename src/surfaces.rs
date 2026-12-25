//! Shared frame styles for raised UI. Keep dimensions, events and
//! accessibility on the caller, so choosing a surface cannot move controls.
use crate::Palette;
use gpui::{prelude::*, *};

fn raised(pal: Palette, radius: f32) -> Div {
    div()
        .rounded(px(radius))
        .border_1()
        .border_color(rgb(pal.divider()))
        .bg(rgb(pal.panel))
}

pub(crate) fn toolbar(pal: Palette) -> Div {
    raised(pal, 11.).shadow_sm()
}

pub(crate) fn popup(pal: Palette) -> Div {
    raised(pal, 14.).shadow_lg()
}
