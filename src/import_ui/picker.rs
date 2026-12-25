//! Only the document and ZIP commands have a type filter. Adding arbitrary
//! files to the map and selecting a folder keep their platform pickers.
use super::{MapView, Mode};
use gpui::{Context, PathPromptOptions, Task, Window};
use std::path::PathBuf;

#[cfg(windows)]
mod native;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(target_os = "linux")]
pub(crate) use portal::WaylandPicker;

type Answer<T> = Result<Option<T>, &'static str>;
const OPEN_ERROR: &str = "Не удалось открыть выбранный источник";
const SAVE_ERROR: &str = "Не удалось выбрать файл";

pub(super) fn import(
    mode: Option<Mode>,
    _w: &Window,
    cx: &mut Context<MapView>,
) -> Task<Answer<Vec<PathBuf>>> {
    #[cfg(windows)]
    if let Some(mode @ (Mode::Files | Mode::File | Mode::Zip)) = mode {
        return native::open(mode, _w, cx);
    }
    #[cfg(target_os = "linux")]
    if let Some(mode @ (Mode::Files | Mode::File | Mode::Zip)) = mode {
        return portal::open(mode, _w, cx);
    }
    platform_import(mode, cx)
}

fn platform_import(mode: Option<Mode>, cx: &mut gpui::App) -> Task<Answer<Vec<PathBuf>>> {
    let folder = mode == Some(Mode::Folder);
    let picker = cx.prompt_for_paths(PathPromptOptions {
        files: !folder,
        directories: folder,
        multiple: matches!(mode, None | Some(Mode::Files)),
        prompt: Some(crate::tr(if folder {
            "Выбрать папку"
        } else {
            "Выбрать"
        })),
    });
    cx.spawn(async move |_| match picker.await {
        Ok(Ok(paths)) => Ok(paths),
        _ => Err(OPEN_ERROR),
    })
}

fn with_extension(mut path: PathBuf) -> PathBuf {
    if path.extension().is_none() {
        path.set_extension("zip");
    }
    path
}

pub(crate) fn save_zip(
    name: String,
    _w: &Window,
    cx: &mut Context<MapView>,
) -> Task<Answer<PathBuf>> {
    #[cfg(windows)]
    {
        native::save(name, _w, cx)
    }
    #[cfg(not(windows))]
    {
        let dir = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        #[cfg(target_os = "linux")]
        return portal::save(name, dir, _w, cx);
        #[cfg(not(target_os = "linux"))]
        platform_save(&name, &dir, cx)
    }
}

#[cfg(not(windows))]
fn platform_save(name: &str, dir: &std::path::Path, cx: &mut gpui::App) -> Task<Answer<PathBuf>> {
    let picker = cx.prompt_for_new_path(dir, Some(name));
    cx.spawn(async move |_| match picker.await {
        Ok(Ok(path)) => Ok(path.map(with_extension)),
        _ => Err(SAVE_ERROR),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_picker_zip_default_extension_is_idempotent() {
        for (input, output) in [
            ("Папка/Мой проект", "Папка/Мой проект.zip"),
            ("Archive.ZIP", "Archive.ZIP"),
            ("archive.zip", "archive.zip"),
            // Leave an explicit conflicting suffix to the export validator.
            ("archive.md", "archive.md"),
        ] {
            assert_eq!(with_extension(input.into()), PathBuf::from(output));
        }
    }
}
