//! Explicit file insertion. The caller adopts the inferred format only for an empty document.
use super::{LIMIT, TOO_LARGE, check};
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::AtomicBool;

const READ: &str = "Не удалось прочитать файл";
const ENCODING: &str = "Сохраните файл в UTF-8 или UTF-16 с BOM";

pub fn guess_format(path: &Path) -> Option<&'static str> {
    let (_, ext) = path.file_name()?.to_str()?.rsplit_once('.')?;
    Some(match ext.to_ascii_lowercase().as_str() {
        "txt" | "log" => "text",
        "csv" => "csv",
        "tsv" => "tsv",
        "json" => "json",
        "jsonl" | "ndjson" => "jsonl",
        "js" | "mjs" | "cjs" => "javascript",
        "ts" => "typescript",
        "py" => "python",
        "sql" => "sql",
        "html" | "htm" => "html",
        "css" => "css",
        _ => return None,
    })
}

pub fn read_file(path: &Path, cancel: &AtomicBool) -> Result<String, &'static str> {
    check(cancel)?;
    let info = path.metadata().map_err(|_| READ)?;
    if !info.is_file() {
        return Err(READ);
    }
    // A UTF-16 file containing ASCII can be twice as large as the decoded document.
    const MAX_SOURCE: usize = LIMIT * 2 + 2;
    if info.len() > MAX_SOURCE as u64 {
        return Err(TOO_LARGE);
    }
    let mut file = std::fs::File::open(path).map_err(|_| READ)?;
    let mut data = Vec::with_capacity(info.len() as usize);
    let mut chunk = [0; 65536];
    loop {
        check(cancel)?;
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) if data.len() + n > MAX_SOURCE => return Err(TOO_LARGE),
            Ok(n) => data.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(READ),
        }
    }
    let text = decode(data, cancel)?;
    check(cancel)?;
    Ok(text)
}

fn decode(mut data: Vec<u8>, cancel: &AtomicBool) -> Result<String, &'static str> {
    let parse = match data.as_slice() {
        [0xff, 0xfe, ..] => u16::from_le_bytes,
        [0xfe, 0xff, ..] => u16::from_be_bytes,
        _ => {
            if data.starts_with(b"\xef\xbb\xbf") {
                data.drain(..3);
            }
            if data.len() > LIMIT {
                return Err(TOO_LARGE);
            }
            return String::from_utf8(data).map_err(|_| ENCODING);
        }
    };
    if !data.len().is_multiple_of(2) {
        return Err(ENCODING);
    }
    let units = data[2..].chunks_exact(2).map(|p| parse([p[0], p[1]]));
    let mut text = String::with_capacity(units.len());
    for (i, ch) in char::decode_utf16(units).enumerate() {
        if i.is_multiple_of(16_384) {
            check(cancel)?;
        }
        let ch = ch.map_err(|_| ENCODING)?;
        if text.len() + ch.len_utf8() > LIMIT {
            return Err(TOO_LARGE);
        }
        text.push(ch);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_ops::CANCELLED;

    #[test]
    fn only_known_extensions_change_the_format() {
        for (name, fmt) in [
            ("project.v2.TXT", "text"),
            ("Журнал.LOG", "text"),
            (".csv", "csv"),
            ("x.Tsv", "tsv"),
            ("x.JSON", "json"),
            ("x.jsonl", "jsonl"),
            ("x.NDJSON", "jsonl"),
            ("x.js", "javascript"),
            ("x.MJS", "javascript"),
            ("x.cjs", "javascript"),
            ("x.ts", "typescript"),
            ("x.py", "python"),
            ("x.sql", "sql"),
            ("x.html", "html"),
            ("x.htm", "html"),
            ("x.css", "css"),
        ] {
            assert_eq!(guess_format(Path::new(name)), Some(fmt));
        }
        for name in ["README", "dir.py/file", "file.csv.unknown", "x.js."] {
            assert_eq!(guess_format(Path::new(name)), None);
        }
    }

    #[test]
    fn reads_files_strictly_without_altering_endings() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("Данные.txt");
        let cancel = AtomicBool::new(false);
        let text = "море 🐋\r\n123\n\rкит";
        let utf16 = |little| {
            std::iter::once(0xfeff)
                .chain(text.encode_utf16())
                .flat_map(if little {
                    u16::to_le_bytes
                } else {
                    u16::to_be_bytes
                })
                .collect::<Vec<_>>()
        };
        for source in [
            text.as_bytes().to_vec(),
            format!("\u{feff}{text}").into_bytes(),
            utf16(true),
            utf16(false),
        ] {
            std::fs::write(&path, source).unwrap();
            assert_eq!(read_file(&path, &cancel).unwrap(), text);
        }
        for invalid in [
            vec![0xff],
            vec![0xff, 0xfe, 1],
            vec![0xfe, 0xff, 0xd8, 0],
            vec![0xfe, 0xff, 0xdc, 0],
        ] {
            assert_eq!(decode(invalid, &cancel), Err(ENCODING));
        }
        assert_eq!(read_file(temp.path(), &cancel), Err(READ));
        assert_eq!(read_file(&path, &AtomicBool::new(true)), Err(CANCELLED));
    }
}
