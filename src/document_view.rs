//! Read-only GPUI preview. Decode off the UI thread, retain pixels for the
//! open note only, and use the exact source bytes for explicit exports.
use super::*;
use image::{ImageFormat, ImageReader};
use std::{
    collections::HashMap,
    io::{Cursor, Write},
    path::Path,
    sync::Arc,
};
use videron_map::legacy_content::{Attachment, Block, Document, Source};

#[derive(Default)]
pub(super) struct Reader {
    pub sources: HashMap<String, Source>,
    id: Option<String>,
    generation: u64,
    pub current: Option<Rc<Page>>,
    pub large: bool,
    pub actual: bool,
}
pub(super) struct Page {
    pub document: Document,
    pub images: Arc<Vec<Option<Arc<RenderImage>>>>,
}

pub(crate) fn decode(data: &[u8], left: &mut u64) -> Option<Arc<RenderImage>> {
    let format = image::guess_format(data).ok()?;
    if !matches!(
        format,
        ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::Gif
            | ImageFormat::WebP
            | ImageFormat::Bmp
    ) {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(128 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    reader.limits(limits);
    use image::ImageDecoder;
    let decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0
        || pixels > 24_000_000
        || pixels > *left
        || decoder.total_bytes() > 128 * 1024 * 1024
    {
        return None;
    }
    *left -= pixels;
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    if width > 2048 || height > 2048 {
        image = image.thumbnail(2048, 2048)
    }
    let mut pixels = image.into_rgba8();
    for pix in pixels.pixels_mut() {
        pix.0.swap(0, 2)
    }
    Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

impl Page {
    pub fn prepare(src: &Source) -> Self {
        let document = src.open();
        let mut left = 32_000_000;
        let images = document
            .files
            .iter()
            .map(|f| {
                if f.image {
                    decode(&f.data, &mut left)
                } else {
                    None
                }
            })
            .collect();
        Self {
            document,
            images: Arc::new(images),
        }
    }
}

pub(crate) fn save_new(path: &Path, data: &[u8]) -> Result<(), &'static str> {
    use std::{fs::OpenOptions, io::ErrorKind};
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|e| {
        if e.kind() == ErrorKind::AlreadyExists {
            "Файл уже есть. Выберите другое имя"
        } else {
            "Не удалось создать файл"
        }
    })?;
    file.write_all(data)
        .and_then(|_| file.sync_all())
        .map_err(|_| "Не удалось полностью записать вложение")
}

impl Reader {
    pub fn reset_for_document(&mut self, sources: HashMap<String, Source>) {
        *self = Self {
            generation: self.generation + 1,
            sources,
            ..Self::default()
        };
    }
    pub fn release(&mut self, cx: &mut App) {
        if let Some(page) = self.current.take() {
            for img in page.images.iter().flatten() {
                crate::rotation::release(img, cx);
                cx.drop_image(img.clone(), None)
            }
        }
    }
    pub fn active(&self) -> bool {
        self.id.is_some()
    }
}

impl MapView {
    // All navigation paths (links, map, tree, back) converge here. A late
    // worker must never paint the previous document into a new selection.
    pub(super) fn sync_reader(&mut self, cx: &mut Context<Self>) {
        let key = self
            .preview
            .and_then(|i| self.scene().nodes.get(i))
            .map(|n| &n.id)
            .filter(|id| self.reader.sources.contains_key(*id));
        if self.reader.id.as_ref() == key {
            return;
        }
        let key = key.cloned();
        self.reader.release(cx);
        self.reader.id = key.clone();
        self.reader.generation += 1;
        self.reader.actual = false;
        if key.is_none() {
            self.reader.large = false;
            return;
        }
        let generation = self.reader.generation;
        let src = self.reader.sources[&key.unwrap()].clone();
        let job = cx.background_spawn(async move { Page::prepare(&src) });
        cx.spawn(async move |view, cx| {
            let page = job.await;
            let _ = view.update(cx, |v, cx| {
                if v.reader.generation == generation {
                    v.reader.current = Some(Rc::new(page));
                    cx.notify()
                }
            });
        })
        .detach();
    }

    pub(super) fn export_file(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(file) = self
            .reader
            .current
            .as_ref()
            .and_then(|p| p.document.files.get(index))
        else {
            return;
        };
        let ticket = session::epoch(cx);
        let generation = self.reader.generation;
        let dir = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .unwrap_or_default();
        let prompt = cx.prompt_for_new_path(Path::new(&dir), Some(&file.name));
        cx.spawn(async move |view, cx| {
            let msg = match prompt.await {
                Ok(Ok(Some(path))) => {
                    let Ok(Some(data)) = view.update(cx, |v, cx| {
                        if !session::valid(ticket, cx) || v.reader.generation != generation {
                            return None;
                        }
                        Some(
                            v.reader
                                .current
                                .as_ref()?
                                .document
                                .files
                                .get(index)?
                                .data
                                .clone(),
                        )
                    }) else {
                        return;
                    };
                    cx.background_spawn(async move { save_new(&path, &data) })
                        .await
                        .err()
                        .unwrap_or("Вложение сохранено")
                }
                Ok(Ok(None)) => return,
                _ => "Не удалось выбрать место для файла",
            };
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx) || v.reader.generation != generation {
                    return;
                }
                v.notice = Some(msg);
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn read_blocks(
        &self,
        width: f32,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(page) = self.reader.current.as_ref() else {
            return div()
                .py_4()
                .text_color(rgb(pal.muted))
                .child(crate::tr("Открываю содержимое…"))
                .into_any_element();
        };
        let mut col = div().flex().flex_col().gap_3().w_full();
        let task = self.tasks.canvas.as_ref().filter(|_| self.from_tasks());
        if task.is_some() {
            col = col.child(
                div().flex().items_center().justify_end().child(
                    crate::session_panel::control("canvas-task-reset", pal, false)
                        .child(crate::tr("Весь холст"))
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.tasks.canvas = None;
                            view.reader.actual = false;
                            cx.notify();
                        })),
                ),
            );
        }
        let mut shown = vec![false; page.document.files.len()];
        for (i, b) in page.document.blocks.iter().enumerate() {
            let row = match b {
                Block::Text { kind, text } => div()
                    .text_size(px(15.))
                    .line_height(px(22.))
                    .when(kind == "heading" || kind == "subheading", |d| {
                        d.font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(if kind == "heading" { 20. } else { 17. }))
                            .line_height(px(26.))
                    })
                    .when(kind == "code", |d| {
                        d.font_family(if cfg!(windows) {
                            "Consolas"
                        } else {
                            "monospace"
                        })
                        .text_size(px(13.))
                        .p_2()
                        .rounded_md()
                        .bg(rgb(pal.bg))
                    })
                    .when(kind == "quote", |d| {
                        d.pl_3()
                            .border_l_2()
                            .border_color(rgb(pal.highlight))
                            .text_color(rgb(pal.muted))
                    })
                    .child(text.clone()),
                Block::Divider => div().h(px(1.)).bg(rgb(pal.line)),
                Block::File(index) => {
                    shown[*index] = true;
                    attachment(*index, &page.document.files[*index], pal, cx)
                }
                Block::Image(index) => {
                    shown[*index] = true;
                    let file = &page.document.files[*index];
                    if let Some(image) = &page.images[*index] {
                        let s = image.size(0);
                        let ratio = (width / s.width.0 as f32)
                            .min(1.)
                            .min(480. / s.height.0 as f32);
                        div()
                            .relative()
                            .group("photo")
                            .flex()
                            .justify_center()
                            .child(
                                img(image.clone())
                                    .rounded_md()
                                    .w(px(s.width.0 as f32 * ratio))
                                    .h(px(s.height.0 as f32 * ratio)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .bottom_1()
                                    .right_1()
                                    .invisible()
                                    .group_hover("photo", |d| d.visible())
                                    .rounded_md()
                                    .shadow_sm()
                                    .bg(rgb(pal.panel))
                                    .id(("save-image-block", i))
                                    .child(button(
                                        "save-image",
                                        "Сохранить…",
                                        Action::Export(*index),
                                        false,
                                        pal,
                                        cx,
                                    )),
                            )
                    } else {
                        div()
                            .child(warning("Изображение не удалось показать", pal))
                            .child(attachment(*index, file, pal, cx))
                    }
                }
                Block::Drawing(d) => crate::document_paint::drawing(
                    d.clone(),
                    page.images.clone(),
                    i,
                    width,
                    self.reader.actual,
                    task.cloned(),
                    pal,
                ),
                Block::Warning(msg) => warning(msg, pal),
            };
            col = col.child(row.flex_shrink_0());
        }
        for (index, f) in page.document.files.iter().enumerate() {
            if !shown[index] {
                col = col.child(attachment(index, f, pal, cx))
            }
        }
        if page.document.clipped {
            col = col.child(warning("Показана часть большой заметки", pal))
        }
        col.into_any_element()
    }
}
fn warning(msg: &'static str, pal: Palette) -> Div {
    div()
        .text_color(rgb(pal.muted))
        .py_2()
        .child(crate::tr(msg))
}
fn attachment(i: usize, file: &Attachment, pal: Palette, cx: &mut Context<MapView>) -> Div {
    let len = file.data.len();
    let units = if len < 1024 {
        crate::tr_format("{len} Б", &[("len", &len.to_string())])
    } else {
        crate::tr_format(
            "{size} КиБ",
            &[("size", &format!("{:.1}", len as f32 / 1024.))],
        )
    };
    div()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_1()
        .border_1()
        .border_color(rgb(pal.line))
        .rounded_md()
        .bg(rgb(pal.bg))
        .child(
            div()
                .truncate()
                .min_w_0()
                .flex_1()
                .text_size(px(13.))
                .child(file.name.clone()),
        )
        .child(div().text_color(rgb(pal.muted)).child(units))
        .child(div().id(("export-file", i)).child(button(
            "save",
            "Сохранить…",
            Action::Export(i),
            false,
            pal,
            cx,
        )))
}
#[cfg(test)]
mod tests {
    use super::{Cursor, ImageFormat, Path, decode, save_new, workspace_file};
    use image::{DynamicImage, RgbaImage};

