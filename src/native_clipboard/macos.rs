use super::decode;
use std::ffi::{c_int, c_void};

struct Read {
    limit: usize,
    result: Option<(Option<String>, String)>,
}

unsafe extern "C" {
    fn vd_pasteboard_write(
        text: *const u8,
        text_len: usize,
        html: *const u8,
        html_len: usize,
    ) -> c_int;
    fn vd_pasteboard_read(
        limit: usize,
        target: *mut c_void,
        receive: unsafe extern "C" fn(*mut c_void, *const u8, usize, *const u8, usize),
    );
}

pub(crate) fn write(text: String, html: String) -> bool {
    // SAFETY: AppKit copies both valid UTF-8 byte slices before returning.
    unsafe { vd_pasteboard_write(text.as_ptr(), text.len(), html.as_ptr(), html.len()) != 0 }
}

pub(crate) fn write_plain(text: String) -> bool {
    let text = zeroize::Zeroizing::new(text);
    // SAFETY: null explicitly requests the text-only pasteboard type.
    unsafe { vd_pasteboard_write(text.as_ptr(), text.len(), std::ptr::null(), 0) != 0 }
}

pub(crate) fn read(limit: usize) -> Option<(Option<String>, String)> {
    let mut state = Read {
        limit,
        result: None,
    };
    // SAFETY: The synchronous callback borrows only this stack-local state.
    unsafe { vd_pasteboard_read(limit, std::ptr::from_mut(&mut state).cast(), receive) }
    state.result
}

unsafe extern "C" fn receive(
    target: *mut c_void,
    text: *const u8,
    text_len: usize,
    html: *const u8,
    html_len: usize,
) {
    // SAFETY: target comes from read. Both NSData buffers stay live through this call.
    let state = unsafe { &mut *target.cast::<Read>() };
    if html.is_null() || html_len > state.limit || text_len > state.limit {
        return;
    }
    let Some(markup) = decode(
        unsafe { std::slice::from_raw_parts(html, html_len) },
        state.limit,
    ) else {
        return;
    };
    let plain = if text_len == 0 || text.is_null() {
        None
    } else {
        decode(
            unsafe { std::slice::from_raw_parts(text, text_len) },
            state.limit,
        )
    };
    state.result = Some((plain, markup));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires an AppKit session; uses only a separate named pasteboard"]
    fn macos_named_pasteboard_supports_html_and_plain_without_general_clipboard() {
        unsafe extern "C" {
            fn vd_pasteboard_fixture(
                mode: c_int,
                limit: usize,
                target: *mut c_void,
                receive: unsafe extern "C" fn(*mut c_void, *const u8, usize, *const u8, usize),
            ) -> c_int;
        }
        let probe = |mode, limit| {
            let mut state = Read {
                limit,
                result: None,
            };
            // SAFETY: the callback borrows only this stack-local test state.
            let published = unsafe {
                vd_pasteboard_fixture(mode, limit, std::ptr::from_mut(&mut state).cast(), receive)
            };
            assert_eq!(published, 1, "named pasteboard fixture failed to publish");
            state.result
        };
        assert_eq!(
            probe(0, 256),
            Some((Some("Тест".to_owned()), "<b>Тест</b>".to_owned()))
        );
        assert!(probe(0, 2).is_none()); // oversize
        assert!(probe(1, 256).is_none()); // file URL
        assert!(probe(2, 256).is_none()); // multiple items
        assert!(probe(3, 256).is_none()); // changed owner generation
    }
}
