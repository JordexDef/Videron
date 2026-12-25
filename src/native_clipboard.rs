//! Clipboard transports for the text editor. HTML remains inert data and is
//! passed to the existing prose-only fragment parser, never to a web view.
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod x11;

#[cfg(target_os = "macos")]
pub(crate) use macos::{read, write, write_plain};
#[cfg(target_os = "linux")]
pub(crate) use x11::{read, write, write_plain};

#[cfg(target_os = "linux")]
pub(crate) fn supported(cx: &gpui::App) -> bool {
    // Do not access a possibly unrelated X display from a native Wayland session.
    cx.compositor_name() == "X11"
}

#[cfg(target_os = "macos")]
pub(crate) fn supported(_: &gpui::App) -> bool {
    true
}

fn decode(bytes: &[u8], limit: usize) -> Option<String> {
    if bytes.is_empty() || bytes.len() > limit {
        return None;
    }
    let mut text = if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        if !bytes.len().is_multiple_of(2) {
            return None;
        }
        let little = bytes[0] == 0xff;
        let units = bytes[2..].chunks_exact(2).map(|c| {
            if little {
                u16::from_le_bytes([c[0], c[1]])
            } else {
                u16::from_be_bytes([c[0], c[1]])
            }
        });
        char::decode_utf16(units)
            .collect::<Result<String, _>>()
            .ok()?
    } else {
        std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
            .ok()?
            .to_owned()
    };
    if text.ends_with('\0') {
        text.pop();
    }
    (!text.is_empty() && !text.contains('\0') && text.len() <= limit).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_html_reads_unicode_without_accepting_truncation_or_overflow() {
        let s = "<b>Тест 🌍</b>";
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(decode(&bytes, 64).unwrap(), s);
        assert!(decode(&bytes, bytes.len() - 1).is_none());
        assert!(decode(&bytes[..bytes.len() - 1], 64).is_none());
        assert_eq!(decode(b"\xef\xbb\xbfword\0", 16).unwrap(), "word");
        for bad in [
            &b"not\0safe"[..],
            &[0xff, 0xfe, 0x0, 0xd8],
            &[0xfe, 0xff, 0xd8, 0x0],
            &[0xc0, 0x80],
        ] {
            assert!(decode(bad, 64).is_none());
        }
    }
}
