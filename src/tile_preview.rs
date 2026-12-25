//! Folder tiles and note previews. Keep only the public cover, never a
//! reader/editor session, credentials, an unlocked note or a workspace key.
use super::*;
use base64::prelude::*;
use image::{ImageBuffer, Rgba, imageops};
use serde_json::{Value, json};
use std::{cell::Cell, collections::HashMap, sync::Arc};
use videron_map::{
    Node,
    legacy_content::{Block, Drawing, Kind, Source},
    legacy_note,
    storage::Store,
};

fn drawing_path(name: &Value) -> bool {
    let name = name.as_str().unwrap_or_default();
    [".excalidraw", ".excalidraw.md", ".excalidraw.markdown"]
        .iter()
        .any(|suffix| {
            name.get(name.len().saturating_sub(suffix.len())..)
                .is_some_and(|tail| tail.eq_ignore_ascii_case(suffix))
        })
}

fn drawing_record(note: &Value) -> bool {
    if legacy_note::private(note) {
        return false;
    }
    note["type"] == "canvas"
        || drawing_path(&note["title"])
        || note["body"].as_array().is_some_and(|body| {
            body.iter().any(|b| {
                b["type"] == "drawing" && b["presentation"] != "table" && !legacy_note::private(b)
            })
        })
}

pub(super) fn is_drawing(store: &Store, node: &Node) -> bool {
    !node.locked && store.public_note(&node.id).is_some_and(drawing_record)
}

enum Input<'a> {
    Board(&'a Value),
    Media(&'a Value),
    Text(String, bool),
}

fn excerpt(text: &str, code: bool) -> Option<Input<'static>> {
    let mut sample = text.chars().take(360).collect::<String>();
    if sample.len() < text.len() {
        sample.push('…');
    }
    (!sample.trim().is_empty()).then_some(Input::Text(sample, code))
}

fn input(note: &Value) -> Option<Input<'_>> {
    if legacy_note::private(note) {
        return None;
    }
    let body = match note.get("body") {
        None => &[][..],
        Some(Value::Array(blocks)) if !blocks.iter().any(legacy_note::private) => blocks.as_slice(),
        _ => return None,
    };
    match note["type"].as_str() {
        Some("canvas") => return Some(Input::Board(note.get("board")?)),
        Some("data") => return excerpt(note["dataText"].as_str()?, true),
        Some("text" | "quick") | None => {}
        _ => return None,
    }
    if body.is_empty() {
        return excerpt(note["plain"].as_str()?, false);
    }
    // Never use cached plain text when there is a structured body. The
    // document parser screens every nested board and every text run again.
    if let Some(media) = body
        .iter()
        .find(|b| matches!(b["type"].as_str(), Some("drawing" | "image")))
    {
        return Some(Input::Media(media));
    }
    // Older Obsidian imports retained a code fence or the original file.
    // Select just that field, never an arbitrary path or linked resource.
    if let Some(media) = body.iter().find(|b| imported_drawing(note, b)) {
        return Some(Input::Media(media));
    }
    let len = if note["type"] == "quick" {
        1
    } else {
        body.len().min(12)
    };
    excerpt(
        &legacy_note::block_text(&body[..len]),
        body[0]["type"] == "code",
    )
}

pub(super) fn imported_drawing(note: &Value, b: &Value) -> bool {
    match b["type"].as_str() {
        Some("attachment") if drawing_path(&b["name"]) => b["data"]
            .as_str()
            .is_some_and(|v| v.len() <= 24 * 1024 * 1024),
        Some("code") if drawing_path(&note["title"]) => b["text"].as_str().is_some_and(|v| {
            v.len() <= 16 * 1024 * 1024
                && (v.trim_start().starts_with('{') || b["language"] == "compressed-json")
        }),
        _ => false,
    }
}

type Images = Arc<Vec<Option<Arc<RenderImage>>>>;
pub(super) enum Cover {
    Text(SharedString, bool),
    Image(Arc<RenderImage>),
    Scene(Arc<Drawing>, Images, bool),
}

