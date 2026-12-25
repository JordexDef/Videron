//! Dragging selected prose copies a rich fragment. The handle moves an
//! entire block, but only after a valid release. No OS clipboard involved.
use super::*;
use std::time::{Duration, Instant};

const DWELL: Duration = Duration::from_millis(500);

struct Hover {
    slot: usize,
    started: Instant,
    _task: Task<()>,
}

struct Block {
    source: String,
    revision: u64,
    row: usize,
}

enum Payload {
    Block(Block),
    Text(editor_doc::Fragment),
}

#[derive(Default)]
pub(super) struct Transfer {
    hover: Option<Hover>,
    pending: Option<(SharedString, Payload)>,
    // Capture on entering a tab. An outside release can clear the editor's
    // local drag before the window receives the same mouse-up event.
    armed: Option<(SharedString, Block)>,
}

impl Transfer {
    pub fn over(&self, i: usize) -> bool {
        self.hover.as_ref().is_some_and(|h| h.slot == i)
    }
    // Rendering and activation share one clock even if the first paint is late.
    pub fn progress(&self, slot: usize, now: Instant) -> Option<f32> {
        let h = self.hover.as_ref().filter(|h| h.slot == slot)?;
        Some(dwell_fraction(now.saturating_duration_since(h.started)))
    }
    pub fn active(&self) -> bool {
        self.pending.is_some() || self.hover.is_some()
    }
    pub fn moving_block(&self) -> bool {
        self.armed.is_some() || matches!(self.pending, Some((_, Payload::Block(_))))
    }
}
impl MapView {
    pub(super) fn cancel_tab_copy(&mut self, cx: &mut Context<Self>) {
        if !self.explorer.transfer.active() {
            return;
        }
        self.explorer.transfer = Transfer::default();
        if let Some(ed) = self.editors.current.as_ref() {
            ed.update(cx, |v, cx| v.finish_tab_drag(cx));
        }
        cx.notify();
    }
    fn hovered_tab(&self, pt: Point<Pixels>) -> Option<usize> {
        let scroll = &self.explorer.tab_scroll;
        if !scroll.bounds().contains(&pt) {
            return None;
        }
        (0..self.explorer.tabs.len()).find(|&i| {
            scroll
                .bounds_for_item(i)
                .is_some_and(|b| b.contains(&(pt - scroll.offset())))
        })
    }

    fn tab_drag_blocked(&self, cx: &App) -> bool {
        self.io.blocked()
            || self.shielded()
            || session::pending(cx)
            || self.access.menu
            || self.search.open
            || self.tasks.open
            || self.archive.open
            || self.archive.version.is_some()
    }

