//! One checked text-only writer for editor buttons. Never probe clipboard
//! contents or infer successful writes on platforms without acknowledgement.
use super::*;

pub(crate) const CONFIRMATION: std::time::Duration = std::time::Duration::from_millis(1400);
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Copied,
    Failed,
    #[cfg(not(windows))]
    Unconfirmed,
}

impl From<bool> for Outcome {
    fn from(success: bool) -> Self {
        if success { Self::Copied } else { Self::Failed }
    }
}

#[cfg(windows)]
fn write_plain(value: String, _: &App) -> Outcome {
    use clipboard_win::{Clipboard, Setter, Unicode};
    let text = zeroize::Zeroizing::new(value);
    let Ok(_clipboard) = Clipboard::new_attempts(5) else {
        return Outcome::Failed;
    };
    Unicode.write_clipboard(&*text).is_ok().into()
}

#[cfg(not(windows))]
fn write_plain(value: String, cx: &App) -> Outcome {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if crate::native_clipboard::supported(cx) {
        return crate::native_clipboard::write_plain(value).into();
    }
    // GPUI does not report whether e.g. Wayland granted the selection.
    // Never read the user's clipboard back to guess at a successful write.
    cx.write_to_clipboard(ClipboardItem::new_string(value));
    Outcome::Unconfirmed
}

impl Widgets {
    pub(crate) fn write_plain(&mut self, value: String, cx: &App) -> Outcome {
        // Native text formats cannot represent a NUL in the middle.
        if value.contains('\0') {
            return Outcome::Failed;
        }
        #[cfg(feature = "screenshots")]
        {
            if let Some(writer) = &mut self.plain_writer {
                return writer(&value).into();
            }
            if session::smoke(cx)
                && !(cfg!(target_os = "linux")
                    && std::env::var("VD_TEST_XCLIP").as_deref() == Ok("isolated"))
            {
                return Outcome::Failed;
            }
        }
        write_plain(value, cx)
    }
}
