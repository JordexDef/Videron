//! A note's plan follows the live editor. No task body or result lives in
//! the view cache, and long plans only build controls for visible rows.
use super::*;
use videron_map::storage::{AgentRow, Store};

#[cfg(test)]
mod tests;

const PREVIEW: usize = 5;
const ROW_HEIGHT: f32 = 30.;
const STATES: [&str; 5] = ["pending", "working", "blocked", "done", "cancelled"];

pub(super) fn label(status: &str) -> &'static str {
    match status {
        "working" => "В работе",
        "blocked" => "Нужна помощь",
        "done" => "Готово",
        "cancelled" => "Отменено",
        _ => "В очереди",
    }
}
pub(super) fn tint(status: &str, p: Palette) -> u32 {
    match status {
        "working" => p.outline[1],
        "blocked" => p.search,
        "done" => p.outline[2],
        _ => p.muted,
    }
}
fn rank(status: &str) -> u8 {
    match status {
        "blocked" => 0,
        "working" => 1,
        "pending" => 2,
        "done" => 3,
        _ => 4,
    }
}
fn display(title: &str) -> SharedString {
    if title.trim().is_empty() {
        tr("Без названия")
    } else {
        title.to_owned().into()
    }
}

#[derive(Clone)]
struct Item {
    id: SharedString,
    root: SharedString,
    key: SharedString,
    title: SharedString,
    status: &'static str,
    weight: f64,
}
impl Item {
    fn new(t: AgentRow<'_>) -> Self {
        Self {
            id: t.id.to_owned().into(),
            root: t.root.to_owned().into(),
            key: t.key.to_owned().into(),
            title: display(t.title),
            status: STATES
                .into_iter()
                .find(|s| *s == t.status)
                .expect("validated task"),
            weight: t.weight,
        }
    }
}

#[derive(Default)]
struct Summary {
    active: usize,
    done: usize,
    ratio: f64,
    weighted: bool,
}
impl Summary {
    fn count(&self) -> usize {
        self.active + self.done
    }
    fn percent(&self) -> usize {
        if self.active == 0 && self.done > 0 {
            100
        } else {
            ((self.ratio * 100.).round() as usize).min(99)
        }
    }
}

#[derive(Default)]
pub(super) struct Plan {
    note: String,
    revision: Option<u64>,
    own: Option<(Item, SharedString)>,
    rows: Vec<Item>,
    summary: Summary,
    folded: bool,
    more: bool,
    closed: bool,
    result: Option<bool>,
    chooser: Option<SharedString>,
    scroll: UniformListScrollHandle,
}
impl Plan {
    pub fn dismiss_picker(&mut self) -> bool {
        self.chooser.take().is_some()
    }
    fn showing(&self) -> bool {
        self.own.is_some() || !self.rows.is_empty()
    }
    fn find(&self, id: &str) -> Option<&Item> {
        self.own
            .as_ref()
            .map(|(r, _)| r)
            .filter(|r| r.id.as_ref() == id)
            .or_else(|| self.rows.iter().find(|r| r.id.as_ref() == id))
    }
    fn sync(&mut self, store: &Store, id: &str) {
        let version = store.metrics_revision();
        if self.note != id {
            *self = Self {
                note: id.into(),
                ..Default::default()
            };
        } else if self.revision == Some(version) {
            return;
        }
        self.revision = Some(version);
        self.own = store
            .agent_parent(id)
            .map(|(task, title)| (Item::new(task), display(title)));
        self.rows.clear();
        self.rows.extend(store.idea_tasks(id).map(Item::new));
        self.rows.sort_by_key(|r| rank(r.status));
        if self
            .chooser
            .as_ref()
            .is_some_and(|id| self.find(id).is_none())
        {
            self.chooser = None
        }
        let mut summary = Summary::default();
        let (mut complete, mut total) = (0., 0.);
        for row in &self.rows {
            if row.status == "cancelled" {
                continue;
            }
            if row.status == "done" {
                summary.done += 1;
                complete += row.weight;
            } else {
                summary.active += 1;
            }
            total += row.weight;
            summary.weighted |= row.weight != self.rows[0].weight;
        }
        if total > 0. {
            summary.ratio = (complete / total).clamp(0., 1.);
        }
        self.summary = summary;
    }
    fn active_rows(&self) -> usize {
        self.summary
            .active
            .min(if self.more { usize::MAX } else { PREVIEW })
    }
    fn visible(&self) -> usize {
        self.active_rows()
            + if self.closed {
                self.rows.len() - self.summary.active
            } else {
                0
            }
    }
    fn row_index(&self, pos: usize) -> usize {
        if pos < self.active_rows() {
            pos
        } else {
            pos + self.summary.active - self.active_rows()
        }
    }
}