    pub(super) fn tab_copy_motion(
        &mut self,
        e: &MouseMoveEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !e.dragging() || self.tab_drag_blocked(cx) {
            self.cancel_tab_copy(cx);
            return;
        }
        let Some(ed) = self.editors.current.as_ref() else {
            return;
        };
        if let Some((id, payload)) = &self.explorer.transfer.pending {
            if ed.read(cx).id != id.as_ref() {
                self.cancel_tab_copy(cx);
                return;
            }
            ed.update(cx, |v, cx| match payload {
                Payload::Text(_) => v.mark_copy_target(e.position, cx),
                Payload::Block(_) => v.mark_block_target(e.position, cx),
            });
            return;
        }
        let source = ed.read(cx);
        let row = source.dragging_block();
        if !source.dragging_text() && row.is_none() {
            return;
        }
        let Some(i) = self
            .hovered_tab(e.position)
            .filter(|i| self.active_index() != Some(*i))
        else {
            if self.explorer.transfer.hover.take().is_some() {
                self.explorer.transfer.armed = None;
                cx.notify();
            }
            return;
        };
        if self.explorer.transfer.over(i) {
            return;
        }
        self.explorer.transfer = Transfer::default();
        let tab = self.explorer.tabs[i].clone();
        let Some(store) = &self.io.store else {
            return;
        };
        let eligible = match &tab {
            Tab::Note(id) if source.private || store.protected(id) => {
                Err("Для защищённых заметок используйте копирование вручную")
            }
            Tab::Note(id)
                if source.ordinary_tab()
                    && store
                        .editor_note(id)
                        .is_some_and(|n| n["type"] != "canvas" && n["type"] != "quick") =>
            {
                Ok(id.clone())
            }
            _ => Err("Выберите вкладку обычной заметки"),
        };
        let id = match eligible {
            Ok(id) => id,
            Err(msg) => {
                if self.notice != Some(msg) {
                    self.notice = Some(msg);
                    cx.notify();
                }
                return;
            }
        };
        self.notice = None;
        self.explorer.transfer.armed = row.map(|row| {
            (
                id.clone(),
                Block {
                    source: source.id.clone(),
                    revision: source.doc.revision(),
                    row,
                },
            )
        });
        let started = Instant::now();
        let timer = cx.background_executor().timer(DWELL);
        let task = cx.spawn_in(w, async move |view, cx| {
            timer.await;
            let _ = view.update_in(cx, |v, w, cx| {
                if !v.explorer.transfer.over(i) {
                    return;
                }
                if v.explorer.tabs.get(i) != Some(&tab) || v.tab_drag_blocked(cx) {
                    v.cancel_tab_copy(cx);
                    return;
                }
                let Some(source) = v.editors.current.as_ref() else {
                    v.cancel_tab_copy(cx);
                    return;
                };
                let ed = source.read(cx);
                let payload = if let Some((_, block)) = v.explorer.transfer.armed.take() {
                    if ed.dragging_block() != Some(block.row)
                        || ed.id != block.source
                        || ed.doc.revision() != block.revision
                    {
                        v.cancel_tab_copy(cx);
                        return;
                    }
                    Payload::Block(block)
                } else if ed.dragging_text() {
                    let Some(part) = ed.doc.fragment() else {
                        v.cancel_tab_copy(cx);
                        v.notice = Some("Можно скопировать только выделенный текст");
                        cx.notify();
                        return;
                    };
                    Payload::Text(part)
                } else {
                    v.cancel_tab_copy(cx);
                    return;
                };
                source.update(cx, |s, cx| s.finish_tab_drag(cx));
                v.explorer.transfer.pending = Some((id, payload));
                v.explorer.transfer.hover = None;
                v.act(Action::Browse(Browse::OpenTab(i)), w, cx);
            });
        });
        self.explorer.transfer.hover = Some(Hover {
            slot: i,
            started,
            _task: task,
        });
        cx.notify();
    }

    pub(super) fn drop_tab_copy(
        &mut self,
        pt: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let t = std::mem::take(&mut self.explorer.transfer);
        if !t.active() {
            return false;
        }
        cx.notify();
        if self.tab_drag_blocked(cx) {
            return true;
        }
        let tab = self.hovered_tab(pt);
        let (id, payload) = if let Some(pending) = t.pending {
            pending
        } else if let Some((id, block)) = t.armed {
            let Some(i) =
                tab.filter(|&i| self.explorer.tabs.get(i) == Some(&Tab::Note(id.clone())))
            else {
                return false;
            };
            if self
                .editors
                .current
                .as_ref()
                .is_none_or(|ed| ed.read(cx).id != block.source)
            {
                return true;
            }
            self.act(Action::Browse(Browse::OpenTab(i)), w, cx);
            self.sync_editor(w, if self.dark(w) { DARK } else { LIGHT }, cx);
            (id, Payload::Block(block))
        } else {
            return false;
        };
        let Some(ed) = self
            .editors
            .current
            .as_ref()
            .filter(|ed| ed.read(cx).id == id.as_ref())
        else {
            return true;
        };
        match payload {
            Payload::Text(part) => {
                if !ed.update(cx, |v, cx| v.accept_copy(pt, part, w, cx)) {
                    self.notice = Some("Чтобы вставить копию, отпустите текст над абзацем");
                }
            }
            Payload::Block(block) => {
                let append = tab.is_some_and(|i| self.explorer.tabs.get(i) == Some(&Tab::Note(id)));
                let at = ed.update(cx, |v, cx| {
                    let at = if append {
                        Some(v.doc.body.len())
                    } else {
                        v.block_drop_position(pt)
                    };
                    v.finish_tab_drag(cx);
                    at
                });
                if let Some(at) = at {
                    self.move_from_tab(&block.source, block.row, block.revision, at, w, cx);
                } else {
                    self.notice = Some("Перенос отменён. Блок остался в исходной заметке");
                }
            }
        }
        true
    }
}

fn dwell_fraction(elapsed: Duration) -> f32 {
    (elapsed.as_secs_f32() / DWELL.as_secs_f32()).min(1.)
}

#[cfg(test)]
mod timing {
    use super::{Duration, dwell_fraction};

    #[test]
    fn tab_dwell_starts_at_hover_and_fills_at_500_ms() {
        for (ms, width) in [(0, 0.), (125, 0.25), (250, 0.5), (500, 1.), (750, 1.)] {
            assert_eq!(dwell_fraction(Duration::from_millis(ms)), width);
        }
    }
}