// The reader already validates dimensions, allocation budget and raster
// formats. Downsample its BGRA pixels before retaining them for the tile.
fn thumbnail(data: &[u8], left: &mut u64, edge: u32) -> Option<Arc<RenderImage>> {
    let pix = document_view::decode(data, left)?;
    let dim = pix.size(0);
    let (w, h) = (dim.width.0 as u32, dim.height.0 as u32);
    let longest = w.max(h);
    if longest <= edge {
        return Some(pix);
    }
    let source = ImageBuffer::<Rgba<u8>, _>::from_raw(w, h, pix.as_bytes(0)?)?;
    let scaled = imageops::thumbnail(
        &source,
        (w * edge / longest).max(1),
        (h * edge / longest).max(1),
    );
    Some(Arc::new(RenderImage::new([image::Frame::new(scaled)])))
}

impl Cover {
    fn prepare(mut note: Value, edge: u32) -> Option<Self> {
        let mut partial = false;
        let b = &note["body"][0];
        if matches!(b["type"].as_str(), Some("attachment" | "code")) {
            if legacy_note::private(&note) || legacy_note::private(b) {
                return None;
            }
            let raw = match b["type"].as_str()? {
                "attachment" => BASE64_STANDARD.decode(b["data"].as_str()?).ok()?,
                _ if b["language"] == "compressed-json" => format!(
                    "## Drawing\n~~~compressed-json\n{}\n~~~",
                    b["text"].as_str()?
                )
                .into_bytes(),
                _ => b["text"].as_str()?.as_bytes().to_vec(),
            };
            let (board, omitted) = videron_map::canvas_exchange::preview(&raw).ok()?;
            partial = omitted;
            note = json!({"type":"canvas"});
            note["board"] = board;
        }
        let doc = Source::from_record(&note)?.open();
        let mut left = 24_000_000;
        match doc.blocks.first()? {
            Block::Image(i) => {
                thumbnail(&doc.files.get(*i)?.data, &mut left, edge).map(Self::Image)
            }
            Block::Drawing(d) => {
                if d.items.iter().all(|i| matches!(i.kind, Kind::Unsupported)) {
                    return None;
                }
                let edge = (edge as f32 / (doc.files.len().max(1) as f32).sqrt()).ceil() as u32;
                let images = doc
                    .files
                    .iter()
                    .map(|f| {
                        if f.image && left > 0 {
                            thumbnail(&f.data, &mut left, edge)
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>();
                Some(Self::Scene(d.clone(), Arc::new(images), partial))
            }
            _ => None,
        }
    }

    fn release(&self, cx: &mut App) {
        let mut drop = |img: &Arc<RenderImage>| {
            rotation::release(img, cx);
            cx.drop_image(img.clone(), None);
        };
        match self {
            Self::Text(..) => {}
            Self::Image(pic) => drop(pic),
            Self::Scene(_, pics, _) => pics.iter().flatten().for_each(drop),
        }
    }

    // A small embedded table should not reserve the height of a full canvas.
    pub(super) fn reading_height(&self, width: f32) -> f32 {
        match self {
            Self::Image(pic) => {
                let s = pic.size(0);
                (width * s.height.0 as f32 / (s.width.0 as f32).max(1.)).clamp(72., 440.)
            }
            Self::Scene(d, ..) => {
                let (_, scale) = fit(d, p(width, 440.));
                (d.size.y * scale + 2.).clamp(48., 440.)
            }
            Self::Text(..) => 72.,
        }
    }

    pub(super) fn render(&self, pal: Palette) -> AnyElement {
        let frame = div().size_full().overflow_hidden();
        match self {
            Self::Text(text, code) => frame
                .px(px(11.))
                .py(px(8.))
                .text_color(rgb(pal.text))
                .text_size(px(12.))
                .line_height(px(17.))
                .when(*code, |d| {
                    d.font_family(if cfg!(windows) {
                        "Consolas"
                    } else {
                        "monospace"
                    })
                })
                .child(text.clone()),
            Self::Image(pic) => frame.child(img(pic.clone()).size_full()),
            Self::Scene(d, images, partial) => {
                let (d, images) = (d.clone(), images.clone());
                frame
                    .relative()
                    .bg(rgb(d.paper.unwrap_or(pal.bg)))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, w, cx| {
                                let space =
                                    p(f32::from(bounds.size.width), f32::from(bounds.size.height));
                                if space.x <= 0. || space.y <= 0. {
                                    return;
                                }
                                let (offset, z) = fit(&d, space);
                                let base = pos(bounds.origin) + offset;
                                w.with_content_mask(Some(ContentMask { bounds }), |w| {
                                    for item in &d.items {
                                        document_paint::draw_item(
                                            item, base, z, &images, pal, w, cx,
                                        );
                                    }
                                });
                            },
                        )
                        .size_full(),
                    )
                    .when(*partial, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom_1()
                                .left_1()
                                .rounded_sm()
                                .px_1()
                                .text_size(px(11.))
                                .text_color(rgb(pal.text))
                                .bg(rgb(pal.panel))
                                .child(crate::tr("Неполный просмотр")),
                        )
                    })
            }
        }
        .into_any_element()
    }
}

