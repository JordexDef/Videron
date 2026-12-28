//! A drawing in a note gets the same tools as a standalone canvas. Child
//! undo is per gesture. The owning note sees a live block for autosave and
//! one compact undo entry for the whole visit once the canvas closes.
use super::*;
use videron_map::canvas_model::{inline_board, with_inline_board};

#[path = "editor_workbook.rs"]
mod workbook;
use workbook::Workbook;
pub(super) use workbook::arrange_sheets;

pub(super) struct Expanded {
    row: usize,
    imported: bool,
    editor: Entity<Editor>,
    workbook: Option<Workbook>,
    before: BTreeMap<usize, Value>,
    _changes: Subscription,
    _tags: Subscription,
}

impl Editor {
    pub(crate) fn expanded_board(&self) -> Option<Entity<Editor>> {
        self.inline.as_ref().map(|view| view.editor.clone())
    }

    pub(crate) fn attach_profile(&mut self, profile: Option<videron_map::profile::Profile>) {
        if self.is_canvas() {
            self.board_profile(profile);
        } else {
            self.drawing_profile = profile;
        }
    }

    pub(crate) fn supports_drawings(&self) -> bool {
        !self.embedded && !self.is_canvas()
    }

    pub(crate) fn expand_drawing(&mut self, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        if !self.supports_drawings() || self.inline.is_some() {
            return;
        }
        let Some(scene) = self.doc.body.get(row).and_then(inline_board) else {
            self.widgets.notice = Some("Этот рисунок доступен только для просмотра");
            cx.notify();
            return;
        };
        self.open_inline(row, scene, None, w, cx);
    }

    // The host supplies a fully validated, editable Excalidraw scene. Reserve
    // the end of the document without inserting anything on open.
    pub(crate) fn open_imported_scene(
        &mut self,
        scene: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.supports_drawings() && self.inline.is_none() && !self.quick && self.data.is_none() {
            self.open_inline(self.doc.body.len(), scene, None, w, cx);
        }
    }

    pub(crate) fn expand_table(
        &mut self,
        row: usize,
        sheet: usize,
        cell: (usize, usize),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        if !self.supports_drawings() || self.inline.is_some() {
            return None;
        }
        let Some((book, scene, index)) = Workbook::open(&self.doc.body, row, sheet) else {
            self.widgets.notice = Some("Эту таблицу можно редактировать только внутри заметки");
            cx.notify();
            return None;
        };
        self.open_inline(row, scene, Some(book), w, cx);
        if let Some(editor) = self.expanded_board() {
            editor.update(cx, |v, cx| v.focus_workbook_sheet(index, cell, w, cx));
        }
        Some(index)
    }

    fn open_inline(
        &mut self,
        row: usize,
        scene: Value,
        workbook: Option<Workbook>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_menu();
        self.stop_prose_drag();
        self.copy_to = None;
        self.clear_destination(cx);
        self.marked = None;
        self.reveal = false;
        self.widgets.suspend();
        let editor = cx.new(|cx| {
            let mut view = Editor::from_content(
                self.id.clone(),
                String::new(),
                Content::Board(scene),
                self.private,
                self.width,
                self.pal,
                cx,
            );
            view.workbook = workbook.is_some();
            if let Some(board) = &mut view.board {
                board.inline = !view.workbook;
            }
            view.board_profile(self.drawing_profile.clone());
            view
        });
        let changes = cx.subscribe(&editor, Self::receive_drawing);
        let tags = cx.subscribe(&editor, |_, _, event: &OpenTag, cx| cx.emit(event.clone()));
        editor.read(cx).focus.clone().focus(w, cx);
        self.inline = Some(Expanded {
            row,
            imported: row == self.doc.body.len(),
            editor,
            workbook,
            before: BTreeMap::new(),
            _changes: changes,
            _tags: tags,
        });
        cx.emit(DrawingMode);
        cx.notify();
    }

    fn receive_drawing(&mut self, editor: Entity<Editor>, _: &Changed, cx: &mut Context<Self>) {
        let Some(active) = self.inline.as_mut().filter(|v| v.editor == editor) else {
            return;
        };
        let row = active.row;
        let child = editor.read(cx);
        if active.imported {
            let scene = (!child.doc.at_initial_state()).then(|| &child.doc.body[0]["board"]);
            if !self.doc.preview_imported_scene(row, scene) {
                return;
            }
        } else if child.doc.at_initial_state() {
            // In particular, undo the format upgrade of a legacy pen stroke.
            // An empty stack after reaching the history cap is not the origin.
            for (at, original) in std::mem::take(&mut active.before) {
                self.doc.preview_drawing(at, original);
            }
        } else if let Some(book) = active.workbook.as_ref() {
            book.preview(
                &mut self.doc,
                &child.doc.body[0]["board"],
                &mut active.before,
            );
        } else {
            // Anchor the frame to the source record throughout this visit.
            let frame = active.before.get(&row).unwrap_or(&self.doc.body[row]);
            let next = with_inline_board(frame, child.doc.body[0]["board"].clone());
            let displaced = self.doc.preview_drawing(row, next);
            active.before.entry(row).or_insert(displaced);
        }
        self.changed(cx);
    }

    // Only the active row can change during an expanded drawing session.
    // Finish against the accepted row so the parent undo never records a
    // rejected gesture, including the first append to a legacy text note.
    pub(crate) fn restore_inline(&mut self, saved: &[Value], cx: &mut Context<Self>) {
        let Some(active) = self.inline.as_ref() else {
            return;
        };
        let row = active.row;
        if active.imported {
            self.doc
                .preview_imported_scene(row, saved.get(row).map(|b| &b["board"]));
        } else if let Some(block) = saved.get(row) {
            self.doc.preview_drawing(row, block.clone());
        }
        self.revision = self.doc.revision();
        self.finish_inline(cx);
    }

    pub(crate) fn finish_inline(&mut self, cx: &mut Context<Self>) {
        let Some(active) = self.inline.take() else {
            return;
        };
        active.editor.update(cx, |child, cx| {
            child.dismiss_canvas_find(true);
            child.widgets.deactivate(cx);
        });
        if active.imported {
            self.doc.finish_imported_scene(active.row);
        } else {
            self.doc.finish_drawings(active.before);
        }
        // Keep the text selection and scroll offset from before expansion.
        self.reveal = false;
        cx.emit(DrawingMode);
        cx.notify();
    }

    pub(crate) fn back_to_note(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.finish_inline(cx);
        self.focus.focus(w, cx);
    }

    pub(crate) fn deactivate(&mut self, cx: &mut Context<Self>) {
        // A cached editor can outlive the tab or session that opened Find.
        if self.menu == Some(Menu::Find) {
            self.close_menu();
        }
        self.stop_prose_drag();
        self.dismiss_canvas_find(true);
        self.code_feedback = None;
        if let Some(data) = &self.data {
            data.update(cx, |v, cx| v.leave(cx));
            return;
        }
        self.finish_inline(cx);
        self.clear_destination(cx);
        self.reveal = false;
        self.clear_board_destination();
        self.remember_scroll();
        self.widgets.deactivate(cx);
    }
}
