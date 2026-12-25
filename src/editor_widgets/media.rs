//! File dialogs and image decoding are asynchronous. Never open a path or URL
//! from the document. Imports capture only their name and bytes, like Go.
use super::*;
use crate::document_view::{Page, decode, save_new};
use base64::prelude::*;
use image::ImageFormat;
use std::{collections::BTreeMap, io::Read, path::Path, sync::Arc};
use videron_map::legacy_content::{Block, Document, Source};

mod canvas;

const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_PIXELS: u64 = 32_000_000;
const UNSUPPORTED: &str = "Выберите изображение PNG, JPEG, GIF, WebP или BMP";
const TOO_BIG: &str = "Один файл может занимать до 16 МиБ";
const BAD_FILE: &str = "Не удалось прочитать файл";

fn picture_name(block: &Value) -> SharedString {
    if let Some(alt) = block["alt"]
        .as_str()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        return alt.to_owned().into();
    }
    block["fileName"]
        .as_str()
        .and_then(|path| path.rsplit(['/', '\\']).next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| crate::tr("Изображение"), |s| s.to_owned().into())
}

fn picture_fit(desired: f32, native: f32, height: f32, container: f32) -> f32 {
    desired
        .min((container - 2.).max(1.))
        .min(native * (16_384. / height).max(1.))
}

#[derive(Default)]
pub(super) struct Media {
    rows: BTreeMap<usize, Entry>,
    registered: bool,
    actual: Option<usize>,
    working: bool,
}
struct Entry {
    raw: Arc<Value>,
    page: Option<Rc<Page>>,
    pixels: u64,
}

fn release(page: &Page, cx: &mut App) {
    for img in page.images.iter().flatten() {
        crate::rotation::release(img, cx);
        cx.drop_image(img.clone(), None);
    }
}
fn load(raw: &Value, budget: u64) -> (Page, u64) {
    let document = Source::from_note(json!({"body":[raw]}))
        .map(|source| source.open())
        .unwrap_or_default();
    let mut left = budget;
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
        .collect::<Vec<_>>();
    (
        Page {
            document,
            images: Arc::new(images),
        },
        budget - left,
    )
}
impl Editor {
    pub(crate) fn loading_before(&self, row: usize) -> bool {
        self.widgets
            .media
            .rows
            .range(..=row)
            .any(|(_, e)| e.page.is_none())
    }
}

impl Media {
    pub(super) fn clear(&mut self, cx: &mut App) {
        for page in self.rows.values().filter_map(|e| e.page.as_ref()) {
            release(page, cx);
        }
        self.rows.clear();
        self.actual = None;
    }
    pub(super) fn page(&self, row: usize) -> Option<&Page> {
        self.rows.get(&row)?.page.as_deref()
    }
    fn refresh(&mut self, body: &[Value], cx: &mut App) {
        self.rows.retain(|i, entry| {
            let raw = body.get(*i);
            if raw == Some(entry.raw.as_ref()) {
                return true;
            }
            // The frame is note layout, not drawing content. Keep the existing
            // projection and decoded bitmaps while resizing, even during a load.
            if let Some(block) = raw
                && block["type"] == "drawing"
                && let (Some(a), Some(b)) = (block.as_object(), entry.raw.as_object())
                && a.iter()
                    .filter(|(k, _)| *k != "frame")
                    .eq(b.iter().filter(|(k, _)| *k != "frame"))
            {
                return true;
            }
            if let Some(page) = &entry.page {
                // A caption or display-size change does not invalidate decoded pixels.
                if let Some(b) = raw
                    && b["type"] == "image"
                    && entry.raw["type"] == "image"
                    && b["src"] == entry.raw["src"]
                    && b.get("fileName").unwrap_or(&b["alt"])
                        == entry.raw.get("fileName").unwrap_or(&entry.raw["alt"])
                {
                    entry.raw = Arc::new(b.clone());
                    return true;
                }
                if let Some(block) = raw
                    && !sheets::direct(block)
                    && let Some(document) =
                        Document::live_drawing(block, Some((&entry.raw, &page.document)))
                {
                    entry.raw = Arc::new(block.clone());
                    entry.page = Some(Rc::new(Page {
                        document,
                        images: page.images.clone(),
                    }));
                    return true;
                }
                release(page, cx);
            }
            false
        });
        if self.actual.is_some_and(|row| !self.rows.contains_key(&row)) {
            self.actual = None;
        }
        for (row, b) in body.iter().take(4096).enumerate() {
            let drawing = b["type"] == "drawing"
                && !sheets::direct(b)
                && !b["board"]["elements"].as_array().is_some_and(Vec::is_empty);
            if drawing || matches!(b["type"].as_str(), Some("attachment" | "image")) {
                self.rows.entry(row).or_insert_with(|| {
                    let page = Document::live_drawing(b, None).map(|document| {
                        Rc::new(Page {
                            document,
                            images: Arc::new(vec![]),
                        })
                    });
                    Entry {
                        raw: Arc::new(b.clone()),
                        page,
                        pixels: 0,
                    }
                });
            }
        }
    }
}