// Fit whole drawings. For spreadsheets, show the top-left cells at a
// readable scale; clipping also keeps the number of cells painted bounded.
fn fit(d: &Drawing, space: Pos) -> (Pos, f32) {
    let sheet = d.items.len() == 1 && matches!(d.items[0].kind, Kind::Table(_));
    let fit = (space.x / d.size.x.max(1.)).min(space.y / d.size.y.max(1.));
    let z = if sheet {
        fit.clamp(0.53, 1.)
    } else {
        fit.min(2.)
    };
    (
        (space - d.size * z).max(Pos::default()) * 0.5 - d.origin * z,
        z,
    )
}

#[derive(Default)]
pub(super) struct Cache {
    entries: Rc<RefCell<HashMap<String, Entry>>>,
    busy: Rc<Cell<bool>>,
}

struct Entry {
    visible: bool,
    revision: (usize, Option<u64>, u64),
    picture: Entity<Option<Cover>>,
}

impl Cache {
    pub(super) fn begin_frame(&self, cx: &mut App) {
        #[cfg(feature = "screenshots")]
        crate::tiles::TRACE.with(|trace| {
            if let Some(t) = trace.borrow_mut().as_mut() {
                t.decodes.push(0);
                t.visible.clear();
            }
        });
        if self.entries.borrow().is_empty() {
            return;
        }
        for item in self.entries.borrow_mut().values_mut() {
            item.visible = false;
        }
        // Uniform rows are built during layout. Release their GPU images
        // after that pass, including when leaving the folder or locking.
        let weak = Rc::downgrade(&self.entries);
        cx.defer(move |_| {
            if let Some(rows) = weak.upgrade() {
                rows.borrow_mut().retain(|_, entry| entry.visible);
            }
        });
    }

    #[cfg(feature = "screenshots")]
    pub(super) fn idle(&self) -> bool {
        !self.busy.get()
    }
}

pub(super) fn preview(
    view: &MapView,
    node: &Node,
    pal: Palette,
    cx: &mut Context<MapView>,
) -> Option<AnyElement> {
    if node.locked {
        return None;
    }
    let note = view.io.store.as_ref()?.public_note(&node.id)?;
    let cache = &view.explorer.tile_previews;
    let epoch = session::epoch(cx);
    let revision = (
        std::ptr::from_ref(note).addr(),
        note["modified"].as_u64(),
        epoch,
    );
    if let Some(entry) = cache.entries.borrow_mut().get_mut(&node.id)
        && entry.revision == revision
    {
        entry.visible = true;
        return Some(entry.picture.read(cx).as_ref()?.render(pal));
    }
    // Serialize decodes. Other visible tiles retry on the next notification,
    // so a quick scroll never queues the rest of a large imported folder.
    let (cover, record) = match input(note)? {
        Input::Text(text, code) => (Some(Cover::Text(text.into(), code)), None),
        _ if cache.busy.get() => return None,
        Input::Board(board) => (None, Some(json!({"type":"canvas", "board":board}))),
        Input::Media(block) => (None, Some(json!({"body":[block]}))),
    };
    let result = cover.as_ref().map(|c| c.render(pal));
    #[cfg(feature = "screenshots")]
    if record.is_some() {
        crate::tiles::TRACE.with(|trace| {
            if let Some(t) = trace.borrow_mut().as_mut() {
                *t.decodes.last_mut().unwrap() += 1;
            }
        });
    }
    let picture = load(cover, record, Some(&cache.busy), cx);
    cache.entries.borrow_mut().insert(
        node.id.clone(),
        Entry {
            visible: true,
            revision,
            picture,
        },
    );
    result
}

// The zoom card shares the decoder and GPU cleanup. Dropping the
// entity or locking the workspace invalidates a pending result.
pub(super) fn load(
    cover: Option<Cover>,
    record: Option<Value>,
    busy: Option<&Rc<Cell<bool>>>,
    cx: &mut Context<MapView>,
) -> Entity<Option<Cover>> {
    load_at(cover, record, busy, 448, cx)
}