#[derive(Clone)]
enum Action {
    Fold,
    More,
    Closed,
    Result(bool),
    Open(SharedString),
    Pick(SharedString),
    Change(Item, &'static str),
}

impl MapView {
    pub(super) fn sync_idea(&mut self, cx: &App) {
        if let (Some(editor), Some(store)) = (&self.editors.current, &self.io.store)
            && self.archive.version.is_none()
            && !editor.read(cx).private
            && let Some(id) = self.preview_id()
            && id == editor.read(cx).id
        {
            if self.idea.note != id || self.idea.revision != Some(store.metrics_revision()) {
                self.idea.sync(store, &editor.read(cx).id);
            }
        } else if self.idea.revision.is_some() {
            self.idea = Default::default();
        }
    }

    fn idea_act(&mut self, action: &Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.io.blocked()
            || self.shielded()
            || self.access.menu
            || (self.access.writing && !self.io.auto.running)
            || session::pending(cx)
            || self.archive.version.is_some()
            || self.preview_id() != Some(self.idea.note.as_str())
            || self.editors.current.is_none()
        {
            return;
        }
        let prior = self.idea.chooser.take();
        match action {
            Action::Fold => self.idea.folded = !self.idea.folded,
            Action::More => {
                self.idea.more = !self.idea.more;
                self.idea.scroll.scroll_to_item(0, ScrollStrategy::Top);
            }
            Action::Closed => {
                self.idea.closed = !self.idea.closed;
                self.idea.folded = false;
                let start = if self.idea.closed {
                    self.idea.active_rows()
                } else {
                    0
                };
                self.idea
                    .scroll
                    .scroll_to_item(start, ScrollStrategy::Nearest);
            }
            Action::Result(open) => self.idea.result = Some(*open),
            Action::Open(id) => {
                self.commit_data_cell(cx);
                let Some(store) = &self.io.store else { return };
                let parent = store
                    .agent_parent(&self.idea.note)
                    .is_some_and(|(t, _)| t.root == id.as_ref());
                let child = store
                    .agent_parent(id)
                    .is_some_and(|(t, _)| t.root == self.idea.note);
                if parent || child {
                    self.open_target(id, w, cx);
                }
            }
            Action::Pick(id) => {
                if prior.as_ref() != Some(id) {
                    self.idea.chooser = Some(id.clone());
                }
            }
            Action::Change(item, next) => {
                self.commit_data_cell(cx);
                let Some(store) = &mut self.io.store else {
                    return;
                };
                if item.id.as_ref() != self.idea.note && item.root.as_ref() != self.idea.note {
                    return;
                }
                match store.set_agent_status(&item.id, &item.root, &item.key, item.status, next) {
                    Ok(true) => {
                        self.refresh_open_tasks();
                        self.notice = None;
                        self.schedule_save(cx);
                    }
                    Ok(false) => {}
                    Err(err) => self.notice = Some(err),
                }
            }
        }
        cx.notify();
    }
}

fn action(
    id: &'static str,
    index: Option<usize>,
    action: Action,
    p: Palette,
    cx: &mut Context<MapView>,
) -> crate::session_panel::Control {
    let key = match index {
        Some(i) => ElementId::from((id, i)),
        None => ElementId::from(id),
    };
    let button = session_panel::control(key, p, false)
        .h(px(26.))
        .gap_1()
        .px_1()
        .on_mouse_down(MouseButton::Left, |_, w, cx| {
            w.prevent_default();
            cx.stop_propagation();
        })
        .on_click(cx.listener(move |v, _, w, cx| v.idea_act(&action, w, cx)));
    #[cfg(feature = "screenshots")]
    let button = crate::library_checks::watch_filter(
        button.relative(),
        index.map_or_else(|| id.to_string(), |i| format!("{id}-{i}")),
    );
    button
}
fn line() -> Div {
    div()
        .flex()
        .min_w_0()
        .items_center()
        .gap_2()
        .h(px(ROW_HEIGHT))
        .flex_shrink_0()
}
fn arrow(open: bool, p: Palette) -> Div {
    div()
        .text_color(rgb(p.muted))
        .w(px(12.))
        .child(if open { "⌄" } else { "›" })
}

fn row(item: &Item, i: usize, p: Palette, cx: &mut Context<MapView>) -> Div {
    let status = item.status;
    let (mark, tip, next) = match status {
        "done" => ("✓", "Вернуть в очередь", "pending"),
        "cancelled" => ("↶", "Вернуть в очередь", "pending"),
        _ => ("", "Отметить выполненной", "done"),
    };
    let tick = div()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .size(px(15.))
        .rounded_sm()
        .border_1()
        .border_color(rgb(if mark.is_empty() {
            p.muted
        } else {
            tint(status, p)
        }))
        .text_color(rgb(tint(status, p)))
        .child(mark);
    line()
        .w_full()
        .px_1()
        .child(
            action(
                "idea-check",
                Some(i),
                Action::Change(item.clone(), next),
                p,
                cx,
            )
            .w(px(26.))
            .child(tick)
            .tooltip(move |_, cx| cx.new(move |_| library_tools::Hint(tip, p)).into()),
        )
        .child(
            action("idea-open", Some(i), Action::Open(item.id.clone()), p, cx)
                .flex_1()
                .min_w_0()
                .justify_start()
                .child(div().truncate().child(item.title.clone())),
        )
        .child(
            action("idea-state", Some(i), Action::Pick(item.id.clone()), p, cx)
                .text_color(rgb(tint(status, p)))
                .child(tr(label(status)))
                .child("⌄"),
        )
}

impl MapView {
    pub(super) fn idea_panel(&self, w: &Window, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let plan = &self.idea;
        if !plan.showing()
            || self
                .editors
                .current
                .as_ref()?
                .read(cx)
                .expanded_board()
                .is_some()
        {
            return None;
        }
        let width = viewport(w).x - self.sidebar(w);
        let mut inner = div().flex().flex_col().w_full().max_w(px(940.)).min_w_0();
        if let Some((task, parent)) = &plan.own {
            inner = inner.child(
                line()
                    .child(div().text_color(rgb(p.muted)).child(tr("Идея")))
                    .child(
                        action("idea-parent", None, Action::Open(task.root.clone()), p, cx)
                            .min_w_0()
                            .flex_1()
                            .justify_start()
                            .text_color(rgb(p.outline[1]))
                            .child(div().truncate().child(parent.clone()))
                            .child("↗"),
                    )
                    .child(
                        action("idea-status", None, Action::Pick(task.id.clone()), p, cx)
                            .text_color(rgb(tint(task.status, p)))
                            .child(tr(label(task.status)))
                            .child("⌄"),
                    ),
            );
            if let Some(result) = self
                .io
                .store
                .as_ref()?
                .public_note(&task.id)
                .and_then(|n| n["agentTask"]["result"].as_str())
                .filter(|s| !s.trim().is_empty())
            {
                let show = plan.result.unwrap_or_else(|| {
                    result.chars().take(321).count() <= 320 && result.lines().take(5).count() <= 4
                });
                inner = inner.child(
                    line()
                        .child(
                            action("idea-result", None, Action::Result(!show), p, cx)
                                .child(arrow(show, p))
                                .child(tr("Результат")),
                        )
                        .when(!show, |d| {
                            d.child(
                                div().flex_1().truncate().text_color(rgb(p.muted)).child(
                                    result
                                        .lines()
                                        .next()
                                        .unwrap_or("")
                                        .chars()
                                        .take(160)
                                        .collect::<String>(),
                                ),
                            )
                        }),
                );
                if show {
                    inner = inner.child(
                        div()
                            .id("idea-result-text")
                            .max_h(px(100.))
                            .overflow_y_scroll()
                            .ml_2()
                            .pl_3()
                            .py_1()
                            .border_l_2()
                            .border_color(rgb(p.outline[2]))
                            .child(result.to_owned()),
                    );
                }
            }
        }
        if let Some(task) = plan.chooser.as_ref().and_then(|id| plan.find(id)) {
            inner = inner.child(
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .py_1()
                    .flex_wrap()
                    .child(
                        div()
                            .text_color(rgb(p.muted))
                            .max_w(px(175.))
                            .truncate()
                            .child(task.title.clone()),
                    )
                    .children(STATES.into_iter().enumerate().map(|(i, next)| {
                        action(
                            "idea-option",
                            Some(i),
                            Action::Change(task.clone(), next),
                            p,
                            cx,
                        )
                        .text_color(rgb(tint(next, p)))
                        .when(next == task.status, |d| d.bg(rgb(p.active)))
                        .child(tr(label(next)))
                    }))
                    .child(
                        action(
                            "idea-close-status",
                            None,
                            Action::Pick(task.id.clone()),
                            p,
                            cx,
                        )
                        .child("×"),
                    ),
            );
        }
        if !plan.rows.is_empty() {
            let summary = &plan.summary;
            let closed = plan.rows.len() - summary.active;
            let count = summary.count();
            let text = if count == 0 {
                tr_owned("Все задачи отменены")
            } else if width < 620. {
                format!("{} / {}", summary.done, count)
            } else {
                tr_format(
                    "Готово: {done} из {total}",
                    &[
                        ("done", &summary.done.to_string()),
                        ("total", &count.to_string()),
                    ],
                )
            };
            let percent = format!("{}%", summary.percent());
            let effort = if summary.weighted && width > 660. {
                tr_format("По объёму: {percent}", &[("percent", &percent)])
            } else {
                percent
            };
            inner = inner.child(
                line()
                    .child(
                        action("idea-toggle", None, Action::Fold, p, cx)
                            .child(arrow(!plan.folded, p))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("Подзадачи")),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(p.muted))
                            .child(text),
                    )
                    .when(count != 0, |d| {
                        d.child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .max_w(px(176.))
                                .h(px(5.))
                                .rounded_md()
                                .bg(rgb(p.line))
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_md()
                                        .w(relative(summary.ratio as f32))
                                        .bg(rgb(p.outline[2])),
                                ),
                        )
                        .child(div().text_color(rgb(p.outline[2])).child(effort))
                    })
                    .child(div().flex_1())
                    .when(closed > 0, |d| {
                        d.child(
                            action("idea-closed", None, Action::Closed, p, cx)
                                .text_color(rgb(p.muted))
                                .child(arrow(!plan.folded && plan.closed, p))
                                .child(format!("{} · {closed}", tr("Закрытые"))),
                        )
                    }),
            );
            if !plan.folded {
                let count = plan.visible();
                if count > 0 {
                    let source = cx.entity();
                    let list = uniform_list("idea-rows", count, move |range, _, cx| {
                        source.update(cx, |v, cx| {
                            range
                                .filter_map(|pos| {
                                    let i = v.idea.row_index(pos);
                                    Some(row(v.idea.rows.get(i)?, i, p, cx))
                                })
                                .collect::<Vec<_>>()
                        })
                    })
                    .track_scroll(&plan.scroll)
                    .h(px(
                        (count as f32 * ROW_HEIGHT).min((viewport(w).y * 0.25).clamp(60., 180.))
                    ))
                    .w_full();
                    inner = inner.child(list);
                }
                if summary.active > PREVIEW {
                    let name = if plan.more {
                        tr_owned("Показать меньше")
                    } else {
                        format!("{} · {}", tr("Показать ещё"), summary.active - PREVIEW)
                    };
                    inner = inner.child(
                        line().child(
                            action("idea-more", None, Action::More, p, cx)
                                .text_color(rgb(p.muted))
                                .child(name),
                        ),
                    );
                }
            }
        }
        Some(
            div()
                .flex()
                .justify_center()
                .text_size(px(13.))
                .text_color(rgb(p.text))
                .bg(rgb(p.panel))
                .border_b_1()
                .border_color(rgb(p.line))
                .py_1()
                .px_4()
                .flex_shrink_0()
                .child(inner),
        )
    }
}
