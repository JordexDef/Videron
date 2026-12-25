//! Obsidian Excalidraw uses LZ-String's six-bit alphabet, not packed Base64 bytes.
use super::{INVALID, LARGE, Result};

const MAX_ENTRIES: usize = 1 << 20;
const MAX_UNITS: usize = 16 * 1024 * 1024;

struct Bits<'a> {
    input: std::str::Chars<'a>,
    buffer: u32,
    remaining: u32,
    groups: usize,
}

impl Bits<'_> {
    fn next(&mut self) -> Option<char> {
        self.input.find(|c| !c.is_whitespace() && *c != '\u{feff}')
    }

    fn read(&mut self, width: u32) -> Result<usize> {
        // Codes are little-endian, but each alphabet character is read MSB first.
        while self.remaining < width {
            let ch = self.next().ok_or(INVALID)?;
            let value = match ch {
                'A'..='Z' => ch as u8 - b'A',
                'a'..='z' => ch as u8 - b'a' + 26,
                '0'..='9' => ch as u8 - b'0' + 52,
                '+' => 62,
                '/' => 63,
                _ => return Err(INVALID),
            };
            self.buffer |= u32::from(value.reverse_bits() >> 2) << self.remaining;
            self.remaining += 6;
            self.groups += 1;
        }
        let value = self.buffer & ((1 << width) - 1);
        self.buffer >>= width;
        self.remaining -= width;
        Ok(value as usize)
    }

    fn finish(mut self) -> Result<()> {
        if self.buffer != 0 {
            return Err(INVALID);
        }
        // The compressor flushes a final zero group at an exact six-bit boundary.
        let mut ch = self.next();
        if self.remaining == 0 && ch == Some('A') {
            self.groups += 1;
            ch = self.next();
        }
        let mut padding = 0;
        while ch == Some('=') && padding < 3 {
            padding += 1;
            ch = self.next();
        }
        if ch.is_some() || (padding > 0 && !(self.groups + padding).is_multiple_of(4)) {
            return Err(INVALID);
        }
        Ok(())
    }
}

pub(super) fn decode(source: &str, max_bytes: usize) -> Result<String> {
    let mut bits = Bits {
        input: source.chars(),
        buffer: 0,
        remaining: 0,
        groups: 0,
    };
    let limit = max_bytes.min(MAX_UNITS);
    let mut units = Vec::<u16>::new();
    // Every new phrase is a contiguous slice of the output: previous phrase
    // followed by the first code unit of this one. Store offsets, never copies.
    let mut dictionary = vec![0u32..0u32; 3];
    let mut previous = 0usize;
    loop {
        let code = bits.read(dictionary.len().ilog2() + 1)?;
        if code == 2 {
            bits.finish()?;
            break;
        }
        let start = units.len();
        if dictionary.len() + usize::from(code < 2) + usize::from(start > 0) > MAX_ENTRIES {
            return Err(LARGE);
        }
        if code < 2 {
            let literal = bits.read(if code == 0 { 8 } else { 16 })?;
            if start == limit {
                return Err(LARGE);
            }
            units.push(literal as u16);
            dictionary.push(start as u32..units.len() as u32);
        } else if code == dictionary.len() && start > 0 {
            // The one forward reference allowed by LZ-String.
            if start - previous + 1 > limit - start {
                return Err(LARGE);
            }
            units.extend_from_within(previous..start);
            units.push(units[previous]);
        } else {
            let entry = dictionary.get(code).ok_or(INVALID)?;
            if entry.len() > limit - start {
                return Err(LARGE);
            }
            units.extend_from_within(entry.start as usize..entry.end as usize);
        }
        if start > 0 {
            dictionary.push(previous as u32..start as u32 + 1);
        }
        previous = start;
    }
    drop(dictionary);
    let mut text = String::with_capacity(units.len());
    for ch in char::decode_utf16(units) {
        let ch = ch.map_err(|_| INVALID)?;
        if ch.len_utf8() > max_bytes - text.len() {
            return Err(LARGE);
        }
        text.push(ch);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_obsidian_scene_handles_surrogates_and_utf8_limit() {
        // Same compressToBase64 fixture as the original desktop importer.
        let raw = "N4IgLgngDgpiBcIYA8DGBDANgSwCYCd0B3EAGhADcZ8BnbAewDsEAmcmTGAW\r\n\
                   xkbBoQBtUHgQga6LlE5lw0OIjAows5AgCMABnIQNAVnJE8YABYaW2kCZjYA5iZXwAzG3DKxgIhBArCCBBEEBCIAAEPoBiIF6AvCCA0iABgDwbgBX7IAC+ALoJQA=";
        let scene = r#"{"type":"excalidraw","version":2,"elements":[{"id":"sample","type":"text","x":10,"y":15,"width":120,"height":32,"text":"Тест сцены 🎨"}]}"#;
        assert_eq!(decode(raw, scene.len()).unwrap(), scene);
        assert_eq!(decode(raw, scene.len() - 1), Err(LARGE));
    }

    #[test]
    fn repeated_forward_references_use_bounded_output() {
        assert_eq!(decode("IY18UA==", 21).unwrap(), "a".repeat(21));
        assert_eq!(decode("IY18UA", 20), Err(LARGE));
        assert_eq!(decode("IZA=", 1).unwrap(), "a");
        assert_eq!(decode("Q===", 0).unwrap(), "");
    }

    #[test]
    fn rejects_truncation_invalid_codes_unpaired_surrogates_and_trailing_data() {
        for raw in [
            "", " ", "I", "IZ", "w", "Ibo=", "gAbQ", "IZ!=", "IZB=", "I=ZA", "IZA====", "IZAA",
            "IZA=Z",
        ] {
            assert_eq!(decode(raw, 1024), Err(INVALID), "{raw}");
        }
    }
}