pub(super) fn load_large(
    record: Value,
    busy: &Rc<Cell<bool>>,
    cx: &mut Context<MapView>,
) -> Entity<Option<Cover>> {
    load_at(None, Some(record), Some(busy), 760, cx)
}

fn load_at(
    cover: Option<Cover>,
    record: Option<Value>,
    busy: Option<&Rc<Cell<bool>>>,
    edge: u32,
    cx: &mut Context<MapView>,
) -> Entity<Option<Cover>> {
    let epoch = session::epoch(cx);
    let picture = cx.new(|cx: &mut Context<Option<Cover>>| {
        cx.on_release(|cover, cx| {
            if let Some(cover) = cover {
                cover.release(cx);
            }
        })
        .detach();
        cover
    });
    let target = picture.downgrade();
    let Some(record) = record else { return picture };
    if let Some(flag) = busy {
        flag.set(true);
    }
    let busy = busy.map(Rc::downgrade);
    let job = cx.background_spawn(async move { Cover::prepare(record, edge) });
    cx.spawn(async move |view, cx| {
        let cover = job.await;
        if let Some(weak) = busy {
            let Some(flag) = weak.upgrade() else { return };
            flag.set(false);
        }
        let _ = view.update(cx, |_, cx| {
            if session::valid(epoch, cx) {
                let _ = target.update(cx, |slot, _| *slot = cover);
                cx.notify()
            }
        });
    })
    .detach();
    picture
}

#[cfg(test)]
mod tests {
    use super::{Cover, Input, drawing_record, fit, input, p, thumbnail};
    use serde_json::{Value, json};
    use std::io::Cursor;

    #[test]
    fn large_tiles_are_default_for_scenes_but_not_sheets_or_sealed_notes() {
        assert!(drawing_record(&json!({"type":"canvas"})));
        assert!(drawing_record(&json!({"title":"Design.EXCALIDRAW.MD"})));
        assert!(drawing_record(&json!({"body":[{"type":"drawing"}]})));
        assert!(!drawing_record(
            &json!({"body":[{"type":"drawing","presentation":"table"}]})
        ));
        assert!(!drawing_record(
            &json!({"title":"old.excalidraw","sealed":null})
        ));
    }

    #[test]
    fn covers_only_project_public_blocks_and_never_resolve_urls() {
        for note in [
            json!({"sealed":"ciphertext","plain":"stale"}),
            json!({"plain":"stale","body":[{"type":"credentials","secret":"token"}]}),
            json!({"plain":"stale","body":[{"type":"paragraph","runs":[{"sealed":"ciphertext","text":"old"}]}]}),
            json!({"plain":"stale","body":[{"type":"unknown","text":"internal"}]}),
        ] {
            assert!(input(&note).is_none());
        }
        for note in [
            json!({"type":"canvas","board":{"elements":[{"type":"text","text":"old","body":[{"type":"credentials"}]}]}}),
            json!({"body":[{"type":"drawing","board":{"elements":[{"type":"text","sealed":"ciphertext","text":"old"}]}}]}),
            json!({"body":[{"type":"image","src":"https://example.invalid/a.png"}]}),
        ] {
            assert!(Cover::prepare(note, 448).is_none());
        }
    }

    #[test]
    fn quick_entry_and_unicode_data_samples_are_bounded() {
        let quick = json!({"type":"quick","body":[
            {"type":"paragraph","runs":[{"text":"Новая"}]},
            {"type":"paragraph","runs":[{"text":"Старая"}]}
        ]});
        assert!(matches!(input(&quick), Some(Input::Text(t,false)) if t=="Новая"));
        let data = json!({"type":"data","dataText":"🌱".repeat(10000)});
        assert!(
            matches!(input(&data), Some(Input::Text(t,true)) if t.chars().count()==361 && t.ends_with('…'))
        );
    }

