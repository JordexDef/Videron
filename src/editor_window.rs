//! Keep the document independent of the visible rows. The editor owns
//! selection and undo, the scroll container only owns the viewport.
use super::*;

impl Editor {
    fn tail(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("edit-tail")
            .cursor(CursorStyle::IBeam)
            .flex_1()
            .min_h(px(100.))
            .w_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| {
                    v.focus.focus(w, cx);
                    cx.stop_propagation();
                    if v.doc.quick_empty() {
                        return;
                    }
                    let last = v.doc.body.len() - 1;
                    if v.is_quick() {
                        // Only the explicit New entry action can grow a quick feed.
                        v.quick_handle = None;
                        v.quick_status = None;
                        v.select_to(v.target(last, true), false, w, cx);
                    } else if editable(&v.doc.body[last]) && v.doc.body[last]["type"] != "code" {
                        v.select_to(v.target(last, true), false, w, cx)
                    } else {
                        v.doc.insert_paragraph(last + 1);
                        v.changed(cx);
                    }
                }),
            )
    }

    pub(super) fn prepare_navigation(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.windowed.list.is_none() {
            return;
        }
        let row = self.doc.caret.row;
        let neighbor = match key {
            "up" => row.saturating_sub(1),
            "down" => row + 1,
            _ => row,
        };
        for i in [row, neighbor] {
            if !self.rows.contains_key(&i) && self.doc.body.get(i).is_some_and(editable) {
                let _ = self.prose(i, self.windowed.marker(i), w, cx);
            }
        }
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn caret_unmeasured(&self) -> bool {
        !self.rows.contains_key(&self.doc.caret.row) && !self.positions.is_empty()
    }

    #[cfg(feature = "screenshots")]
    pub(crate) fn visible_check(&self) -> bool {
        let c = self.doc.caret;
        self.windowed.list.is_some()
            && self.rows.len() < 200
            && self.positions.contains_key(&c.row)
            && self.rows.get(&c.row).is_some_and(|line| {
                let y = line.at(c.byte).y;
                y >= self.viewport.top() - px(1.)
                    && y + line.height <= self.viewport.bottom() + px(1.)
            })
    }

    pub(super) fn content(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let count = self.doc.body.len();
        let was_windowed = self.windowed.list.is_some();
        let quick = self.is_quick();
        if self.windowed.revision != Some(self.doc.revision()) {
            let needed = needs_window(&self.doc.body, quick);
            if needed != was_windowed && self.windowed.revision.is_some() && !self.reveal {
                self.remember_scroll();
            }
            self.windowed.update(&self.doc, quick, needed);
        }
        self.begin_reading();
        let owner = cx.entity();
        let painted_caret = self.positions.contains_key(&self.doc.caret.row);
        self.rows.clear();
        self.positions.clear();

        let view = if let Some(state) = self.windowed.list.clone() {
            if self.reveal && (!was_windowed || !painted_caret) {
                // Jump by row index, even if the rows before it have never
                // been measured. paint_row aligns the exact wrapped line.
                state.scroll_to(ListOffset {
                    item_ix: self.doc.caret.row,
                    offset_in_item: px(0.),
                });
            }
            let editor = owner.clone();
            list(state, move |row, w, cx| {
                editor.update(cx, |v, cx| {
                    if row == count {
                        return v.tail(cx).into_any_element();
                    }
                    let marker = v.windowed.marker(row);
                    let block = v.block(row, marker, w, cx);
                    div()
                        .w_full()
                        .flex()
                        .justify_center()
                        .when(row == 0, |d| d.pt(px(20.)))
                        .child(block.w(px(v.content_width() + 92.)).flex_shrink_0())
                        .into_any_element()
                })
            })
            .size_full()
            .into_any_element()
        } else {
            // Track each block directly so GPUI can locate the first visible
            // one by binary search even after a change of window width.
            let width = px(self.content_width() + 92.);
            let mut markers = (!quick).then(|| self.doc.markers().into_iter());
            div()
                .id("edit-viewport")
                .flex()
                .flex_col()
                .items_center()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .pt(px(20.))
                .on_scroll(cx.listener(|v, _, _, _| v.restore_scroll = None))
                .children((0..count).map(|row| {
                    let marker = markers
                        .as_mut()
                        .and_then(Iterator::next)
                        .unwrap_or_default();
                    self.block(row, marker, w, cx).w(width)
                }))
                .child(self.tail(cx))
                .into_any_element()
        };
        div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        let focus = owner.read(cx).focus.clone();
                        w.handle_input(&focus, ElementInputHandler::new(bounds, owner.clone()), cx);
                        owner.update(cx, |v, _| {
                            v.viewport = bounds;
                            v.align_reading(w);
                            v.windowed.hint_heights(bounds.size.width, quick);
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(view)
            .into_any_element()
    }
}

// GPUI's list indexes variable heights with a sum tree. Only rows near
// the viewport are shaped. Embedded controls retain their original scroll
// container so off-screen inputs keep focus and IME composition.
#[derive(Default)]
pub(super) struct RowWindow {
    pub(super) list: Option<ListState>,
    revision: Option<u64>,
    markers: Vec<String>,
    width: Option<Pixels>,
}

// Block count alone misses notes containing a few long code listings.
// Bound the scan by both lines and bytes, and never allocate flattened text.
// A single huge block must still be shaped intact for caret and IME positions.
fn needs_window(body: &[Value], quick: bool) -> bool {
    const ROWS: usize = 128;
    const BYTES: usize = 64 * 1024;
    if quick {
        return body.len() >= ROWS;
    }
    if body.len() < 2 || !body.iter().all(editable) {
        return false;
    }
    if body.len() >= ROWS {
        return true;
    }
    let mut remaining = ROWS - body.len();
    let mut budget = BYTES;
    for block in body {
        if block["type"] != "code" {
            continue;
        }
        let text = block["text"].as_str().unwrap_or_default();
        if text.len() >= budget {
            return true;
        }
        budget -= text.len();
        remaining -= text.match_indices('\n').take(remaining).count();
        if remaining == 0 {
            return true;
        }
    }
    false
}

impl RowWindow {
    fn marker(&self, row: usize) -> String {
        self.markers.get(row).cloned().unwrap_or_default()
    }

    fn update(&mut self, doc: &Doc, quick: bool, needed: bool) {
        self.revision = Some(doc.revision());
        let n = doc.body.len();
        if !needed {
            self.list = None;
            self.markers = Vec::new();
            self.width = None;
            return;
        }
        // Quick entries have independent headers and no list numbering.
        // Typing in one entry must not re-scan the rest of a long feed.
        if !quick {
            self.markers = doc.markers();
        }
        let state = self
            .list
            .get_or_insert_with(|| ListState::new(n + 1, ListAlignment::Top, px(360.)));
        let old = state.item_count();
        if old != n + 1 {
            // Keep the current row anchor. Items are rerendered whenever
            // they become visible, even after an undo with a different size.
            let common = old.min(n + 1);
            state.splice(common..old, n + 1 - common);
            self.width = None;
        }
    }

    fn hint_heights(&mut self, width: Pixels, quick: bool) {
        if self.width != Some(width)
            && let Some(state) = &self.list
        {
            // Resizing clears GPUI's height hints at prepaint. Supply a
            // scroll estimate afterwards, keeping exact measured heights.
            self.width = Some(width);
            let height = if quick { paint::QUICK_ROW_HEIGHT } else { 36.5 };
            state.clone().with_uniform_item_height(px(height));
        }
    }

    pub(super) fn scroll(&self, handle: &ScrollHandle, shift: Pixels) {
        if let Some(state) = &self.list {
            state.scroll_by(-shift);
        } else {
            handle.set_offset(point(px(0.), (handle.offset().y + shift).min(px(0.))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::needs_window;
    use serde_json::json;

    #[test]
    fn short_documents_with_tall_code_use_the_list_but_controls_keep_focus() {
        let p = json!({"type":"paragraph","runs":[{"text":"lead"}]});
        let code = json!({"type":"code","text":"line\n".repeat(126)});
        assert!(!needs_window(std::slice::from_ref(&code), false));
        assert!(needs_window(&[p.clone(), code.clone()], false));
        assert!(!needs_window(&[p.clone(), code.clone()], true));
        assert!(!needs_window(
            &[p.clone(), code, json!({"type":"table"})],
            false
        ));
        assert!(!needs_window(
            &[
                p.clone(),
                json!({"type":"code","text":"line\n".repeat(125)})
            ],
            false
        ));
        assert!(needs_window(
            &[p.clone(), json!({"type":"code","text":"a".repeat(65536)})],
            false
        ));
        assert!(needs_window(&vec![p; 128], true));
    }
}
