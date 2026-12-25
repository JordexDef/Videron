//! Read user-picked sources only. Paths in a document or ZIP are never
//! opened on disk. Keep the Go reader's per-file and cumulative budgets.
use super::{Input, Mode, Result, Source};
use crate::legacy_history::Directory;
use base64::prelude::*;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

const MIB: usize = 1 << 20;
const MAX_ENTRIES: usize = 20_000;
const MAX_DOCS: usize = 5_000;
const MAX_PATH: usize = 4_096;
const MAX_DEPTH: usize = 32;
const MAX_TEXT: usize = 32 * MIB;
const FORMAT: &str = "Выберите папку, ZIP, Markdown, Excalidraw, CSV или TSV";
const INVALID: &str = "Не удалось открыть ZIP. Проверьте архив и имена файлов";
const ENCODING: &str = "Имена файлов в ZIP не в UTF-8. Распакуйте архив и выберите папку";
const LIMIT: &str = "Слишком много файлов или слишком вложенные папки. Выберите часть хранилища";
const TEXT_LIMIT: &str = "До 5 000 документов, не более 4 МиБ каждый и 32 МиБ вместе";
const EMPTY: &str = "Не найдено читаемых файлов Markdown, Excalidraw, CSV или TSV";
const READ: &str = "Не удалось прочитать исходный файл или папку";
const CANCEL: &str = "Импорт отменён";

fn component(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['\\', '/', ':', '\0'])
}
fn hidden(name: &str) -> bool {
    name.starts_with('.') || name.eq_ignore_ascii_case("__MACOSX")
}
fn file_name(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|v| v.to_str())
        .filter(|n| n.len() <= MAX_PATH && component(n))
        .ok_or(FORMAT)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Document,
    Image,
    Pdf,
    ExportAttachment,
}

fn kind(path: &str) -> Option<Kind> {
    let ext = path.rsplit_once('.')?.1;
    match ext.to_ascii_lowercase().as_str() {
        "md" | "markdown" | "excalidraw" | "csv" | "tsv" => Some(Kind::Document),
        "pdf" => Some(Kind::Pdf),
        "bin"
            if path.starts_with("_attachments/")
                && !path["_attachments/".len()..].contains('/') =>
        {
            Some(Kind::ExportAttachment)
        }
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif" => Some(Kind::Image),
        _ => None,
    }
}

pub(crate) fn raster_type(data: &[u8]) -> Option<&'static str> {
    use image::ImageFormat;
    Some(match image::guess_format(data).ok() {
        Some(ImageFormat::Png) => "png",
        Some(ImageFormat::Jpeg) => "jpeg",
        Some(ImageFormat::Gif) => "gif",
        Some(ImageFormat::Bmp) => "bmp",
        Some(ImageFormat::WebP) => "webp",
        _ if data.len() >= 16
            && &data[4..8] == b"ftyp"
            && matches!(&data[8..12], b"avif" | b"avis") =>
        {
            "avif"
        }
        _ => return None,
    })
}

pub(super) fn data_url(data: &[u8]) -> Option<String> {
    let mime = raster_type(data)?;
    let mut url = String::with_capacity(24 + 4 * data.len().div_ceil(3));
    url.push_str("data:image/");
    url.push_str(mime);
    url.push_str(";base64,");
    BASE64_STANDARD.encode_string(data, &mut url);
    Some(url)
}

// The parent handle anchors folder reads. Never follow a changed symlink,
// junction or directory entry. Check file kind and length on the open handle.
fn regular(parent: Option<&Directory>, path: &Path) -> Result<(File, u64)> {
    #[cfg(windows)]
    let (file, metadata) = {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        let _ = parent;
        let f = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|_| READ)?;
        let meta = f.metadata().map_err(|_| READ)?;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(READ);
        }
        (f, meta)
    };
    #[cfg(unix)]
    let file: File = {
        use rustix::fs::{Mode as Permissions, OFlags, open, openat};
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        match parent {
            Some(dir) => openat(
                &dir.handle,
                path.file_name().ok_or(READ)?,
                flags,
                Permissions::empty(),
            ),
            None => open(path, flags, Permissions::empty()),
        }
        .map_err(|_| READ)?
        .into()
    };
    #[cfg(unix)]
    let metadata = file.metadata().map_err(|_| READ)?;
    if !metadata.is_file() {
        return Err(READ);
    }
    Ok((file, metadata.len()))
}

