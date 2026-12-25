//! Desktop UI fonts are process-local. Do not require a network connection
//! or install files in the OS. Canvas labels and rich text use their own faces.
use gpui::App;
use std::{borrow::Cow, sync::OnceLock};

static FAMILY: OnceLock<&'static str> = OnceLock::new();

pub(super) fn ui_font() -> &'static str {
    FAMILY.get().copied().unwrap_or(super::FONT)
}

pub(super) fn install(cx: &App) {
    FAMILY.get_or_init(|| {
        let faces: &[&'static [u8]] = &[
            include_bytes!("../assets/inter/Inter-Regular.ttf"),
            include_bytes!("../assets/inter/Inter-Medium.ttf"),
            include_bytes!("../assets/inter/Inter-SemiBold.ttf"),
            include_bytes!("../assets/inter/Inter-Bold.ttf"),
        ];
        let fonts = faces.iter().copied().map(Cow::Borrowed).collect();
        if cx.text_system().add_fonts(fonts).is_ok() {
            "Inter"
        } else {
            eprintln!("Inter unavailable. Using the system font.");
            super::FONT
        }
    });
}
