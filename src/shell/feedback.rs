//! Transient feedback and persistent undo conflicts. Only the matching notice can expire.
use super::*;

impl MapView {
    pub(super) fn update_notice(
        &mut self,
        classic: bool,
        cx: &mut Context<Self>,
    ) -> Option<board::UndoConflict> {
        let stale_undo = self.board.undo_conflict().filter(|_| {
            self.idx >= FOLDERS
                && self.notice == Some(note_delete::STALE_UNDO)
                && self.io.auto.error.is_none()
        });
        if !classic || self.notice.is_none() {
            self.library.toast = None;
            self.library.toast_timer = None;
        } else if self.library.toast.map(|(msg, _)| msg) != self.notice {
            self.library.toast_timer = None;
            self.library.toast = self.notice.map(|msg| (msg, Instant::now()));
            if let Some(token) = self.library.toast
                && stale_undo.is_none()
            {
                self.library.toast_timer = Some(cx.spawn(async move |view, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(4))
                        .await;
                    let _ = view.update(cx, |v, cx| {
                        if can_expire(v.library.toast, v.notice, token) {
                            v.notice = None;
                            v.library.toast = None;
                            v.library.toast_timer = None;
                            cx.notify();
                        }
                    });
                }));
            }
        }

        stale_undo
    }

    pub(super) fn notice_panel(
        &self,
        msg: &'static str,
        stale_undo: Option<board::UndoConflict>,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        // Only transient messages ease in. Errors and undo actions stay
        // immediately readable and never move away from the pointer.
        let undo_move = msg == "Выделение перемещено" && self.board.can_undo();
        let enter = self
            .library
            .toast
            .filter(|(text, _)| {
                *text == msg
                    && self.io.auto.error.is_none()
                    && stale_undo.is_none()
                    && !undo_move
                    && msg != note_delete::REMOVED
                    && !self.reduced_motion(cx)
            })
            .map_or(1., |(_, since)| library_panel::phase(Some(since), 0.15, w));
        div()
            .opacity(0.7 + 0.3 * enter)
            .absolute()
            .left(px(self.sidebar(w)))
            .right_0()
            .bottom(px(6. * (enter - 1.)
                + if let Some(dock) = self.note_dock {
                    dock.clearance.max(72.)
                } else if !self.explorer.selection.is_empty() && self.map_size(w).x < 820. {
                    122.
                } else {
                    72.
                }))
            .flex()
            .justify_center()
            .child(
                crate::surfaces::toolbar(pal)
                    .when(stale_undo.is_some() || undo_move, |panel| {
                        panel
                            .occlude()
                            .when(self.map_size(w).x < 390., |p| p.flex_col())
                    })
                    .max_w(px((self.map_size(w).x - 24.).clamp(120., 480.)))
                    .px_3()
                    .py_2()
                    .text_size(px(13.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().min_w_0().child(if msg == note_delete::REMOVED {
                        self.board.history_deleted_ids(false).map_or_else(
                            || crate::tr_owned(msg),
                            |ids| {
                                crate::tr_format(
                                    "Удалено заметок · {count}",
                                    &[("count", &ids.len().to_string())],
                                )
                            },
                        )
                    } else {
                        crate::tr_owned(msg)
                    }))
                    .when_some(stale_undo, |row, conflict| {
                        row.child(div().flex_none().child(button(
                            "skip-stale-undo",
                            "Пропустить шаг",
                            Action::SkipStaleUndo(conflict),
                            true,
                            pal,
                            cx,
                        )))
                    })
                    .when(undo_move, |row| {
                        let undo =
                            button("undo-move", "Отменить", Action::Undo(false), true, pal, cx);
                        #[cfg(feature = "screenshots")]
                        let undo =
                            crate::library_checks::watch_filter(undo.relative(), "undo-move");
                        row.child(undo)
                    })
                    .when(
                        msg == note_delete::REMOVED
                            && self.board.history_deleted_ids(false).is_some(),
                        |row| {
                            row.child(button(
                                "undo-delete",
                                "Отменить",
                                Action::Undo(false),
                                true,
                                pal,
                                cx,
                            ))
                        },
                    ),
            )
    }
}

fn can_expire(
    current: Option<(&'static str, Instant)>,
    message: Option<&'static str>,
    pending: (&'static str, Instant),
) -> bool {
    current == Some(pending) && message == Some(pending.0)
}

#[cfg(test)]
mod tests {
    use super::{Instant, can_expire};
    #[test]
    fn old_timer_cannot_dismiss_a_replaced_or_reissued_notice() {
        let start = Instant::now();
        let old = ("first", start);
        let fresh = ("first", start + std::time::Duration::from_secs(2));
        assert!(can_expire(Some(old), Some("first"), old));
        assert!(!can_expire(Some(fresh), Some("first"), old));
        assert!(!can_expire(Some(old), Some("second"), old));
        assert!(!can_expire(None, None, old));
    }
}