fn bytes(mut source: impl Read, size: usize, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>> {
    let mut data = vec![0; size];
    for chunk in data.chunks_mut(64 * 1024) {
        if cancel() {
            return Err(CANCEL);
        }
        source.read_exact(chunk).map_err(|_| READ)?;
    }
    // A forged ZIP size cannot bypass the limits or hide a CRC error.
    if source.read(&mut [0]).map_err(|_| READ)? != 0 {
        return Err(READ);
    }
    Ok(data)
}

struct Batch<'a> {
    cancel: &'a dyn Fn() -> bool,
    input: Input,
    entries: usize,
    documents: usize,
    images: usize,
    text_left: usize,
    image_left: usize,
    attachment_left: usize,
    attachment_count: usize,
}

impl<'a> Batch<'a> {
    fn new(name: &str, cancel: &'a dyn Fn() -> bool) -> Self {
        Self {
            input: Input {
                name: name.into(),
                files: Vec::new(),
                skipped: 0,
            },
            cancel,
            entries: 0,
            documents: 0,
            images: 0,
            text_left: MAX_TEXT,
            image_left: 24 * MIB,
            attachment_left: 16 * MIB,
            attachment_count: 0,
        }
    }

    fn add(
        &mut self,
        path: String,
        kind: Kind,
        size: u64,
        read: impl FnOnce(usize) -> Result<Vec<u8>>,
    ) -> Result<()> {
        let (text, image, attachment) = match kind {
            Kind::Document => {
                if self.documents >= MAX_DOCS || size > self.text_left.min(4 * MIB) as u64 {
                    return Err(TEXT_LIMIT);
                }
                self.documents += 1;
                self.text_left -= size as usize;
                let data = read(size as usize)?;
                let Ok(mut text) = String::from_utf8(data) else {
                    self.input.skipped += 1;
                    return Ok(());
                };
                if text.as_bytes().contains(&0) {
                    self.input.skipped += 1;
                    return Ok(());
                }
                if text.starts_with('\u{feff}') {
                    text.remove(0);
                }
                (text, None, None)
            }
            Kind::Image => {
                if self.images >= 1000 || size > self.image_left.min(8 * MIB) as u64 {
                    self.input.skipped += 1;
                    return Ok(());
                }
                // Malformed images still consume their share of the budget.
                self.images += 1;
                self.image_left -= size as usize;
                let image = match read(size as usize) {
                    Err(CANCEL) => return Err(CANCEL),
                    Err(_) => None,
                    Ok(data) => data_url(&data),
                };
                if image.is_none() {
                    self.input.skipped += 1;
                    return Ok(());
                }
                (String::new(), image, None)
            }
            Kind::Pdf | Kind::ExportAttachment => {
                if self.attachment_count >= 256 || size > self.attachment_left.min(8 * MIB) as u64 {
                    self.input.skipped += 1;
                    return Ok(());
                }
                self.attachment_count += 1;
                self.attachment_left -= size as usize;
                let data = match read(size as usize) {
                    Err(CANCEL) => return Err(CANCEL),
                    Ok(bytes) if kind == Kind::ExportAttachment || bytes.starts_with(b"%PDF-") => {
                        bytes
                    }
                    _ => {
                        self.input.skipped += 1;
                        return Ok(());
                    }
                };
                (String::new(), None, Some(data))
            }
        };
        self.input.files.push(Source {
            path,
            text,
            image,
            attachment,
        });
        Ok(())
    }