fn encode(name: &str, bytes: &[u8], image_only: bool, canvas: bool) -> Result<Value, &'static str> {
    if bytes.len() > MAX_BYTES {
        return Err(TOO_BIG);
    }
    let ext = match image::guess_format(bytes) {
        Ok(ImageFormat::Png) => Some("png"),
        Ok(ImageFormat::Jpeg) => Some("jpeg"),
        Ok(ImageFormat::WebP) => Some("webp"),
        Ok(ImageFormat::Gif) => Some("gif"),
        Ok(ImageFormat::Bmp) => Some("bmp"),
        _ => None,
    };
    if let Some(ext) = ext {
        let mut src = format!("data:image/{ext};base64,");
        BASE64_STANDARD.encode_string(bytes, &mut src);
        let mut picture = json!({"type":"image","alt":name,"src":src});
        if canvas {
            // Read only the header. The raster itself is decoded on the
            // background worker after insertion under the same pixel budget.
            let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
                .with_guessed_format()
                .map_err(|_| UNSUPPORTED)?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(16384);
            limits.max_image_height = Some(16384);
            limits.max_alloc = Some(128 * 1024 * 1024);
            reader.limits(limits);
            let (w, h) = reader.into_dimensions().map_err(|_| UNSUPPORTED)?;
            if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 24_000_000 {
                return Err("Изображение слишком большое для холста");
            }
            picture["w"] = w.into();
            picture["h"] = h.into();
        }
        Ok(picture)
    } else if image_only {
        Err(UNSUPPORTED)
    } else {
        Ok(json!({"type":"attachment","name":name,"data":BASE64_STANDARD.encode(bytes)}))
    }
}
fn import(path: &Path, image_only: bool, canvas: bool) -> Result<Value, &'static str> {
    let metadata = std::fs::metadata(path).map_err(|_| BAD_FILE)?;
    if !metadata.is_file() {
        return Err(BAD_FILE);
    }
    if metadata.len() > MAX_BYTES as u64 {
        return Err(TOO_BIG);
    }
    let mut data = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| BAD_FILE)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| BAD_FILE)?;
    encode(
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Вложение"),
        &data,
        image_only,
        canvas,
    )
}

// A cached editor can still exist when a file dialog or a worker finishes.
// A session epoch alone cannot distinguish reopening the same note.
#[derive(Clone, Copy)]
struct ImportTicket {
    epoch: u64,
    generation: u64,
    revision: u64,
}

enum Import {
    Drawing(Value),
    Media(Vec<Value>),
}

impl ImportTicket {
    fn live(self, v: &Editor, cx: &App) -> bool {
        session::valid(self.epoch, cx) && self.generation == v.widgets.generation
    }

    fn finish_drop(
        self,
        v: &mut Editor,
        at: usize,
        result: Result<Import, &'static str>,
        cx: &mut Context<Editor>,
    ) {
        if !self.live(v, cx) {
            return;
        }
        match result {
            Ok(_) if self.revision != v.doc.revision() => {
                v.widgets.notice = Some("Заметка изменилась. Перетащите файлы ещё раз")
            }
            Ok(Import::Drawing(board)) => v.scene_loaded(board, cx),
            Ok(Import::Media(blocks)) => {
                v.doc.drop_blocks(at, blocks);
                v.changed(cx);
            }
            Err(error) => v.widgets.notice = Some(error),
        }
        cx.notify();
    }
}

