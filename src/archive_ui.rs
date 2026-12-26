//! Workspace snapshots are opened as independent views. The local map edit
//! journal is untouched, even if a revision is incomplete or fails to load.
use super::*;
use videron_map::{
    legacy_history::{History, List, Revision},
    legacy_workspace,
};
use workspace_file::Opened;

#[derive(Default)]
pub(super) struct Archive {
    pub source: Option<Result<History, &'static str>>,
    pub version: Option<String>,
    pub open: bool,
    pub list: Option<List>,
    pub error: Option<&'static str>,
    pub cursor: usize,
    scroll: UniformListScrollHandle,
    serial: u64,
}

impl Archive {
    pub fn reset_for_document(&mut self, source: videron_map::storage::Archive) {
        *self = Self {
            serial: self.serial + 1,
            source,
            ..Self::default()
        };
    }
}

pub(super) fn snapshot(history: History, r: Revision) -> Result<Opened, &'static str> {
    let json = history.read(&r)?;
    let file = legacy_workspace::read(&json)?;
    Ok(Opened {
        file,
        history: None,
        store: None,
        revision: Some(crate::tr_format(
            "Версия {version} · В памяти",
            &[("version", &r.id[..8])],
        )),
    })
}

impl MapView {
    pub(super) fn toggle_versions(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.archive.source.clone() else {
            return;
        };
        let archive = &mut self.archive;
        archive.open = !archive.open;
        archive.serial += 1;
        if !archive.open {
            return;
        }
        archive.list = None;
        archive.cursor = 0;
        archive.scroll = Default::default();
        archive.error = None;
        let serial = archive.serial;
        let job = cx.background_spawn(async move { source?.list() });
        cx.spawn(async move |view, cx| {
            let list = job.await;
            let _ = view.update(cx, |v, cx| {
                if v.archive.serial == serial && v.archive.open {
                    match list {
                        Ok(list) => v.archive.list = Some(list),
                        Err(msg) => v.archive.error = Some(msg),
                    }
                    cx.notify();
                }
            });
        })
        .detach()
    }
    fn open_revision(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(Ok(source)) = self.archive.source.clone() else {
            return;
        };
        let Some(r) = self
            .archive
            .list
            .as_ref()
            .and_then(|list| list.revisions.get(i))
            .cloned()
        else {
            return;
        };
        let note = self
            .preview
            .and_then(|idx| self.scene().nodes.get(idx))
            .map(|n| n.id.clone());
        self.archive.open = false;
        self.open_source(move |_| snapshot(source, r), note, None, cx);
    }
    pub(super) fn version_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        let count = self
            .archive
            .list
            .as_ref()
            .map_or(0, |list| list.revisions.len());
        let index = self.archive.cursor;
        match k.key.as_str() {
            "escape" => return self.act(Action::Versions, w, cx),
            "enter" => return self.open_revision(index, cx),
            "up" => self.archive.cursor = index.saturating_sub(1),
            "down" if index + 1 < count => self.archive.cursor = index + 1,
            "home" => self.archive.cursor = 0,
            "end" => self.archive.cursor = count.saturating_sub(1),
            _ => return,
        }
        self.archive
            .scroll
            .scroll_to_item(self.archive.cursor, ScrollStrategy::Nearest);
        cx.notify();
    }
    pub(super) fn versions_panel(
        &self,
        w: &Window,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let archive = &self.archive;
        let count = archive.list.as_ref().map_or(0, |l| l.revisions.len());
        let warning = archive
            .error
            .or_else(|| archive.list.as_ref().and_then(|l| l.warning));
        let target = cx.entity();
        let list = uniform_list("versions", count, move |range, _, cx| {
            let v = target.read(cx);
            let Some(list) = &v.archive.list else {
                return vec![];
            };
            range
                .filter_map(|index| {
                    let r = list.revisions.get(index)?;
                    let saved = r.depth == 0;
                    let label = if saved {
                        crate::tr_owned("Последняя сохранённая")
                    } else {
                        crate::tr_format(
                            "{count} назад",
                            &[("count", &quantity(r.depth, ["шаг", "шага", "шагов"]))],
                        )
                    };
                    let mut detail = quantity(r.notes, ["заметка", "заметки", "заметок"]);
                    if !saved {
                        if r.different == 0 {
                            detail.push_str(&crate::tr("  ·  Те же заметки"))
                        } else {
                            detail.push_str(&crate::tr_format(
                                "  ·  Отличий в записях  {count}",
                                &[("count", &r.different.to_string())],
                            ))
                        }
                    }
                    if r.parents.len() == 2 {
                        detail.push_str(&crate::tr("  ·  Слияние"))
                    }
                    let target = target.clone();
                    Some(
                        div()
                            .id(("version", index))
                            .h(px(56.))
                            .w_full()
                            .flex()
                            .items_center()
                            .px_3()
                            .gap_3()
                            .rounded_md()
                            .cursor_pointer()
                            .when(v.archive.cursor == index, |d| d.bg(rgb(pal.active)))
                            .hover(move |d| d.bg(rgb(pal.hover())))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(label),
                                    )
                                    .child(
                                        div().truncate().text_color(rgb(pal.muted)).child(detail),
                                    ),
                            )
                            .child(
                                div()
                                    .text_color(rgb(pal.muted))
                                    .child(r.id[..8].to_string()),
                            )
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .text_color(rgb(pal.highlight))
                                    .child("↗"),
                            )
                            .on_click(move |_, _, cx| {
                                target.update(cx, |v, cx| v.open_revision(index, cx))
                            }),
                    )
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&archive.scroll)
        .size_full();
        let height = (count as f32 * 56.).min((viewport(w).y - 168.).clamp(72., 392.));
        let panel = div()
            .absolute()
            .top(px(HEADER - 3.))
            .left(px(26.))
            .w(px(416.))
            .p_3()
            .rounded_lg()
            .shadow_lg()
            .border_1()
            .border_color(rgb(pal.line))
            .bg(rgb(pal.panel))
            .flex()
            .flex_col()
            .gap_2()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px_1()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::tr("История пространства")),
                    )
                    .child(button(
                        "close-versions",
                        "Закрыть",
                        Action::Versions,
                        false,
                        pal,
                        cx,
                    )),
            )
            .when(count > 0, |d| {
                d.child(div().px_1().text_color(rgb(pal.muted)).child(crate::tr(
                    if self.preview.is_some() {
                        "Выберите версию, чтобы открыть заметку в отдельном окне."
                    } else {
                        "Выберите версию, чтобы открыть её в отдельном окне."
                    },
                )))
                .child(div().h(px(height)).child(list))
            })
            .when(archive.list.is_none() && warning.is_none(), |d| {
                d.child(
                    div()
                        .p_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_color(rgb(pal.muted))
                        .child(crate::activity::inline("history-progress", pal).after(150))
                        .child(crate::tr("Читаю историю…")),
                )
            })
            .when_some(warning, |d, msg| {
                d.child(div().p_2().text_color(rgb(pal.muted)).child(crate::tr(msg)))
            });
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| v.act(Action::Versions, w, cx)),
            )
            .child(panel)
            .into_any_element()
    }
}
