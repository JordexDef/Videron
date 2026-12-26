//! Quick notes share rich text input, selection, find and the document timeline.
//! A capture is submitted as one paragraph, regardless of its line count.
use super::*;
use crate::{
    library_tools::{Icon, icon},
    session_panel::filled_action,
};

fn watch<T: ParentElement>(element: T, _id: &'static str) -> T {
    #[cfg(feature = "screenshots")]
    return crate::library_checks::watch_filter(element, _id);
    #[cfg(not(feature = "screenshots"))]
    element
}

#[derive(Clone, Copy)]
pub(super) enum Status {
    Removed,
    Moved(usize, usize),
}

impl Status {
    pub(super) fn label(self) -> String {
        match self {
            Self::Removed => crate::tr_owned("Запись удалена"),
            Self::Moved(index, total) => crate::tr_format(
                "Позиция {index} из {total}",
                &[("index", &index.to_string()), ("total", &total.to_string())],
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Status;

    #[test]
    fn pending_entry_feedback_follows_the_current_interface_language() {
        let mut language = crate::language_ui::State::default();
        language.start("ru".into());
        let moved = Status::Moved(2, 4);
        assert_eq!(moved.label(), "Позиция 2 из 4");
        language.start("en".into());
        assert_eq!(moved.label(), "Position 2 of 4");
        assert_eq!(Status::Removed.label(), "Entry deleted");
    }
}

impl Editor {
    pub(crate) fn is_quick(&self) -> bool {
        self.quick
    }

    pub(crate) fn body_for_save(&self) -> &[Value] {
        if self.doc.quick_empty() {
            &[]
        } else {
            &self.doc.body
        }
    }

    pub(super) fn begin_entry(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.resume(w, cx);
        self.quick_handle = None;
        self.quick_status = None;
        cx.emit(StartEntry);
    }

    pub(super) fn entry_button(
        &self,
        first: bool,
        cx: &mut Context<Self>,
    ) -> crate::session_panel::Control {
        let p = self.pal;
        let label = if self.quick_draft {
            if self.width < 630. && !first {
                "Дописать"
            } else {
                "Продолжить черновик"
            }
        } else if first {
            "Добавить первую запись"
        } else if self.width < 560. {
            "Запись"
        } else {
            "Новая запись"
        };
        let id = if first { "entry-first" } else { "entry-new" };
        watch(
            crate::accessible_button(filled_action(id, p), id, crate::tr(label))
                .relative()
                .gap_1()
                .border_1()
                .border_color(rgb(p.line))
                .child(icon(
                    if self.quick_draft {
                        Icon::Pen
                    } else {
                        Icon::Plus
                    },
                    p.text,
                ))
                .child(crate::tr(label))
                .on_click(cx.listener(|v, _, w, cx| v.begin_entry(w, cx))),
            id,
        )
    }

    pub(super) fn quick_empty_view(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .text_color(rgb(self.pal.muted))
            .child(icon(Icon::Quick, self.pal.muted))
            .child(crate::tr("Пока нет записей"))
            .child(self.entry_button(true, cx))
    }

    // Validate the proposed document before changing the timeline. A rejected
    // save leaves the input field, caret, redo stack and old blocks intact.
    pub(crate) fn submit_entry(
        &mut self,
        block: Value,
        commit: impl FnOnce(&[Value]) -> Result<(), &'static str>,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if self.doc.quick_empty() {
            commit(std::slice::from_ref(&block))?;
        } else {
            self.doc.body.insert(0, block.clone());
            let result = commit(&self.doc.body);
            self.doc.body.remove(0);
            result?;
        }
        self.doc.quick_insert(block);
        self.quick_status = None;
        self.quick_handle = None;
        self.moved_block(true, cx);
        self.scroll.set_offset(Point::default());
        Ok(())
    }

    pub(crate) fn accept_map_entry(&mut self, block: Value, cx: &mut Context<Self>) {
        self.doc.quick_prepend_external(block);
        self.quick_handle = None;
        self.quick_status = None;
        self.moved_block(false, cx);
    }

    pub(super) fn quick_grab(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.resume(w, cx);
        self.quick_handle = Some(row);
        self.quick_status = None;
        let at = Pos { row, byte: 0 };
        self.select_to(at, false, w, cx);
        self.drag = Some(Drag::Block(row, row));
    }

    pub(super) fn quick_remove(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.doc.quick_empty() || row >= self.doc.body.len() {
            return;
        }
        self.resume(w, cx);
        self.quick_handle = None;
        self.marked = None;
        self.doc.remove(row);
        self.quick_status = Some(Status::Removed);
        self.changed(cx);
    }

    pub(super) fn quick_move(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from == to || to >= self.doc.body.len() {
            return;
        }
        self.doc.move_block(from, to);
        self.quick_handle = Some(to);
        self.quick_status = Some(Status::Moved(to + 1, self.doc.body.len()));
        self.changed(cx);
        self.landed(to, cx);
    }

    pub(super) fn quick_key(
        &mut self,
        key: &str,
        cmd: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if key == "enter" && (cmd || self.doc.quick_empty()) {
            self.begin_entry(w, cx);
            return true;
        }
        if let Some(row) = self.quick_handle {
            if !cmd {
                match key {
                    "up" | "down" => {
                        self.quick_move(
                            row,
                            if key == "up" {
                                row.saturating_sub(1)
                            } else {
                                row + 1
                            },
                            cx,
                        );
                        return true;
                    }
                    "delete" => {
                        self.quick_remove(row, w, cx);
                        return true;
                    }
                    "escape" | "enter" => {
                        self.quick_handle = None;
                        self.drag = None;
                        self.quick_status = None;
                        cx.notify();
                        return true;
                    }
                    _ => {}
                }
            }
            self.quick_handle = None;
        }
        self.quick_status = None;
        // Don't allow an empty placeholder to receive native widget commands.
        self.doc.quick_empty() && !cmd && matches!(key, "backspace" | "delete" | "tab")
    }
}