    fn disk(
        &mut self,
        dir: Option<&Directory>,
        path: &Path,
        name: String,
        kind: Kind,
    ) -> Result<()> {
        match regular(dir, path) {
            Ok((file, size)) => {
                let cancel = self.cancel;
                self.add(name, kind, size, |n| bytes(file, n, cancel))
            }
            Err(_) if kind != Kind::Document => {
                self.input.skipped += 1;
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    fn visit(&mut self, dir: &Directory, path: &Path, prefix: &str, depth: usize) -> Result<()> {
        let mut files = Vec::new();
        for entry in fs::read_dir(path).map_err(|_| READ)? {
            if (self.cancel)() {
                return Err(CANCEL);
            }
            self.entries += 1;
            if self.entries > MAX_ENTRIES || depth >= MAX_DEPTH {
                return Err(LIMIT);
            }
            let item = entry.map_err(|_| READ)?;
            let Ok(name) = item.file_name().into_string() else {
                continue;
            };
            if !component(&name) || hidden(&name) {
                continue;
            }
            if name.len() + prefix.len() > MAX_PATH {
                return Err(LIMIT);
            }
            // Windows directory enumeration already carries the attributes.
            // These hints only select candidates. Revalidate each file and
            // child directory on its opened handle before reading any bytes.
            #[cfg(windows)]
            let (is_dir, is_file) = {
                use std::os::windows::fs::MetadataExt;
                use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
                let meta = item.metadata().map_err(|_| READ)?;
                let direct = meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0;
                (direct && meta.is_dir(), direct && meta.is_file())
            };
            #[cfg(unix)]
            let (is_dir, is_file) = {
                let t = item.file_type().map_err(|_| READ)?;
                (t.is_dir(), t.is_file())
            };
            files.push((name, is_dir, is_file));
        }
        files.sort_unstable();
        for (name, is_dir, is_file) in files {
            if (self.cancel)() {
                return Err(CANCEL);
            }
            let absolute = path.join(&name);
            if is_dir {
                let child = dir.child(&name).map_err(|_| READ)?;
                self.visit(&child, &absolute, &format!("{prefix}{name}/"), depth + 1)?;
            } else if let Some(kind) = kind(&format!("{prefix}{name}")) {
                if is_file {
                    self.disk(Some(dir), &absolute, format!("{prefix}{name}"), kind)?;
                } else {
                    self.input.skipped += 1
                }
            }
        }
        Ok(())
    }

    fn finish(self) -> Result<Input> {
        if (self.cancel)() {
            return Err(CANCEL);
        }
        if !self
            .input
            .files
            .iter()
            .any(|f| f.image.is_none() && f.attachment.is_none())
        {
            return Err(EMPTY);
        }
        Ok(self.input)
    }
}

// zip::ZipArchive indexes entries by decoded filename, so exact duplicates
// would silently replace one another. Bound the declared count before index
// allocation and compare it with the index length before using any entries.
fn zip_count(file: &mut File, len: u64) -> Result<usize> {
    if len > 128 * MIB as u64 {
        return Err("ZIP должен занимать не более 128 МиБ");
    }
    const FOOTER: usize = 22;
    const LOCATOR: usize = 20;
    let mut tail = vec![0; (len as usize).min(FOOTER + LOCATOR + u16::MAX as usize)];
    file.seek(SeekFrom::End(-(tail.len() as i64)))
        .map_err(|_| READ)?;
    file.read_exact(&mut tail).map_err(|_| READ)?;
    let pos = tail
        .windows(FOOTER)
        .rposition(|w| &w[..4] == b"PK\x05\x06")
        .ok_or(INVALID)?;
    let end = &tail[pos..];
    let u16_at = |n| u16::from_le_bytes([end[n], end[n + 1]]);
    if end.len() != FOOTER + usize::from(u16_at(20))
        || u16_at(4) != 0
        || u16_at(6) != 0
        || u16_at(8) != u16_at(10)
    {
        return Err(INVALID);
    }
    let count = if pos >= LOCATOR && &tail[pos - LOCATOR..pos - LOCATOR + 4] == b"PK\x06\x07" {
        let start = u64::from_le_bytes(tail[pos - 12..pos - 4].try_into().unwrap());
        file.seek(SeekFrom::Start(start)).map_err(|_| INVALID)?;
        let mut footer = [0; 56];
        file.read_exact(&mut footer).map_err(|_| INVALID)?;
        if &footer[..4] != b"PK\x06\x06" || footer[24..32] != footer[32..40] {
            return Err(INVALID);
        }
        u64::from_le_bytes(footer[32..40].try_into().unwrap())
    } else {
        u64::from(u16_at(10))
    };
    if count > MAX_ENTRIES as u64 {
        return Err(LIMIT);
    }
    file.rewind().map_err(|_| READ)?;
    Ok(count as usize)
}

// Include implicit directories. A/B.md + a/C.md is ambiguous on a Windows
// volume even though both names are distinct in a ZIP. Keep each component
// just once rather than retaining a complete path for each ancestor.
#[derive(Default)]
struct Names(HashMap<(usize, String), (usize, String, bool)>);
impl Names {
    fn claim(&mut self, path: &str, dir: bool) -> Result<()> {
        use std::collections::hash_map::Entry;
        let mut parts = path.split('/').peekable();
        let mut parent = 0;
        while let Some(part) = parts.next() {
            let folder = dir || parts.peek().is_some();
            let next = self.0.len() + 1;
            let key = (parent, part.to_lowercase());
            parent = match self.0.entry(key) {
                Entry::Vacant(slot) => {
                    slot.insert((next, part.to_owned(), folder));
                    next
                }
                Entry::Occupied(slot) => {
                    let (id, prior, is_dir) = slot.get();
                    if !folder || !*is_dir || prior != part {
                        return Err(INVALID);
                    }
                    *id
                }
            };
        }
        Ok(())
    }
}

fn archive(path: &Path, name: &str, cancel: &dyn Fn() -> bool) -> Result<Input> {
    let (mut file, len) = regular(None, path)?;
    let count = zip_count(&mut file, len)?;
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).map_err(|_| INVALID)?;
    if zip.len() != count {
        return Err(INVALID);
    }
    let mut batch = Batch::new(name, cancel);
    let mut seen = Names::default();
    let mut vaults = HashSet::new();
    for index in 0..count {
        if cancel() {
            return Err(CANCEL);
        }
        let item = zip.by_index_raw(index).map_err(|_| INVALID)?;
        let raw = item.name_raw();
        if raw.len() > MAX_PATH + 1 {
            return Err(LIMIT);
        }
        let dir = item.is_dir();
        let path = std::str::from_utf8(raw).map_err(|_| ENCODING)?;
        let path = if dir {
            path.strip_suffix('/').ok_or(INVALID)?
        } else {
            path
        };
        if path.len() > MAX_PATH || path.split('/').count() > MAX_DEPTH {
            return Err(LIMIT);
        }
        if !path.split('/').all(component) {
            return Err(INVALID);
        }
        if path.split('/').any(hidden) {
            // Vault-relative paths must also work if the user zipped the
            // enclosing directory. Never strip a mixed export or two vaults.
            let mut prefix = "";
            for part in path.split('/') {
                if hidden(part) {
                    if part == ".obsidian" && (dir || path.len() > prefix.len() + part.len()) {
                        vaults.insert(prefix.to_owned());
                    }
                    break;
                }
                prefix = &path[..prefix.len() + part.len() + 1];
            }
            continue;
        }
        seen.claim(path, dir)?;
        let Some(kind) = kind(path) else { continue };
        if dir {
            continue;
        }
        if item.is_symlink()
            || item
                .unix_mode()
                .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000))
        {
            batch.input.skipped += 1;
            continue;
        }
        let size = item.size();
        let path = path.to_owned();
        drop(item);
        batch.add(path, kind, size, |n| {
            let reader = zip.by_index(index).map_err(|_| READ)?;
            bytes(reader, n, cancel)
        })?;
    }
    let mut input = batch.finish()?;
    if vaults.len() == 1
        && let Some(prefix) = vaults.iter().next()
        && !prefix.is_empty()
        && input.files.iter().all(|f| f.path.starts_with(prefix))
    {
        for item in &mut input.files {
            item.path.drain(..prefix.len());
        }
    }
    Ok(input)
}