impl Editor {
    fn import_ticket(&self, cx: &App) -> ImportTicket {
        ImportTicket {
            epoch: session::epoch(cx),
            generation: self.widgets.generation,
            revision: self.doc.revision(),
        }
    }

    // Invalidate only pending callbacks. A failed switch must leave active
    // fields, the selection and any unsaved text untouched.
    pub(crate) fn invalidate_file_reads(&mut self, cx: &mut Context<Self>) {
        self.widgets.generation = self.widgets.generation.wrapping_add(1);
        if let Some(child) = self.expanded_board() {
            child.update(cx, |v, cx| v.invalidate_file_reads(cx));
        }
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn held_file_drop(
        &self,
        cx: &App,
    ) -> impl FnOnce(&mut Editor, &mut Context<Editor>) + use<> {
        let ticket = self.import_ticket(cx);
        move |v, cx| {
            let item = encode("held.bin", b"sample", false, false).unwrap();
            ticket.finish_drop(v, 0, Ok(Import::Media(vec![item])), cx);
        }
    }

    pub(crate) fn canvas_page(&self) -> Option<&Page> {
        self.widgets.media.page(0)
    }
    pub(super) fn prepare_media(&mut self, cx: &mut Context<Self>) {
        let media = &mut self.widgets.media;
        if !media.registered {
            media.registered = true;
            cx.on_release(|v, cx| v.widgets.media.clear(cx)).detach();
        }
        media.refresh(&self.doc.body, cx);
        self.decode_next(cx);
    }
    // Serialize background jobs to bound decoded memory even on a note with
    // thousands of pictures. Unrelated keystrokes leave existing pixels intact.
    fn decode_next(&mut self, cx: &mut Context<Self>) {
        let media = &mut self.widgets.media;
        if media.working {
            return;
        }
        let Some((&row, entry)) = media.rows.iter().find(|(_, e)| e.page.is_none()) else {
            return;
        };
        let raw = entry.raw.clone();
        let data = raw.clone();
        let budget = MAX_PIXELS.saturating_sub(media.rows.values().map(|e| e.pixels).sum());
        media.working = true;
        let worker = cx.background_spawn(async move { load(&data, budget) });
        cx.spawn(async move |view, cx| {
            let (page, used) = worker.await;
            let _ = view.update(cx, |v, cx| {
                let media = &mut v.widgets.media;
                media.working = false;
                if let Some(entry) = media.rows.get_mut(&row)
                    && Arc::ptr_eq(&entry.raw, &raw)
                {
                    entry.pixels = used;
                    entry.page = Some(Rc::new(page));
                    cx.notify();
                }
                v.decode_next(cx);
            });
        })
        .detach();
    }

    fn import_result(&mut self, file: Result<Value, &'static str>, cx: &mut Context<Self>) {
        match file {
            Ok(b) => {
                self.widgets.notice = None;
                if self.is_canvas() {
                    self.add_canvas_images(vec![b], cx);
                    return;
                }
                self.doc.insert(b);
                self.changed(cx);
            }
            Err(msg) => {
                self.widgets.notice = Some(msg);
                cx.notify();
            }
        }
    }
    pub(crate) fn insert_image_bytes(&mut self, data: Vec<u8>, cx: &mut Context<Self>) {
        self.import_result(encode("", &data, true, self.is_canvas()), cx);
    }
    pub(crate) fn pick_file(&mut self, image_only: bool, cx: &mut Context<Self>) {
        if image_only && self.is_canvas() && !self.is_workbook() {
            self.pick_canvas_images(cx);
            return;
        }
        let ticket = self.import_ticket(cx);
        let mark = (self.doc.anchor, self.doc.caret);
        let canvas = self.is_canvas();
        let choice = cx.prompt_for_paths(PathPromptOptions {
            directories: false,
            files: true,
            multiple: false,
            prompt: Some(crate::tr(if image_only {
                "Вставить изображение"
            } else {
                "Прикрепить файл"
            })),
        });
        cx.spawn(async move |view, cx| {
            let result = match choice.await {
                Ok(Ok(Some(mut paths))) => {
                    let Some(path) = paths.pop() else { return };
                    if !view.update(cx, |v, cx| ticket.live(v, cx)).unwrap_or(false) {
                        return;
                    }
                    cx.background_spawn(async move { import(&path, image_only, canvas) })
                        .await
                }
                Ok(Ok(None)) => return,
                _ => Err("Не удалось выбрать файл"),
            };
            let _ = view.update(cx, |v, cx| {
                if !ticket.live(v, cx) {
                    return;
                }
                if v.doc.revision() != ticket.revision {
                    v.widgets.notice =
                        Some("Заметка изменилась. Выберите место и повторите вставку");
                    cx.notify();
                    return;
                }
                v.doc.select(mark.0, mark.1);
                v.import_result(result, cx);
            });
        })
        .detach();
    }
    fn save_media(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.widgets.media.rows.get(&row) else {
            return;
        };
        let Some(file) = entry
            .page
            .as_ref()
            .and_then(|page| page.document.files.first())
        else {
            return;
        };
        let epoch = session::epoch(cx);
        let generation = self.widgets.generation;
        let identity = Arc::downgrade(&entry.raw);
        let directory = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .unwrap_or_default();
        let prompt = cx.prompt_for_new_path(Path::new(&directory), Some(&file.name));
        cx.spawn(async move |view, cx| {
            let path = match prompt.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) => return,
                _ => {
                    let _ = view.update(cx, |v, cx| {
                        if session::valid(epoch, cx) && v.widgets.generation == generation {
                            v.widgets.notice = Some("Не удалось выбрать место для файла");
                            cx.notify();
                        }
                    });
                    return;
                }
            };
            let Ok(Some(bytes)) = view.update(cx, |v, cx| {
                if !session::valid(epoch, cx) || v.widgets.generation != generation {
                    return None;
                }
                let entry = v.widgets.media.rows.get(&row)?;
                if !Arc::ptr_eq(&identity.upgrade()?, &entry.raw) {
                    return None;
                }
                Some(entry.page.as_ref()?.document.files.first()?.data.clone())
            }) else {
                return;
            };
            let result = cx
                .background_spawn(async move { save_new(&path, &bytes) })
                .await;
            let _ = view.update(cx, |v, cx| {
                if session::valid(epoch, cx) && v.widgets.generation == generation {
                    v.widgets.notice = Some(result.err().unwrap_or("Вложение сохранено"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn displayed_picture_width(&self, row: usize) -> Option<f32> {
        let page = self.widgets.media.page(row)?;
        let image = page.images.first()?.as_ref()?;
        let native = image.size(0);
        let width = native.width.0 as f32;
        let desired = if self.widgets.media.actual == Some(row) {
            width
        } else {
            Self::picture_width(self.doc.body.get(row)?).map_or(width, |n| n as f32)
        };
        Some(picture_fit(
            desired,
            width,
            native.height.0 as f32,
            self.content_width(),
        ))
    }

    pub(crate) fn reset_picture_zoom(&mut self, row: usize) {
        if self.widgets.media.actual == Some(row) {
            self.widgets.media.actual = None;
        }
    }

    fn select_media(&mut self, row: usize, zoom: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.resume(w, cx);
        let at = crate::editor_doc::Pos { row, byte: 0 };
        self.doc.select(at, at);
        self.focus.focus(w, cx);
        if zoom {
            let actual = &mut self.widgets.media.actual;
            *actual = (*actual != Some(row)).then_some(row);
        }
        cx.stop_propagation();
        cx.notify();
    }
    pub(super) fn media_view(
        &self,
        row: usize,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(page) = self.widgets.media.page(row) else {
            return div()
                .py_2()
                .text_color(rgb(pal.muted))
                .child(crate::tr("Загрузка…"))
                .into_any_element();
        };
        let Some(file) = page.document.files.first() else {
            return div()
                .py_2()
                .text_color(rgb(pal.muted))
                .child(crate::tr("Вложение недоступно"))
                .into_any_element();
        };
        let selected = self.doc.caret.row == row && self.doc.anchor.row == row;
        let save = control(("editor-export", row), pal, false)
            .bg(rgb(pal.panel))
            .text_size(px(12.))
            .child(crate::tr("Сохранить…"))
            .on_click(cx.listener(move |v, _, _, cx| v.save_media(row, cx)));
        if matches!(page.document.blocks.first(), Some(Block::Image(_)))
            && let Some(Some(image)) = page.images.first()
        {
            // The 1:1 preview never changes the preferred display width.
            let block = &self.doc.body[row];
            let alt = block["alt"].as_str().unwrap_or_default();
            let size = image.size(0);
            let width = size.width.0 as f32;
            let shown = self.displayed_picture_width(row).unwrap_or(width);
            let fit = shown / width;
            let actual = self.widgets.media.actual == Some(row);
            let zoom = actual || (fit - 1.).abs() > 0.001;
            let scale = if actual { 1. } else { fit };
            let height = size.height.0 as f32 * scale;
            let actions = div()
                .absolute()
                .top_1()
                .right_1()
                .flex()
                .gap_1()
                .when(!selected, |d| {
                    d.invisible().group_hover("editor-photo", |d| d.visible())
                })
                .child(
                    control(("editor-picture", row), pal, false)
                        .bg(rgb(pal.panel))
                        .text_size(px(12.))
                        .child(crate::tr("Подпись и размер"))
                        .on_click(cx.listener(move |v, _, w, cx| v.show_picture_menu(row, w, cx))),
                )
                .when(zoom, |d| {
                    d.child(
                        control(("editor-photo-zoom", row), pal, false)
                            .bg(rgb(pal.panel))
                            .text_size(px(12.))
                            .child(crate::tr(if actual {
                                "Вернуть размер"
                            } else {
                                "1:1"
                            }))
                            .on_click(
                                cx.listener(move |v, _, w, cx| v.select_media(row, true, w, cx)),
                            ),
                    )
                })
                .child(save);
            return div()
                .relative()
                .group("editor-photo")
                .w(px(if shown < 340. && shown + 340. < self.content_width() {
                    shown + 340.
                } else {
                    (shown + 2.).max(330.)
                }))
                .max_w_full()
                .child(
                    div()
                        .id(("editor-photo", row))
                        .role(accesskit::Role::Image)
                        .aria_label(picture_name(block))
                        .w(px((width * scale + 2.).min(self.content_width())))
                        .h(px(height.max(1.) + 2.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(if selected {
                            rgb(pal.outline[1]).into()
                        } else {
                            rgba(0)
                        })
                        .overflow_x_scroll()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                                v.select_media(row, zoom && e.click_count == 2, w, cx);
                            }),
                        )
                        .child(
                            img(image.clone())
                                .rounded(px(6.))
                                .flex_shrink_0()
                                .w(px((width * scale).max(1.)))
                                .h(px(height.max(1.))),
                        ),
                )
                .child(actions)
                .when(!alt.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(pal.muted))
                            .mt_1()
                            .truncate()
                            .child(alt.to_owned()),
                    )
                })
                .into_any_element();
        }
        div()
            .id(("editor-file", row))
            .flex()
            .items_center()
            .gap_2()
            .p_2()
            .border_1()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, _, w, cx| v.select_media(row, false, w, cx)),
            )
            .border_color(rgb(if selected { pal.outline[1] } else { pal.line }))
            .rounded_md()
            .text_size(px(13.))
            .child(div().flex_1().min_w_0().truncate().child(file.name.clone()))
            .when(file.image, |d| {
                d.child(
                    div()
                        .text_color(rgb(pal.muted))
                        .child(crate::tr("Предпросмотр недоступен")),
                )
            })
            .child(div().text_color(rgb(pal.muted)).child(crate::tr_format(
                "{size} КиБ",
                &[("size", &format!("{:.1}", file.data.len() as f32 / 1024.))],
            )))
            .child(save)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn exact_attachment_and_no_local_path_in_json() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("план.txt");
        std::fs::write(&path, b"v1\0v2\n").unwrap();
        let b = super::import(&path, false, false).unwrap();
        assert_eq!(b["name"], "план.txt");
        let (page, _) = super::load(&b, 32);
        assert_eq!(&*page.document.files[0].data, b"v1\0v2\n");
        assert!(super::import(&path, true, false).is_err());
    }
    #[test]
    fn canvas_images_keep_aspect_and_reuse_pixels_for_table_edits() {
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(32, 12)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        let image = super::encode("photo.png", buf.get_ref(), true, true).unwrap();
        assert_eq!(image["w"], 32);
        assert_eq!(image["h"], 12);
        let plain = super::encode("photo.png", buf.get_ref(), true, false).unwrap();
        assert!(plain.get("w").is_none());
        let mut block = serde_json::json!({"type":"drawing","board":{"elements":[image.clone(),
            {"type":"text","body":[image]},
            {"type":"table","rows":3,"cols":2,"cells":{"A1":"1","B1":"=A1+1"}}
        ]}});
        assert!(super::Document::live_drawing(&block, None).is_none());
        let (page, _) = super::load(&block, 1000);
        let previous = block.clone();
        block["board"]["elements"][2]["cells"]["A1"] = "5".into();
        let new = super::Document::live_drawing(&block, Some((&previous, &page.document))).unwrap();
        assert_eq!(new.files.len(), 2);
        for (old, new) in page.document.files.iter().zip(&new.files) {
            assert!(std::sync::Arc::ptr_eq(&old.data, &new.data));
        }
        let super::Block::Drawing(drawing) = &new.blocks[0] else {
            panic!("drawing")
        };
        let videron_map::legacy_content::Kind::Table(t) = &drawing.items[2].kind else {
            panic!("table")
        };
        assert_eq!(t.cell(0, 1).text, "6");
        block["board"]["elements"][1]["body"][0]["src"] = "data:image/png;base64,changed".into();
        assert!(super::Document::live_drawing(&block, Some((&previous, &page.document))).is_none());
    }
    #[test]
    fn png_is_inline_and_obeys_pixel_budget() {
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 2)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        let raw = super::encode("a.png", buf.get_ref(), true, false).unwrap();
        assert!(
            raw["src"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        let (page, pixels) = super::load(&raw, 4);
        assert_eq!(pixels, 4);
        assert!(page.images[0].is_some());
        assert!(super::load(&raw, 3).0.images[0].is_none());
    }
}
impl Editor {
    pub(crate) fn import_paths(
        &mut self,
        paths: &[std::path::PathBuf],
        at: usize,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() || paths.len() > 64 {
            self.widgets.notice = Some("Выберите от 1 до 64 файлов");
            cx.notify();
            return;
        }
        let canvas = self.is_canvas();
        // A drawing is atomic. Never interpret ordinary Markdown attachments
        // as a canvas or quietly drop neighbours from a mixed selection.
        let scene = canvas
            && paths.iter().any(|path| {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                [".excalidraw", ".excalidraw.md", ".excalidraw.markdown"]
                    .iter()
                    .any(|ext| name.ends_with(ext))
            });
        if scene && paths.len() != 1 {
            self.widgets.notice = Some("Добавляйте рисунки Excalidraw по одному");
            cx.notify();
            return;
        }
        if canvas && !scene {
            self.import_canvas_paths(paths.to_vec(), cx);
            return;
        }
        let paths = paths.to_vec();
        let ticket = self.import_ticket(cx);
        let work = cx.background_spawn(async move {
            if scene {
                return crate::editor::read_scene(&paths[0]).map(Import::Drawing);
            }
            let mut used = 0;
            let mut list = Vec::new();
            for path in paths {
                let b = import(&path, false, canvas)?;
                used += b["src"]
                    .as_str()
                    .or_else(|| b["data"].as_str())
                    .map_or(0, str::len);
                if used > MAX_BYTES * 4 / 3 + 4096 {
                    return Err("За один раз можно вставить до 16 МиБ");
                }
                list.push(b);
            }
            Ok(Import::Media(list))
        });
        cx.spawn(async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |v, cx| ticket.finish_drop(v, at, result, cx));
        })
        .detach();
    }
}

#[cfg(test)]
mod picture_tests {
    use super::{picture_fit, picture_name};
    use serde_json::json;

    #[test]
    fn pictures_fit_and_have_a_safe_accessible_name() {
        assert_eq!(picture_fit(820., 900., 640., 220.), 218.);
        assert_eq!(picture_fit(175., 900., 640., 220.), 175.);
        assert_eq!(
            picture_name(&json!({"alt":"Caption","fileName":"ignored.png"})).to_string(),
            "Caption"
        );
        assert_eq!(
            picture_name(&json!({"alt":" ","fileName":r"C:\local\example.png"})).to_string(),
            "example.png"
        );
        assert_eq!(
            picture_name(&json!({"src":"data:image/png;base64,abc"})),
            crate::tr("Изображение")
        );
    }
}
