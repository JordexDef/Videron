//! Convert to native UTF-16 in the worker. The UI only validates the
//! clipboard generation and publishes the completed buffers.
use super::Result;
use clipboard_win::{
    Clipboard, Setter,
    formats::{CF_UNICODETEXT, Html},
    raw, seq_num,
};
use std::num::NonZeroU32;

pub fn generation() -> Option<NonZeroU32> {
    seq_num()
}

pub struct NativeText(Vec<u8>);

pub fn encode(text: &str) -> NativeText {
    let mut buffer = Vec::with_capacity(text.len() * 2 + 2);
    let mut cr = false;
    for unit in text.encode_utf16() {
        if unit == 10 && !cr {
            buffer.extend_from_slice(&[13, 0]);
        }
        cr = unit == 13;
        buffer.extend_from_slice(&unit.to_le_bytes());
    }
    buffer.extend_from_slice(&[0, 0]);
    NativeText(buffer)
}

pub fn publish(
    text: &NativeText,
    html: Option<&str>,
    expected: Option<NonZeroU32>,
) -> Result<bool> {
    const FAILED: &str = "Буфер обмена недоступен. Повторите копирование";
    let _clipboard = Clipboard::new_attempts(5).map_err(|_| FAILED)?;
    if expected != generation() {
        return Err("Буфер обмена уже изменился. Повторите копирование");
    }
    raw::set(CF_UNICODETEXT, &text.0).map_err(|_| FAILED)?;
    Ok(html.is_some_and(|html| {
        Html::new().is_some_and(|format| format.write_clipboard(&html).is_ok())
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn native_line_endings_non_bmp_and_terminator() {
        let input = "🌊\r\nБилет\n行";
        let expected = "🌊\r\nБилет\r\n行\0";
        let bytes: Vec<u8> = expected.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(super::encode(input).0, bytes);
    }
}