pub(super) fn scan(paths: &[PathBuf], mode: Mode, cancel: &dyn Fn() -> bool) -> Result<Input> {
    if cancel() {
        return Err(CANCEL);
    }
    let first = paths.first().ok_or(EMPTY)?;
    if paths.len() > MAX_ENTRIES {
        return Err(LIMIT);
    }
    if mode != Mode::Files && paths.len() != 1 {
        return Err(FORMAT);
    }
    for path in paths {
        crate::legacy_history::checked_path(path).map_err(|_| FORMAT)?;
    }
    if mode == Mode::Folder || (mode == Mode::Files && paths.len() == 1 && first.is_dir()) {
        let dir = Directory::root(first).map_err(|_| FORMAT)?;
        let mut batch = Batch::new(file_name(first).unwrap_or("Папка"), cancel);
        batch.visit(&dir, first, "", 0)?;
        return batch.finish();
    }

    let first_name = file_name(first)?;
    let stem = first_name
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(first_name);
    if paths.len() == 1
        && first_name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("zip"))
    {
        return archive(first, stem, cancel);
    }
    if mode == Mode::Zip {
        return Err(FORMAT);
    }
    let mut batch = Batch::new(if paths.len() == 1 { stem } else { "Файлы" }, cancel);
    let mut seen = HashSet::new();
    for path in paths {
        if cancel() {
            return Err(CANCEL);
        }
        let name = file_name(path)?;
        if !seen.insert(name.to_lowercase()) {
            return Err("Совпадают имена выбранных файлов. Импортируйте родительскую папку");
        }
        batch.disk(None, path, name.to_string(), kind(name).ok_or(FORMAT)?)?;
    }
    batch.finish()
}

