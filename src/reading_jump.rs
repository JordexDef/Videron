//! A map card links to the current document. Navigation reuses the ordinary
//! tab, undo history and editor rather than building a second copy.
use super::*;

#[derive(Debug, PartialEq, Eq)]
enum Target {
    Block(usize),
    Board(Option<usize>, Option<usize>),
}

// The inline drawing renderer scrolls to the enclosing block. Standalone
// canvases can additionally position their camera on an individual object.
fn target(path: &str) -> Option<Target> {
    let mut parts = path.split('/');
    let root = parts.next()?;
    let mut index = || parts.next().map(str::parse::<usize>).transpose().ok();
    let (a, b, c) = (index()?, index()?, index()?);
    if parts.next().is_some() {
        return None;
    }
    match root {
        "body" => Some(Target::Block(a?)),
        "canvas" if c.is_none() => Some(Target::Board(a, b)),
        _ => None,
    }
}

impl MapView {
    pub(super) fn open_reading_fragment(
        &mut self,
        id: &str,
        path: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.idx < FOLDERS || self.archive.version.is_some() || self.preview.is_some() {
            return;
        }
        if self
            .io
            .store
            .as_ref()
            .and_then(|s| s.public_note(id))
            .is_none()
        {
            return;
        }
        let Some(editor) = self.open_target(id, w, cx) else {
            return;
        };
        editor.update(cx, |ed, cx| match target(path) {
            Some(Target::Block(row)) if !ed.is_canvas() => ed.jump_to_reading_block(row, w, cx),
            Some(Target::Board(object, line)) if ed.is_canvas() => {
                ed.focus_board_fragment(object, line, w, cx)
            }
            _ => {}
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Target::*, target};

    #[test]
    fn reading_paths_keep_source_indices_and_ignore_invalid_targets() {
        assert_eq!(target("body/12"), Some(Block(12)));
        assert_eq!(target("body/8/2/5"), Some(Block(8)));
        assert_eq!(target("canvas"), Some(Board(None, None)));
        assert_eq!(target("canvas/4"), Some(Board(Some(4), None)));
        assert_eq!(target("canvas/4/0"), Some(Board(Some(4), Some(0))));
        for unknown in [
            "data",
            "body",
            "body/1/",
            "canvas/-1",
            "body//2",
            "canvas/4/2/1",
        ] {
            assert_eq!(target(unknown), None);
        }
    }
}
