//! Drag state is window-local. Only the owning MapView can publish two notes.
use super::*;

pub(crate) struct PairUndo(pub bool);
impl EventEmitter<PairUndo> for Editor {}

impl Editor {
    /// The caller immediately persists the active editor after this succeeds.
    pub(crate) fn extension_append(
        &mut self,
        body: Vec<Value>,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if !self.ordinary_tab()
            || self.data.is_some()
            || self.delay_sync(cx)
            || !self.doc.extension_append(body)
        {
            return Err("Выбранная заметка недоступна");
        }
        self.moved_block(true, cx);
        Ok(())
    }

    pub(crate) fn undo_editor(&mut self, redo: bool, cx: &mut Context<Self>) {
        if let Some(event) = self.doc.replay_location(redo) {
            cx.emit(event);
        } else if self.doc.paired_peer(redo).is_some() {
            cx.emit(PairUndo(redo));
        } else {
            self.doc.undo(redo);
        }
    }

    pub(crate) fn ordinary_tab(&self) -> bool {
        !self.private
            && !self.is_quick()
            && !self.embedded
            && !self.is_canvas()
            && self.inline.is_none()
    }

    pub(crate) fn dragging_block(&self) -> Option<usize> {
        match self.drag {
            Some(Drag::Block(row, _)) => Some(row),
            _ => None,
        }
    }

    // A picture can finish loading and change row heights while the pointer
    // stays still. Respect the visible insertion line in this case.
    pub(crate) fn block_drop_position(&self, pt: Point<Pixels>) -> Option<usize> {
        if let Some((last, at)) = self.block_to
            && pt == last
            && self.viewport.contains(&pt)
            && self.ordinary_tab()
        {
            return Some(at);
        }
        self.block_target(pt)
    }

    fn block_target(&self, pt: Point<Pixels>) -> Option<usize> {
        if !self.ordinary_tab() || !self.viewport.contains(&pt) {
            return None;
        }
        let (&last, _) = self.positions.last_key_value()?;
        let at = self
            .positions
            .iter()
            .find_map(|(&i, b)| (pt.y < b.center().y).then_some(i))
            .unwrap_or(last + 1);
        (at <= self.doc.body.len()).then_some(at)
    }

    pub(crate) fn mark_block_target(&mut self, pt: Point<Pixels>, cx: &mut Context<Self>) {
        let next = self.block_target(pt);
        if next.is_some()
            && (pt.y < self.viewport.top() + px(16.) || pt.y > self.viewport.bottom() - px(16.))
        {
            let up = pt.y < self.viewport.top() + px(16.);
            self.windowed
                .scroll(&self.scroll, if up { px(16.) } else { px(-16.) });
            cx.notify();
        }
        let changed = next != self.block_to.map(|(_, at)| at);
        self.block_to = next.map(|at| (pt, at));
        if changed {
            cx.notify();
        }
    }

    // Both records have already been written into the same staged Store.
    // Avoid a second single-editor Changed event and a transient partial save.
    pub(crate) fn moved_block(&mut self, active: bool, cx: &mut Context<Self>) {
        self.clear_landing();
        self.revision = self.doc.revision();
        self.drag = None;
        self.block_to = None;
        self.marked = None;
        self.clear_destination(cx);
        self.widgets.suspend();
        self.refresh_matches(cx);
        if active {
            self.restore_scroll = None;
            self.reveal = true;
        }
        cx.notify();
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn block_grip_point(&self, row: usize) -> Point<Pixels> {
        self.positions[&row].origin + point(px(28.), px(13.))
    }
}
