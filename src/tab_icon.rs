//! Map and note-tab art shared with Videron's Go frontend. GPUI caches alpha
//! masks so theme and tint changes reuse the same drawing.
use gpui::{AnyElement, prelude::*, px, rgb, svg};
use serde::Deserialize;
use std::{collections::HashMap, sync::OnceLock};

#[derive(Deserialize)]
struct Catalog<'a> {
    #[serde(borrow)]
    symbols: HashMap<&'a str, &'a str>,
}

fn catalog() -> &'static Catalog<'static> {
    static ICONS: OnceLock<Catalog<'static>> = OnceLock::new();
    ICONS.get_or_init(|| {
        // The bundled resource also carries the original license notices.
        serde_json::from_str(include_str!("../assets/tab-icons.json"))
            .expect("bundled tab icon catalog")
    })
}

/// Only accept IDs in the bundled artwork. Never load a URL or render
/// markup provided by a note as SVG.
pub(super) fn sticker(id: &str) -> Option<&'static str> {
    if !id.starts_with("lucide/") && !id.starts_with("phosphor/") {
        return None;
    }
    catalog().symbols.get(id).copied()
}

fn art(kind: &str, icon: Option<&str>) -> &'static str {
    let fallback = match kind {
        "canvas" | "quick" | "data" => kind,
        _ => "text",
    };
    icon.and_then(sticker)
        .unwrap_or_else(|| catalog().symbols[fallback])
}

pub(super) fn note_with_icon(kind: &str, icon: Option<&str>, tint: u32) -> AnyElement {
    sized_note(kind, icon, tint, 14.)
}

pub(super) fn sized_note(kind: &str, icon: Option<&str>, tint: u32, size: f32) -> AnyElement {
    drawing(art(kind, icon), tint, size)
}

pub(super) fn icon(id: &str, tint: u32, size: f32) -> AnyElement {
    drawing(art("text", Some(id)), tint, size)
}

// The same little rotated status pin as map-note-paint.js. A static mask
// avoids rebuilding a path for every occupied grid seat at every zoom.
pub(super) const PIN_SVG: &str =
    "<svg xmlns='http://www.w3.org/2000/svg' viewBox='-6.4 -6.4 12.8 12.8'>
    <path transform='rotate(34.2)' stroke='black' fill='none' stroke-linejoin='round'
    stroke-width='1.35' d='M-2.5 -4H2.5L1.7 -1.1 3 1.4H-3L-1.7 -1.1Z M0 1.4V4.7'/></svg>";

pub(super) fn pin(tint: u32) -> AnyElement {
    drawing(PIN_SVG, tint, 14.)
}

fn drawing(source: &str, tint: u32, size: f32) -> AnyElement {
    svg()
        .data(source.as_bytes())
        .size(px(size))
        .flex_shrink_0()
        .text_color(rgb(tint))
        .into_any_element()
}

// Match the sRGB mix in frontend/note-tabs.css, including the stronger
// foreground contribution on light backgrounds for pastel icons.
pub(super) fn blend(color: u32, ink: u32, light: bool) -> u32 {
    let weight = if light { 47 } else { 68 };
    let channel = |shift: u32| {
        let a = (color >> shift) & 255;
        let b = (ink >> shift) & 255;
        (a * weight + b * (100 - weight) + 50) / 100
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_symbols_include_both_families_and_the_original_type_icons() {
        let all = &catalog().symbols;
        for prefix in ["lucide/", "phosphor/"] {
            assert_eq!(all.keys().filter(|k| k.starts_with(prefix)).count(), 144);
        }
        for id in videron_map::Appearance::icons() {
            assert!(sticker(id).is_some(), "{id}");
        }
        assert!(art("text", Some("lucide/flag")).contains("stroke-width='2'"));
        assert!(art("text", Some("phosphor/robot")).contains("opacity='0.2'"));
        for kind in ["text", "canvas", "quick", "data"] {
            assert_eq!(art(kind, None), all[kind]);
            assert_eq!(art(kind, Some("lucide/not-in-catalog")), all[kind]);
            assert_eq!(art(kind, Some("<svg/>")), all[kind]);
        }
        assert_eq!(art("phosphor/robot", None), all["text"]);
    }

    #[test]
    fn every_tab_symbol_draws_visible_pixels_at_actual_size() {
        let renderer = gpui::SvgRenderer::new(std::sync::Arc::new(()));
        let side = gpui::DevicePixels(14);
        let size = gpui::SvgSize::Size(gpui::size(side, side));
        for (key, svg) in &catalog().symbols {
            let tree = renderer.parse_svg(svg.as_bytes()).unwrap();
            let image = renderer.render_parsed(&tree, size).unwrap();
            let pixels = image.as_bytes(0).unwrap();
            assert!(pixels.chunks_exact(4).any(|p| p[3] > 64), "{key}");
        }
    }

    #[test]
    fn tint_mixes_rgb_channels_separately_for_both_themes() {
        assert_eq!(blend(0xff00ff, 0x00ff00, false), 0xad52ad);
        assert_eq!(blend(0xff00ff, 0x00ff00, true), 0x788778);
    }
}
