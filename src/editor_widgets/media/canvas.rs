//! Decode headers off the UI thread, preserving source order. The editor
//! sees one completion and hence one undo step, including partial success.
use super::*;
use std::path::PathBuf;

const LIMIT: &str = "За один раз можно вставить до 16 МиБ";
const COUNT: &str = "Выберите от 1 до 64 файлов";

enum Input {
    File(PathBuf),
    Pasted(Vec<u8>),
}

#[derive(Default)]
struct Batch {
    images: Vec<Value>,
    issue: Option<(&'static str, String)>,
}

fn read_batch(inputs: Vec<Input>) -> Batch {
    let mut batch = Batch::default();
    let mut used = 0;
    for (i, input) in inputs.into_iter().enumerate() {
        let image = match &input {
            Input::File(path) => import(path, true, true),
            Input::Pasted(bytes) => encode("", bytes, true, true),
        };
        let reason = match image {
            Ok(b) => {
                used += b["src"].as_str().map_or(0, str::len);
                if used <= MAX_BYTES * 4 / 3 + 4096 {
                    batch.images.push(b);
                    continue;
                }
                LIMIT
            }
            Err(error) => error,
        };
        if batch.issue.is_none() {
            let name = match input {
                Input::File(path) => path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(48)
                    .collect(),
                Input::Pasted(_) => format!("#{}", i + 1),
            };
            batch.issue = Some((reason, name));
        }
        if reason == LIMIT {
            break;
        }
    }
    batch
}

impl Editor {
    pub(super) fn pick_canvas_images(&mut self, cx: &mut Context<Self>) {
        let ticket = session::epoch(cx);
        let token = self.widgets.generation;
        let revision = self.doc.revision();
        let choice = cx.prompt_for_paths(PathPromptOptions {
            directories: false,
            files: true,
            multiple: true,
            prompt: Some(crate::tr("Добавить изображения")),
        });
        cx.spawn(async move |view, cx| {
            let result = choice.await;
            let _ = view.update(cx, |v, cx| {
                if !session::valid(ticket, cx) || token != v.widgets.generation || !v.is_canvas() {
                    return;
                }
                match result {
                    Ok(Ok(Some(paths))) if revision == v.doc.revision() => {
                        v.import_canvas_paths(paths, cx);
                        return;
                    }
                    Ok(Ok(Some(_))) => {
                        v.widgets.notice = Some("Холст изменился. Повторите вставку")
                    }
                    Ok(Ok(None)) => return,
                    _ => v.widgets.notice = Some("Не удалось выбрать файл"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn import_canvas_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.start_canvas_images(paths.into_iter().map(Input::File).collect(), cx);
    }

    pub(crate) fn paste_canvas_media(
        &mut self,
        entries: impl Iterator<Item = ClipboardEntry>,
        cx: &mut Context<Self>,
    ) {
        let mut inputs = Vec::new();
        for entry in entries {
            match entry {
                ClipboardEntry::Image(img) => inputs.push(Input::Pasted(img.bytes)),
                ClipboardEntry::ExternalPaths(files) => {
                    let n = 65usize.saturating_sub(inputs.len());
                    inputs.extend(files.paths().iter().take(n).cloned().map(Input::File));
                }
                ClipboardEntry::String(_) => {}
            }
            if inputs.len() > 64 {
                break;
            }
        }
        // Keep Excalidraw handling for paths copied in a file manager.
        if inputs.iter().all(|i| matches!(i, Input::File(_))) {
            let paths = inputs
                .into_iter()
                .filter_map(|input| match input {
                    Input::File(path) => Some(path),
                    _ => None,
                })
                .collect::<Vec<_>>();
            self.import_paths(&paths, 0, cx);
        } else {
            self.start_canvas_images(inputs, cx);
        }
    }

    fn start_canvas_images(&mut self, inputs: Vec<Input>, cx: &mut Context<Self>) {
        if !self.is_canvas() || self.is_workbook() {
            return;
        }
        if !(1..=64).contains(&inputs.len()) {
            self.widgets.notice = Some(COUNT);
            cx.notify();
            return;
        }
        let ticket = session::epoch(cx);
        let token = self.widgets.generation;
        let revision = self.doc.revision();
        let work = cx.background_spawn(async move { read_batch(inputs) });
        cx.spawn(async move |view, cx| {
            let batch = work.await;
            let _ = view.update(cx, |v, cx| {
                if session::valid(ticket, cx) && token == v.widgets.generation && v.is_canvas() {
                    if revision != v.doc.revision() {
                        v.widgets.notice = Some("Холст изменился. Повторите вставку");
                        cx.notify();
                    } else {
                        v.finish_canvas_images(batch.images, batch.issue, cx);
                    }
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{BAD_FILE, ImageFormat, Input, read_batch};
    #[test]
    fn canvas_media_mixed_batch_keeps_valid_images_and_names_failure() {
        let dir = tempfile::tempdir().unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(3, 5)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        let good = dir.path().join("second.png");
        std::fs::write(&good, png.get_ref()).unwrap();
        let batch = read_batch(vec![
            Input::Pasted(png.into_inner()),
            Input::File(dir.path().join("не найден.png")),
            Input::File(good),
        ]);
        assert_eq!(batch.images.len(), 2);
        assert_eq!(batch.images[0]["alt"], "");
        assert_eq!(batch.images[1]["alt"], "second.png");
        assert_eq!(batch.images[0]["w"], 3);
        assert_eq!(batch.images[0]["h"], 5);
        assert_eq!(batch.issue, Some((BAD_FILE, "не найден.png".to_owned())));
    }
}