    #[test]
    fn legacy_media_drawing_and_spreadsheet_use_the_same_geometry_as_the_reader() {
        let file: Value =
            serde_json::from_slice(include_bytes!("../fixtures/journal/Videron.space")).unwrap();
        let notes = &file["space"]["notes"];
        let body = &notes[0]["body"];
        assert!(matches!(input(&notes[0]), Some(Input::Media(block)) if block==&body[2]));
        assert!(matches!(
            Cover::prepare(json!({"body":[body[2]]}), 448),
            Some(Cover::Image(_))
        ));
        let Some(Cover::Scene(d, pics, _)) = Cover::prepare(notes[1].clone(), 448) else {
            panic!("missing board");
        };
        assert!(pics.iter().any(Option::is_some));
        let space = p(180., 112.);
        let (offset, z) = fit(&d, space);
        let center = offset + (d.origin + d.size * 0.5) * z;
        assert!((center - space * 0.5).norm2() < 0.001);
        assert!(d.size.x * z <= space.x + 0.001 && d.size.y * z <= space.y + 0.001);
        let Some(Cover::Scene(sheet, ..)) = Cover::prepare(json!({"body":[body[3]]}), 448) else {
            panic!("missing sheet");
        };
        let (offset, z) = fit(&sheet, space);
        assert!(z >= 0.53 && (offset + sheet.origin * z).x.abs() < 0.001);
        let space = p(219., 105.);
        let (_, z) = fit(&sheet, space);
        assert!(sheet.size.x * z <= space.x + 0.001 && sheet.size.y * z <= space.y + 0.001);
    }

    #[test]
    fn excalidraw_attachments_and_old_obsidian_code_fences_render_as_scenes() {
        use base64::prelude::*;
        let file = include_bytes!("../fixtures/obsidian/Flow.excalidraw");
        let md = include_str!("../fixtures/obsidian/Flow.excalidraw.md");
        let fence = md
            .split_once("```compressed-json")
            .unwrap()
            .1
            .split_once("```")
            .unwrap()
            .0;
        for b in [
            json!({"type":"attachment","name":"Flow.excalidraw","data":BASE64_STANDARD.encode(file)}),
            json!({"type":"code","language":"compressed-json","text":fence}),
        ] {
            let note = json!({"title":"Flow.excalidraw","body":[b]});
            assert!(matches!(input(&note), Some(Input::Media(_))));
            assert!(matches!(Cover::prepare(note, 448), Some(Cover::Scene(..))));
        }
    }

    #[test]
    fn old_partial_or_broken_excalidraw_preview_never_replaces_the_source() {
        use base64::prelude::*;
        use videron_map::{canvas_exchange, storage::Store};
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("library.json");
        let mut scene: Value =
            serde_json::from_slice(include_bytes!("../fixtures/obsidian/Flow.excalidraw")).unwrap();
        let elements = scene["elements"].as_array_mut().unwrap();
        elements.push(json!({"type":"frame","id":"frame-x"}));
        elements.push(json!({"type":"image","id":"missing","fileId":"unavailable"}));
        let raw = scene.to_string();
        assert!(canvas_exchange::import(raw.as_bytes()).is_err());
        for (src, supported) in [(raw.as_str(), true), ("{broken", false)] {
            for block in [
                json!({"type":"attachment","name":"Flow.excalidraw","data":BASE64_STANDARD.encode(src)}),
                json!({"type":"code","language":"json","text":src}),
            ] {
                let note = json!({"id":"n","title":"Flow.excalidraw","body":[block]});
                let library =
                    json!({"version":3,"active":"p","spaces":{"p":{"notes":[note],"areas":[]}}});
                let bytes = serde_json::to_vec(&library).unwrap();
                std::fs::write(&file, &bytes).unwrap();
                let opened = Store::open(&file, None).unwrap();
                let stored = opened.store.public_note("n").unwrap();
                let cover = Cover::prepare(stored.clone(), 448);
                if supported {
                    assert!(matches!(cover, Some(Cover::Scene(_, _, true))));
                } else {
                    assert!(cover.is_none());
                }
                assert_eq!(opened.store.editor_note("n").unwrap()["body"][0], block);
                assert_eq!(std::fs::read(&file).unwrap(), bytes);
            }
        }
    }

    #[test]
    fn tile_pixels_are_reduced_without_swapping_channels_or_stretching() {
        let mut bytes = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(100, 50, image::Rgba([1, 2, 3, 255]))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let mut left = 5000;
        let pic = thumbnail(bytes.get_ref(), &mut left, 16).unwrap();
        assert_eq!(left, 0);
        let s = pic.size(0);
        assert_eq!((s.width.0, s.height.0), (16, 8));
        assert_eq!(&pic.as_bytes(0).unwrap()[..4], &[3, 2, 1, 255]);
    }
}