    #[test]
    fn raster_decoding_obeys_pixel_budget_and_converts_to_bgra() {
        let mut bytes = Cursor::new(Vec::new());
        let img =
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(8, 4, image::Rgba([9, 100, 200, 255])));
        for format in [
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::Gif,
            ImageFormat::WebP,
            ImageFormat::Bmp,
        ] {
            bytes.set_position(0);
            bytes.get_mut().clear();
            if format == ImageFormat::Jpeg {
                DynamicImage::ImageRgb8(img.to_rgb8())
                    .write_to(&mut bytes, format)
                    .unwrap();
            } else {
                img.write_to(&mut bytes, format).unwrap();
            }
            let mut left = 32;
            let render = decode(bytes.get_ref(), &mut left).unwrap();
            assert_eq!(left, 0);
            assert_eq!(render.size(0).width.0, 8);
            if format != ImageFormat::Jpeg {
                assert_eq!(&render.as_bytes(0).unwrap()[..4], &[200, 100, 9, 255])
            }
            assert!(decode(bytes.get_ref(), &mut left).is_none());
        }
        let mut left = 32;
        assert!(decode(b"not an image", &mut left).is_none());
        assert_eq!(left, 32);
    }

    #[test]
    fn save_uses_exact_attachment_bytes_and_never_replaces_a_file() {
        let opened = workspace_file::load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/journal/Videron.space"),
        )
        .unwrap();
        let doc = opened.file.documents["log"].open();
        let out = std::env::temp_dir().join(format!(
            "videron-attachment-{}-{}.tmp",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        for file in doc.files {
            save_new(&out, &file.data).unwrap();
            assert!(save_new(&out, b"different bytes").is_err());
            assert_eq!(std::fs::read(&out).unwrap(), &*file.data);
            std::fs::remove_file(&out).unwrap();
        }
    }
}