pub(super) const TOO_MUCH: &str = "До 5 000 файлов, не более 16 МиБ каждый и 32 МиБ вместе";
pub(super) const LOOSE_LIMIT: usize = 16 * MIB;

pub(super) fn loose_file(
    path: &Path,
    limit: usize,
    cancel: &dyn Fn() -> bool,
) -> Result<(String, Vec<u8>)> {
    if cancel() {
        return Err(CANCEL);
    }
    let name = file_name(path)?;
    crate::legacy_history::checked_path(path).map_err(|_| FORMAT)?;
    let (file, size) = regular(None, path)?;
    if size > limit as u64 {
        return Err(TOO_MUCH);
    }
    Ok((name.to_owned(), bytes(file, size as usize, cancel)?))
}

/// The separate “Добавить файлы” action accepts arbitrary bytes. Neither a
/// failed read nor an interrupted multi-selection returns a partial batch.
pub(super) fn loose(
    paths: &[PathBuf],
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<(String, Vec<u8>)>> {
    if paths.is_empty() {
        return Err("Выберите файлы");
    }
    if paths.len() > MAX_DOCS {
        return Err(TOO_MUCH);
    }
    let mut result = Vec::with_capacity(paths.len());
    let mut left = 32 * MIB;
    for path in paths {
        let item = loose_file(path, left.min(LOOSE_LIMIT), cancel)?;
        left -= item.1.len();
        result.push(item);
    }
    if cancel() {
        return Err(CANCEL);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";

    fn read(path: &Path, mode: Mode) -> Result<Input> {
        scan(&[path.into()], mode, &|| false)
    }
    fn put(root: &Path, path: &str, data: &[u8]) {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, data).unwrap();
    }
    fn make_zip(dir: &Path, entries: &[(&str, &[u8])]) -> PathBuf {
        let path = dir.join("Workspace.zip");
        let mut writer = zip::ZipWriter::new(File::create(&path).unwrap());
        for (name, data) in entries {
            let options = SimpleFileOptions::default();
            if name.ends_with('/') {
                writer.add_directory(*name, options).unwrap();
            } else {
                writer.start_file(*name, options).unwrap();
                writer.write_all(data).unwrap();
            }
        }
        writer
            .add_symlink("shortcut.md", "../secret.md", SimpleFileOptions::default())
            .unwrap();
        writer.finish().unwrap();
        path
    }

    #[test]
    fn folder_skips_configuration_and_keeps_bytes_separate() {
        let dir = tempfile::tempdir().unwrap();
        let root = &dir.path().join("Хранилище");
        put(root, "daily/Заметка.MD", "\u{feff}# Привет\r\n".as_bytes());
        put(root, "tables/list.csv", b"x,y\n1,2");
        put(root, "tables/list.tsv", b"x\ty\n1\t2");
        put(root, ".obsidian/config.md", b"ignored");
        put(root, ".private.md", b"ignored");
        put(root, "__MACOSX/other.md", b"ignored");
        put(root, "corrupt.md", b"\0");
        put(root, "assets/test.png", PNG);
        put(root, "assets/broken.png", b"<svg/>");
        let batch = read(root, Mode::Folder).unwrap();
        assert_eq!(batch.name, "Хранилище");
        assert_eq!(batch.skipped, 2);
        let docs: Vec<_> = batch
            .files
            .iter()
            .filter(|s| s.image.is_none())
            .map(|s| s.path.as_str())
            .collect();
        assert_eq!(
            docs,
            ["daily/Заметка.MD", "tables/list.csv", "tables/list.tsv"]
        );
        let image = batch.files.iter().find_map(|s| s.image.as_ref()).unwrap();
        assert_eq!(
            image,
            &format!("data:image/png;base64,{}", BASE64_STANDARD.encode(PNG))
        );
        let note = read(&root.join("daily/Заметка.MD"), Mode::File).unwrap();
        assert_eq!(note.name, "Заметка");
        assert_eq!(note.files.len(), 1);
        assert_eq!(note.files[0].text, "# Привет\r\n");
    }

    #[test]
    fn only_referenced_local_pdfs_become_saveable_attachments_in_folders_and_zips() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vault");
        let pdf = b"%PDF-1.6\n%\xff\xfe\n%%EOF";
        let entries:&[(&str, &[u8])]=&[
            ("Notes/Start.md",b"![[Assets/Plan file.PDF#page=1]]\n\n[Read it](../Assets/Plan%20file.PDF)\n\n![remote](https://example.test/Plan%20file.PDF)\n\n![[../../Outside.pdf]]"),
            ("Assets/Plan file.PDF",pdf),
            ("Assets/Other.pdf",b"%PDF-1.4\nunused"),
        ];
        for (name, data) in entries {
            put(&root, name, data);
        }
        put(dir.path(), "Outside.pdf", b"%PDF-1.4\nprivate");
        for input in [
            read(&root, Mode::Folder).unwrap(),
            read(&make_zip(dir.path(), entries), Mode::Zip).unwrap(),
        ] {
            let parsed = super::super::parse::convert(input.files, &|| false).unwrap();
            assert_eq!(parsed.notes.len(), 1);
            let note = &parsed.notes[0].note;
            let attachments: Vec<_> = note["body"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|item| item["type"] == "attachment")
                .collect();
            assert_eq!(attachments.len(), 2);
            for item in attachments {
                assert_eq!(item["name"], "Plan file.PDF");
                assert_eq!(item["data"], BASE64_STANDARD.encode(pdf));
            }
            assert!(note["plain"].as_str().unwrap().contains("Read it"));
            assert!(
                note["plain"]
                    .as_str()
                    .unwrap()
                    .contains("../../Outside.pdf")
            );
            assert_eq!(parsed.skipped, 2);
        }
    }

    #[test]
    fn oversized_pdf_is_skipped_before_reading() {
        let mut batch = Batch::new("vault", &|| false);
        batch
            .add("huge.pdf".into(), Kind::Pdf, (8 * MIB + 1) as u64, |_| {
                panic!("oversized PDF should not be read")
            })
            .unwrap();
        assert_eq!(batch.input.skipped, 1);
        assert!(batch.input.files.is_empty());
    }

    #[test]
    fn zip_only_strips_a_single_enclosing_vault_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut entries: Vec<(&str, &[u8])> = vec![
            ("Export/Дом/.obsidian/app.json", b"{}"),
            ("Export/Дом/Notes/Idea.md", b"![[Assets/art.png]]"),
            ("Export/Дом/Notes/", b""),
            ("Export/Дом/Assets/art.png", PNG),
            ("Export/Дом/Sketch.excalidraw", b"{}"),
        ];
        let zip = make_zip(dir.path(), &entries);
        let batch = read(&zip, Mode::Zip).unwrap();
        assert_eq!(batch.name, "Workspace");
        assert_eq!(batch.skipped, 1);
        assert_eq!(batch.files[0].path, "Notes/Idea.md");
        assert_eq!(batch.files[1].path, "Assets/art.png");
        assert_eq!(batch.files[2].path, "Sketch.excalidraw");
        entries.push(("Other/Table 00000000000000000000000000000000.csv", b"x,y"));
        let mixed = read(&make_zip(dir.path(), &entries), Mode::File).unwrap();
        assert_eq!(mixed.files.len(), 4);
        assert_eq!(mixed.files[0].path, entries[1].0);
        assert_eq!(mixed.files[3].path, entries[5].0);
    }

    #[test]
    fn unsafe_and_ambiguous_names_reject_the_whole_archive() {
        let dir = tempfile::tempdir().unwrap();
        for bad in [
            "../bad.md",
            "/bad.md",
            "dir/../bad.md",
            "dir\\bad.md",
            "dir//bad.md",
            "C:/note.md",
            "stream.md:ads",
            "notes/a.MD",
            "NOTES/b.md",
            "notes",
            "notes/a.md/b.md",
        ] {
            let path = make_zip(dir.path(), &[("notes/a.md", b"good"), (bad, b"bad")]);
            assert_eq!(read(&path, Mode::Zip).unwrap_err(), INVALID, "{bad}")
        }
        let deep = format!("{}a.md", "d/".repeat(MAX_DEPTH));
        let path = make_zip(dir.path(), &[(&deep, b"")]);
        assert_eq!(read(&path, Mode::Zip).unwrap_err(), LIMIT);
        // Patch both headers after writing. ZipWriter itself rejects duplicates.
        let path = make_zip(dir.path(), &[("a.md", b"one"), ("b.md", b"two")]);
        let original = fs::read(&path).unwrap();
        for (first, expected) in [(b'a', INVALID), (0x8f, ENCODING)] {
            let mut raw = original.clone();
            for i in 0..raw.len() - 3 {
                if &raw[i..i + 4] == b"b.md" {
                    raw[i] = first;
                }
            }
            fs::write(&path, raw).unwrap();
            assert_eq!(read(&path, Mode::Zip).unwrap_err(), expected);
        }
    }

    #[test]
    fn limits_and_cancellation_never_return_partial_selections() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = root.join("large.md");
        File::create(&file)
            .unwrap()
            .set_len(4 * MIB as u64 + 1)
            .unwrap();
        assert_eq!(read(&file, Mode::File).unwrap_err(), TEXT_LIMIT);
        let mut batch = Batch::new("one", &|| false);
        batch.image_left = 3;
        batch
            .add("image.png".into(), Kind::Image, 4, |_| {
                panic!("out of budget")
            })
            .unwrap();
        assert_eq!(batch.input.skipped, 1);
        batch.text_left = 3;
        assert_eq!(
            batch.add("note.md".into(), Kind::Document, 4, |_| panic!(
                "out of budget"
            )),
            Err(TEXT_LIMIT)
        );
        let binary = root.join("draft.bin");
        fs::write(&binary, b"ab\0c").unwrap();
        let selected = [binary.clone(), file.clone()];
        assert_eq!(
            loose(&selected, &|| false).unwrap()[0],
            ("draft.bin".into(), b"ab\0c".to_vec())
        );
        File::create(&file)
            .unwrap()
            .set_len(16 * MIB as u64 + 1)
            .unwrap();
        assert!(loose(&selected, &|| false).is_err());
        assert_eq!(loose(&selected, &|| true).unwrap_err(), CANCEL);
        assert_eq!(scan(&selected, Mode::Files, &|| true).unwrap_err(), CANCEL);
    }

    #[test]
    fn a_link_never_imports_a_neighbour() {
        let dir = tempfile::tempdir().unwrap();
        let root = &dir.path().join("selected");
        put(root, "keep.md", b"visible");
        let hidden = dir.path().join("hidden.md");
        fs::write(&hidden, b"private").unwrap();
        let link = root.join("shortcut.md");
        #[cfg(windows)]
        if std::os::windows::fs::symlink_file(&hidden, &link).is_err() {
            return;
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&hidden, &link).unwrap();
        let batch = read(root, Mode::Folder).unwrap();
        assert_eq!(batch.files.len(), 1);
        assert_eq!(batch.skipped, 1);
        assert!(read(&link, Mode::File).is_err());
        assert!(loose(&[link], &|| false).is_err());
    }
}
