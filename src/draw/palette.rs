//! Shared colours for the desktop shell, map and editors. The dark shell
//! stays neutral so note colours and the warm search ring stand out.
#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: u32,
    pub panel: u32,
    pub line: u32,
    pub text: u32,
    pub muted: u32,
    pub highlight: u32,
    pub search: u32,
    pub active: u32,
    pub(crate) grid: u32,
    pub(super) edge: [u32; 2],
    pub outline: [u32; 4],
    pub(super) body: [u32; 4],
}
pub const DARK: Palette = Palette {
    bg: 0x171717,
    panel: 0x222222,
    line: 0x353535,
    text: 0xededed,
    muted: 0xa6a6a6,
    highlight: 0xffffff,
    search: 0xf1bc64,
    active: 0x303030,
    grid: 0x2d2d2d,
    edge: [0x404040, 0x636363],
    outline: [0xc0adf2, 0x93b8eb, 0x91cfbd, 0xefbc94],
    body: [0x3b344c, 0x2d3b51, 0x263e39, 0x49382d],
};
pub const LIGHT: Palette = Palette {
    bg: 0xfafbfd,
    panel: 0xffffff,
    line: 0xd6dce5,
    text: 0x202634,
    muted: 0x556174,
    highlight: 0x141c2b,
    search: 0x9b5900,
    active: 0xe6ebf2,
    grid: 0xe0e5ef,
    edge: [0xcfd4df, 0xb6c1d3],
    outline: [0x7358aa, 0x3665a7, 0x247762, 0xa35d2c],
    body: [0xe6ddfa, 0xdae9fe, 0xd4eee6, 0xffe6d3],
};

impl Palette {
    /// Default swatches shared by navigation and task sources.
    pub(crate) fn note_color(self, kind: &str) -> u32 {
        match kind {
            "canvas" => self.outline[0],
            "data" => self.outline[2],
            "quick" => self.outline[3],
            _ if self.bg == DARK.bg => self.muted,
            _ => self.outline[1],
        }
    }

    /// Navigation is one continuous surface, slightly raised above the map.
    pub(crate) fn navigation(self) -> u32 {
        if self.bg == DARK.bg {
            0x1a1a1a
        } else {
            0xf1f4f9
        }
    }

    /// Keep a stronger outline for editable fields, focus, tables and selection.
    pub(crate) fn divider(self) -> u32 {
        if self.bg == DARK.bg {
            0x2d2d2d
        } else {
            0xe4e8f0
        }
    }

    pub(crate) fn inset(self) -> u32 {
        if self.bg == DARK.bg {
            0x282828
        } else {
            0xe9edf5
        }
    }

    pub(crate) fn accent(self) -> u32 {
        if self.bg == DARK.bg {
            self.text
        } else {
            0x2f56ae
        }
    }

    // A passing pointer must not look like a press or a persistent selection.
    pub(crate) fn hover(self) -> u32 {
        if self.bg == DARK.bg {
            0x2d2d2d
        } else {
            0xe9eff7
        }
    }

    pub(crate) fn selection(self) -> u32 {
        if self.bg == DARK.bg {
            0x3b3b3b
        } else {
            0xe1ebff
        }
    }

    pub(crate) fn danger(self) -> u32 {
        if self.bg == DARK.bg {
            0xff938c
        } else {
            0xb42936
        }
    }

    pub(super) fn related(self) -> u32 {
        if self.bg == DARK.bg {
            0x939393
        } else {
            0x738cb3
        }
    }
}

#[cfg(any(test, feature = "screenshots"))]
impl Palette {
    fn luminance(c: u32) -> f32 {
        let channel = |shift: u32| {
            let v = ((c >> shift) & 255) as f32 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    pub(crate) fn contrast_ratio(a: u32, b: u32) -> f32 {
        let a = Self::luminance(a);
        let b = Self::luminance(b);
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_surfaces_stay_neutral_without_losing_hierarchy() {
        let p = DARK;
        let surfaces = [
            p.bg,
            p.navigation(),
            p.panel,
            p.inset(),
            p.active,
            p.selection(),
        ];
        assert!(surfaces.windows(2).all(|pair| pair[0] < pair[1]));
        for rgb in surfaces.into_iter().chain([
            p.text,
            p.muted,
            p.accent(),
            p.line,
            p.divider(),
            p.grid,
            p.note_color("text"),
            p.edge[0],
            p.edge[1],
        ]) {
            assert_eq!(
                rgb,
                (rgb & 255) * 0x010101,
                "tinted dark theme colour #{rgb:06x}"
            );
        }
    }

    #[test]
    fn navigation_labels_keep_their_contrast_in_both_themes() {
        for p in [LIGHT, DARK] {
            for surface in [p.bg, p.navigation(), p.panel, p.inset()] {
                for foreground in [p.text, p.muted, p.accent()] {
                    assert!(
                        Palette::contrast_ratio(surface, foreground) >= 4.5,
                        "low contrast: {foreground:06x} on {surface:06x}"
                    );
                }
            }
        }
    }

    #[test]
    fn hover_stays_quieter_than_press_and_selection() {
        for p in [LIGHT, DARK] {
            for surface in [p.bg, p.navigation(), p.panel] {
                let hover = Palette::contrast_ratio(surface, p.hover());
                assert!(hover > 1.);
                assert!(hover < Palette::contrast_ratio(surface, p.active));
                assert!(hover < Palette::contrast_ratio(surface, p.selection()));
            }
            for fill in [p.hover(), p.active, p.selection(), p.line] {
                assert!(Palette::contrast_ratio(fill, p.muted) >= 4.5);
            }
        }
    }

    #[test]
    fn selection_is_readable_on_both_surfaces() {
        for p in [LIGHT, DARK] {
            for bg in [p.selection(), p.panel, p.bg] {
                assert!(Palette::contrast_ratio(bg, p.accent()) >= 4.5);
            }
        }
    }
}
