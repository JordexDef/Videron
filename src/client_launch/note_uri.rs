//! A deep link names one public note in the current workspace. It cannot
//! select a workspace, open a path, run code or prompt for a note password.
use crate::{Action, Browse, FOLDERS, MapView, editor, session};
use gpui::{Context, Window};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

const PREFIX: &str = "videron://note/";
pub(super) const MAX_ID: usize = 256;
const PATH_ID: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

pub(crate) fn valid(id: &str) -> bool {
    (1..=MAX_ID).contains(&id.len())
        && !matches!(id, "." | "..")
        && id
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '~'))
}

pub(super) fn parse(uri: &str) -> Option<String> {
    let raw = uri.strip_prefix(PREFIX)?;
    if raw.len() > MAX_ID * 3 || !raw.is_ascii() {
        return None;
    }
    let id = percent_decode_str(raw).decode_utf8().ok()?;
    valid(&id).then(|| id.into_owned())
}

fn encode(id: &str) -> Option<String> {
    valid(id).then(|| format!("{PREFIX}{}", utf8_percent_encode(id, PATH_ID)))
}

impl MapView {
    pub(crate) fn copy_note_uri(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.can_connect()
            || session::pending(cx)
            || self
                .io
                .store
                .as_ref()
                .and_then(|store| store.public_note(id))
                .is_none()
        {
            return;
        }
        self.notice = Some(
            if encode(id).is_some_and(|uri| editor::write_selection(uri, None, cx)) {
                "Ссылка на заметку скопирована"
            } else {
                "Не удалось скопировать"
            },
        );
        cx.notify();
    }

    pub(crate) fn open_note_uri(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        // Never feed an external launch into an active modal, draft or route
        // editor. In those modes a normal row click can be a mutation.
        if !self.can_connect()
            || session::pending(cx)
            || self.access.menu
            || self.explorer.routes.editing()
            || self.explorer.naming.is_some()
            || self.quick.open()
            || self.archive.open
            || self.io.private.is_some()
            || self.io.device.checking
            || self.drawing.editing()
        {
            return;
        }
        let Some(store) = self.io.store.as_ref() else {
            return;
        };
        if store.protected(id) {
            self.notice = Some("Сначала разблокируйте заметку");
            cx.notify();
            return;
        }
        if store.public_note(id).is_some() {
            for (page, map) in self.maps[FOLDERS..].iter().enumerate() {
                if self.explorer.index.contains(page)
                    && let Some(i) = map.scene.nodes.iter().position(|n| n.id == id && !n.locked)
                {
                    self.act(Action::Browse(Browse::Note(page, i)), w, cx);
                    return;
                }
            }
        }
        self.notice = Some("Заметка не найдена в открытом пространстве");
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client_launch::{self, Launch, Options};
    use std::ffi::OsString;

    #[test]
    fn note_ids_are_one_bounded_opaque_segment() {
        for id in [
            "8247dadc-9702-420e-8055-a3182257c90f",
            "Пример_1.2",
            "项目~1",
        ] {
            assert_eq!(parse(&encode(id).unwrap()).as_deref(), Some(id));
        }
        for uri in [
            "file:///C:/test",
            "videron://project/a",
            "videron://note/",
            "videron://note/a?run",
            "videron://note/id#x",
            "videron://note/../a",
            "videron://note/%2e%2e",
            "videron://note/a%252Fb",
            "videron://note/x%2Fy",
            "videron://note/%5c%5cserver",
            "videron://note/%00",
            "videron://note/%FF",
            "videron://note/%",
            "videron://note/id%22%20--agent-mcp",
        ] {
            assert_eq!(parse(uri), None);
        }
        assert_eq!(parse(&format!("{PREFIX}{}", "a".repeat(MAX_ID + 1))), None);
    }

    #[test]
    fn accepts_only_the_exact_registered_invocation() {
        let parse = |args: &[&str]| client_launch::parse(args.iter().map(OsString::from));
        let flag = "--open-note-uri";
        let uri = "videron://note/abc-123";
        assert_eq!(
            parse(&[flag, uri]),
            Ok(Launch::Client(Options {
                note: Some("abc-123".into()),
                ..Default::default()
            }))
        );
        for args in [
            &[flag][..],
            &[flag, "file:///abc"],
            &["--smoke", flag, uri],
            &[flag, uri, "--agent-mcp"],
            &["--open-note-uri=videron://note/abc"],
        ] {
            assert!(parse(args).is_err());
        }
    }
}
