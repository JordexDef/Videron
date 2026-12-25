use super::*;
use std::sync::LazyLock;
use ttf_parser::{Face, GlyphId, OutlineBuilder};

// No font name, URL or file path is taken from the note. Cache the same
// system sans face across previews. Missing fonts only affect the PNG.
static FONT_BYTES: LazyLock<Option<Vec<u8>>> = LazyLock::new(|| {
    #[cfg(windows)]
    let paths = ["C:/Windows/Fonts/segoeui.ttf", "C:/Windows/Fonts/arial.ttf"];
    #[cfg(target_os = "macos")]
    let paths = [
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/Library/Fonts/Arial.ttf",
    ];
    #[cfg(not(any(windows, target_os = "macos")))]
    let paths = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
    ];
    paths.into_iter().find_map(|path| std::fs::read(path).ok())
});
static FONT: LazyLock<Option<Face<'static>>> =
    LazyLock::new(|| Face::parse(FONT_BYTES.as_deref()?, 0).ok());

struct Outline {
    x: f32,
    path: PathBuilder,
}
impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.x + x, y)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.x + x, y)
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.path.quad_to(self.x + a, b, self.x + x, y)
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.path
            .cubic_to(self.x + a, b, self.x + c, d, self.x + x, y)
    }
    fn close(&mut self) {
        self.path.close()
    }
}

impl Canvas<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn text(
        &mut self,
        label: &str,
        at: Pos,
        size: Pos,
        em: f32,
        ink: u32,
        align: &str,
        wrap: bool,
    ) {
        let em = em.min(size.y * 0.9).min(180.);
        if label.is_empty() || em < 2. || size.x < 1. || self.glyphs_left == 0 {
            return;
        }
        let Some(face) = FONT.as_ref() else { return };
        let scale = em / f32::from(face.units_per_em());
        let line_height = (em * 1.25).min(size.y);
        let limit = ((size.y / line_height).floor() as usize).clamp(1, 256);
        let label = &label[..label.floor_char_boundary(label.len().min(16384))];
        // Strip presentation markup added by the Markdown serializer. Keep
        // literal cell contents, task markers and code as plain text.
        static MARKUP: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(
                r##"<span style="color:[^"]{1,80}">|</span>|</?u>|\[([^\]\n]*)\]\(<[^>\n]*>\)"##,
            )
            .unwrap()
        });
        let content = if wrap {
            MARKUP.replace_all(label, "$1")
        } else {
            label.into()
        };
        let mut lines = Vec::new();
        for line in content.lines() {
            if (self.cancel)() || lines.len() == limit {
                break;
            }
            let mut glyphs = Vec::<(GlyphId, f32)>::new();
            let mut space = None;
            let mut width = 0.;
            for ch in line.chars() {
                if self.glyphs_left == 0 || glyphs.len() == 512 {
                    break;
                }
                self.glyphs_left -= 1;
                let id = face.glyph_index(ch).unwrap_or(GlyphId(0));
                let advance = f32::from(face.glyph_hor_advance(id).unwrap_or_default());
                if (width + advance) * scale > size.x {
                    if !wrap
                        || glyphs.is_empty()
                        || lines.len() + 1 == limit
                        || advance * scale > size.x
                    {
                        break;
                    }
                    // Wrap whole words where possible. Keep splitting long
                    // unbroken labels at glyph boundaries.
                    if let Some((i, before, after)) = space
                        .take()
                        .filter(|&(i, _, _)| i > 0 && !ch.is_whitespace())
                    {
                        let mut word = glyphs.split_off(i + 1);
                        glyphs.truncate(i);
                        lines.push((glyphs, before));
                        for (_, x) in &mut word {
                            *x -= after;
                        }
                        glyphs = word;
                        width -= after;
                    } else {
                        lines.push((glyphs, width));
                        glyphs = Vec::new();
                        width = 0.;
                    }
                    if ch.is_whitespace() {
                        continue;
                    }
                }
                if ch.is_whitespace() {
                    space = Some((glyphs.len(), width, width + advance));
                }
                glyphs.push((id, width));
                width += advance;
            }
            lines.push((glyphs, width));
        }
        let mut y = at.y
            + line_height * 0.5
            + (f32::from(face.ascender()) + f32::from(face.descender())) * scale * 0.5;
        if !wrap {
            y += (size.y - lines.len() as f32 * line_height) * 0.5
        }
        for (glyphs, width) in lines {
            if (self.cancel)() {
                break;
            }
            let gap = size.x - width * scale;
            let x = at.x
                + match align {
                    "center" => gap * 0.5,
                    "right" => gap,
                    _ => 0.,
                };
            let mut outline = Outline {
                x: 0.,
                path: PathBuilder::new(),
            };
            for (id, offset) in glyphs {
                outline.x = offset;
                face.outline_glyph(id, &mut outline);
            }
            if let Some(path) = outline.path.finish() {
                let ts = self.transform.pre_translate(x, y).pre_scale(scale, -scale);
                self.pixels
                    .fill_path(&path, &paint(ink), FillRule::Winding, ts, None);
            }
            y += line_height;
        }
    }
}
