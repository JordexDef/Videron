//! Explicit import or export. A scene is inserted as one undoable edit.
//! Recheck the window, lock session and revision after asynchronous dialogs.
use super::*;
use crate::{document_view::save_new, session};
use std::{io::Read, path::Path};
use videron_map::canvas_exchange;

pub(crate) fn read_scene(path: &Path) -> Result<Value, &'static str> {
    const BAD: &str = "Не удалось прочитать рисунок";
    let f = std::fs::File::open(path).map_err(|_| BAD)?;
    if !f.metadata().map_err(|_| BAD)?.is_file() {
        return Err(BAD);
    }
    let mut bytes = Vec::new();
    f.take(24 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| BAD)?;
    canvas_exchange::import(&bytes)
}
impl Editor {
    pub(crate) fn scene_loaded(&mut self, board: Value, cx: &mut Context<Self>) {
        let objects = items(&board);
        if objects.is_empty() {
            self.widgets.notice = Some("На рисунке нет объектов");
            return;
        }
        let mut b = self.scene().clone();
        let indices = (0..objects.len()).collect::<Vec<_>>();
        let mut bounds = cm::bounds(&board, &indices);
        let sel = if items(&b).is_empty() {
            for field in ["elements", "background", "version"] {
                if let Some(value) = board.get(field) {
                    b[field] = value.clone();
                }
            }
            indices
        } else {
            let offset = bounds
                .take()
                .map(|(a, b)| self.state().camera.center - (a + b) * 0.5)
                .unwrap_or_default();
            cm::paste(&mut b, objects, offset)
        };
        if sel.len() != objects.len() {
            self.widgets.notice = Some("Невозможно добавить весь рисунок");
            return;
        }
        self.commit_board(b, sel, None, cx);
        self.fit_board();
    }
    pub(super) fn exchange(&mut self, export: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.finish_edit(w, cx);
        self.state_mut().files = false;
        self.state_mut().styles = false;
        self.widgets.notice = None;
        let epoch = session::epoch(cx);
        let generation = self.widgets.generation;
        let revision = self.doc.revision();
        cx.notify();
        if export {
            let dir = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .unwrap_or_default();
            let prompt = cx.prompt_for_new_path(Path::new(&dir), Some("Videron.excalidraw"));
            cx.spawn(async move |view, cx| {
                let Ok(Ok(Some(path))) = prompt.await else {
                    return;
                };
                let Ok(Some(board)) = view.update(cx, |v, cx| {
                    (session::valid(epoch, cx)
                        && v.widgets.generation == generation
                        && revision == v.doc.revision())
                    .then(|| v.scene().clone())
                }) else {
                    return;
                };
                let result = cx
                    .background_spawn(async move {
                        let data = canvas_exchange::export(&board)?;
                        save_new(&path, &data)
                    })
                    .await;
                let _ = view.update(cx, |v, cx| {
                    if session::valid(epoch, cx) && v.widgets.generation == generation {
                        v.widgets.notice = Some(result.err().unwrap_or("Рисунок сохранён"));
                        cx.notify();
                    }
                });
            })
            .detach();
        } else {
            let prompt = cx.prompt_for_paths(PathPromptOptions {
                directories: false,
                files: true,
                multiple: false,
                prompt: Some(crate::tr("Открыть .excalidraw или .excalidraw.md")),
            });
            cx.spawn(async move |view, cx| {
                let Ok(Ok(Some(mut files))) = prompt.await else {
                    return;
                };
                let Some(path) = files.pop() else { return };
                if !view
                    .update(cx, |v, cx| {
                        session::valid(epoch, cx) && v.widgets.generation == generation
                    })
                    .unwrap_or(false)
                {
                    return;
                }
                let result = cx.background_spawn(async move { read_scene(&path) }).await;
                let _ = view.update(cx, |v, cx| {
                    if !session::valid(epoch, cx) || v.widgets.generation != generation {
                        return;
                    }
                    if revision != v.doc.revision() {
                        v.widgets.notice = Some("Холст изменился. Повторите вставку");
                    } else {
                        match result {
                            Ok(board) => v.scene_loaded(board, cx),
                            Err(msg) => v.widgets.notice = Some(msg),
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }
}

pub(super) fn place_image(image: &mut Value, camera: Camera, index: usize) {
    // Cascading is measured on the screen. Raster sizing uses intrinsic
    // dimensions in the document and never enlarges a small bitmap.
    let center = camera.center + p(20., 20.) * (index as f32 / camera.zoom.max(0.04));
    let native = wh(image).max(p(1., 1.));
    let size = (native * (480. / native.x).min(380. / native.y).min(1.)).max(p(1., 1.));
    image["x"] = (center.x - size.x * 0.5).into();
    image["y"] = (center.y - size.y * 0.5).into();
    image["w"] = size.x.into();
    image["h"] = size.y.into();
}

pub(super) fn folder_label(raw: &str) -> &str {
    raw.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty() && !s.ends_with(':'))
        .unwrap_or(raw)
}

impl Editor {
    pub(crate) fn finish_canvas_images(
        &mut self,
        images: Vec<Value>,
        issue: Option<(&'static str, String)>,
        cx: &mut Context<Self>,
    ) {
        self.message = None;
        self.widgets.notice = None;
        let s = self.state_mut();
        if s.delay_sync() {
            self.widgets.notice = Some("Холст изменился. Повторите вставку");
        } else {
            s.files = false;
            s.image_issue = issue;
            self.add_canvas_images(images, cx);
        }
        cx.notify();
    }

    pub(super) fn canvas_file_notice(&self) -> Option<String> {
        if let Some(message) = self.message.or(self.widgets.notice) {
            return Some(crate::tr_owned(message));
        }
        self.state()
            .image_issue
            .as_ref()
            .map(|(reason, name)| format!("{} · {name}", crate::tr(reason)))
    }

    pub(super) fn pick_canvas_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.choose(Tool::Select, w, cx);
        let epoch = session::epoch(cx);
        let generation = self.widgets.generation;
        let revision = self.doc.revision();
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            directories: true,
            files: false,
            multiple: false,
            prompt: Some(crate::tr("Ссылка на папку")),
        });
        cx.spawn_in(w, async move |view, cx| {
            let result = match prompt.await {
                Ok(Ok(Some(mut paths))) => {
                    let Some(path) = paths.pop() else { return };
                    Ok(path)
                }
                Ok(Ok(None)) => return,
                _ => Err("Не удалось открыть окно выбора папки"),
            };
            let _ = view.update_in(cx, |v, w, cx| {
                if !session::valid(epoch, cx)
                    || v.widgets.generation != generation
                    || !v.is_canvas()
                {
                    return;
                }
                match result {
                    Ok(path) if v.doc.revision() == revision && !v.state().delay_sync() => {
                        v.add_canvas_folder(&path, w, cx);
                    }
                    Ok(_) => v.widgets.notice = Some("Холст изменился. Повторите вставку"),
                    Err(error) => v.widgets.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn add_canvas_folder(
        &mut self,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_canvas() || self.is_workbook() {
            return;
        }
        let path = match crate::editor::folder::path(path.to_str()) {
            Ok(path) => path,
            Err(error) => {
                self.widgets.notice = Some(error);
                cx.notify();
                return;
            }
        };
        let raw = path.to_string_lossy();
        let label = folder_label(&raw);
        let run = rich_run(
            &json!({"folderPath":""}),
            label.len(),
            "paragraph",
            false,
            self.pal,
        );
        let line = w
            .text_system()
            .shape_line(label.to_owned().into(), px(16.), &[run], None);
        let width = f32::from(line.width()).ceil().max(28.) + 4.;
        let at = self.state().camera.center - p(width * 0.5, 12.);
        let element = json!({
            "type":"text","folderPath":raw,"text":label,
            "x":at.x,"y":at.y,"w":width,"h":24,
            "fontFamily":2,"fontSize":16,"lineHeight":1.5,"autoResize":true,
            "frameBackground":"none","frameBorder":"none"
        });
        self.choose(Tool::Select, w, cx);
        self.widgets.notice = None;
        self.message = None;
        self.state_mut().image_issue = None;
        self.append_object(element, cx);
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn check_canvas_media(&self) -> (Vec<usize>, Option<String>) {
        (self.state().selection.clone(), self.canvas_file_notice())
    }
}

#[cfg(test)]
mod tests {
    use super::{Camera, folder_label, json, p, place_image, wh, xy};
    #[test]
    fn canvas_media_placement_never_upscales_and_cascades_in_display_pixels() {
        for zoom in [0.04, 0.4, 1., 2.5, 8.] {
            let camera = Camera {
                center: p(-53., 47.),
                zoom,
            };
            for (i, (native, size)) in [
                ((1, 1), p(1., 1.)),
                ((960, 400), p(480., 200.)),
                ((900, 1140), p(300., 380.)),
                ((135, 100), p(135., 100.)),
            ]
            .into_iter()
            .enumerate()
            {
                let mut el = json!({"w":native.0,"h":native.1});
                place_image(&mut el, camera, i);
                assert!((wh(&el) - size).norm2() < 0.001);
                let center = camera.screen(xy(&el) + wh(&el) * 0.5);
                assert!((center - p(20., 20.) * i as f32).norm2() < 0.001);
            }
        }
        assert_eq!(folder_label(r"C:\Проект\Исходники\"), "Исходники");
        assert_eq!(folder_label("/home/Work/"), "Work");
        assert_eq!(folder_label("/"), "/");
    }
}
