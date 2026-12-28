//! A draft stays outside the scene until the user accepts it. This keeps
//! autosave, collisions and map undo independent of in-progress sampling.
use super::*;
use crate::{ink_text::CaptionInput, library_tools::Hint, session_panel::control};
use std::cell::Cell;
use std::sync::OnceLock;
use videron_map::{Appearance, BadgeSize, Node, Shape};

mod panel;

pub(super) fn refresh_content(node: &mut Node, record: &serde_json::Value) {
    // Summary::write already counted the full UTF-16 text plus media. Do
    // not re-scan a large note (or count the truncated preview) on each key.
    node.auto_radius = record["weight"]
        .as_u64()
        .map(|w| videron_map::content_radius(w as usize))
        .unwrap_or_else(|| videron_map::legacy_note::auto_radius(record, false));
    node.r = node.styled_radius(node.appearance);
    node.plain = record["plain"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(24576)
        .collect();
}

const COLS: usize = 9;
const MIN: u8 = Appearance::MIN_RADIUS;
const MAX: u8 = Appearance::MAX_RADIUS;

#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Center,
    Left,
    Right,
}
impl Slot {
    fn field(self, style: &mut Appearance) -> &mut Option<&'static str> {
        match self {
            Self::Center => &mut style.icon,
            Self::Left => &mut style.left_icon,
            Self::Right => &mut style.right_icon,
        }
    }
}

struct Icon {
    id: &'static str,
    ru: &'static str,
    terms: String,
}

fn normalize(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'ё' => 'е',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect()
}

// The same names and order as the two bundled Go icon packs. Index once,
// and filter only on a query or family change, never while dragging a slider.
fn icons() -> &'static [Icon] {
    static ALL: OnceLock<Vec<Icon>> = OnceLock::new();
    ALL.get_or_init(|| {
        let names: Vec<[&str; 3]> = serde_json::from_str(include_str!("../assets/icon-names.json"))
            .expect("note icon names");
        names
            .into_iter()
            .map(|[id, ru, en]| Icon {
                id,
                ru,
                terms: normalize(&format!("{ru} {en} {id}")),
            })
            .collect()
    })
}

fn filter(query: &str, pack: &str) -> Vec<&'static Icon> {
    let normalized = normalize(query);
    let words: Vec<_> = normalized.split_whitespace().collect();
    icons()
        .iter()
        .filter(|item| {
            item.id.starts_with(pack) && words.iter().all(|term| item.terms.contains(term))
        })
        .collect()
}

// Scoped to a render pass. Match the exact node in this map so another
// folder, selection or pane cannot inherit its draft. No scene or text copies.
#[derive(Clone, Copy, Default)]
pub(super) struct Preview<'a>(Option<(&'a Node, Appearance)>);

impl Preview<'_> {
    fn draft(self, node: &Node) -> Option<Appearance> {
        self.0
            .filter(|(target, _)| std::ptr::eq(*target, node))
            .map(|(_, style)| style)
    }

    pub(super) fn appearance(self, node: &Node) -> Appearance {
        self.draft(node).unwrap_or(Appearance {
            shape: node.shape,
            ..node.appearance
        })
    }

    pub(super) fn radius(self, node: &Node) -> f32 {
        self.draft(node)
            .map_or(node.r, |style| node.styled_radius(style))
    }

    /// Use type colours only for default document symbols. Never replace an
    /// explicit appearance, inherited colour or the mask of a protected note.
    pub(super) fn symbol_tint(self, node: &Node, kind: &str, pal: Palette) -> u32 {
        let style = self.appearance(node);
        if node.locked
            || style.icon.is_some()
            || style.color.is_some()
            || node
                .inherited_tint
                .is_some_and(|c| c != videron_map::legacy_note::NEUTRAL)
        {
            self.icon_tint(node, pal)
        } else {
            pal.note_color(kind)
        }
    }

    pub(super) fn icon_tint(self, node: &Node, pal: Palette) -> u32 {
        self.appearance(node)
            .color
            .or(node.inherited_tint)
            .map_or(pal.outline[node.color % pal.outline.len()], |c| {
                tab_icon::blend(c, pal.text, pal.bg == LIGHT.bg)
            })
    }

    pub(super) fn project(self, scene: &Scene, node: &Node) -> (Pos, f32) {
        (node.pos, scene.clamp_radius(node, self.radius(node)))
    }
}

pub(super) struct Dialog {
    page: usize,
    index: usize,
    id: String,
    folder: String,
    original: Appearance,
    pub style: Appearance,
    slot: Slot,
    pack: &'static str,
    pub(super) field: Entity<CaptionInput>,
    _subscription: Subscription,
    query: String,
    results: Vec<&'static Icon>,
    scroll: UniformListScrollHandle,
    cursor: Option<usize>,
    track: Rc<Cell<Bounds<Pixels>>>,
    dragging: bool,
}

impl Dialog {
    #[cfg(feature = "screenshots")]
    pub(super) fn track_bounds(&self) -> Bounds<Pixels> {
        self.track.get()
    }
    fn sample(&self, picker: Option<&color_picker::ColorEdit>) -> Appearance {
        Appearance {
            color: picker.and_then(|c| c.note_color()).or(self.style.color),
            ..self.style
        }
    }

    fn current(&self, view: &MapView) -> bool {
        view.maps.get(FOLDERS + self.page).is_some_and(|map| {
            map.id == self.folder
                && map
                    .scene
                    .nodes
                    .get(self.index)
                    .is_some_and(|n| n.id == self.id && n.appearance == self.original)
        })
    }

    fn selected(&self) -> Option<&'static str> {
        let mut style = self.style;
        *self.slot.field(&mut style)
    }

    fn refill(&mut self) {
        self.results = filter(&self.query, self.pack);
        self.cursor = None;
        let row = self
            .selected()
            .and_then(|id| self.results.iter().position(|i| i.id == id))
            .unwrap_or(0);
        self.scroll.scroll_to_item(row / COLS, ScrollStrategy::Top);
    }

    fn choose_slot(&mut self, slot: Slot, w: &mut Window, cx: &mut Context<MapView>) {
        self.slot = slot;
        self.query.clear();
        self.field
            .update(cx, |f, cx| f.set_display_value("", w, cx));
        self.pack = self
            .selected()
            .and_then(|id| id.split_once('/'))
            .map_or("", |v| v.0);
        self.refill();
    }

    fn set_icon(&mut self, id: Option<&'static str>) {
        *self.slot.field(&mut self.style) = id;
        if id.is_some() && self.slot != Slot::Center && self.style.badge_size == BadgeSize::Hidden {
            self.style.badge_size = BadgeSize::Normal;
        }
    }

    pub(super) fn pointer(&mut self, pos: Pos, held: bool, cx: &mut Context<MapView>) {
        if !self.dragging {
            return;
        }
        self.dragging = held;
        let bounds = self.track.get();
        let x = pos.x - f32::from(bounds.left());
        let next = radius_at(x, f32::from(bounds.size.width));
        if self.style.radius != Some(next) {
            self.style.radius = Some(next);
            cx.notify();
        }
    }
}

fn radius_at(x: f32, width: f32) -> u8 {
    MIN + ((x / width.max(1.)).clamp(0., 1.) * (MAX - MIN) as f32).round() as u8
}

impl MapView {
    pub(super) fn style_preview(&self) -> Preview<'_> {
        Preview(
            self.note_style
                .as_ref()
                .filter(|d| d.current(self))
                .map(|d| {
                    let node = &self.maps[FOLDERS + d.page].scene.nodes[d.index];
                    (node, d.sample(self.color_edit.as_ref()))
                }),
        )
    }

    pub(super) fn open_style(
        &mut self,
        page: usize,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shielded()
            || self.io.blocked()
            || session::pending(cx)
            || self.archive.open
            || self.access.menu
            || self.drawing.editing()
            || self.explorer.naming.is_some()
            || self.explorer.transfer.active()
            || self.archive.version.is_some()
        {
            return;
        }
        self.cancel_drag();
        self.finish_board();
        let Some(map) = self.maps.get(page + FOLDERS) else {
            return;
        };
        let Some(node) = map.scene.nodes.get(index) else {
            return;
        };
        let field = cx.new(|cx| {
            CaptionInput::single_line(String::new(), cx)
                .compact(175.)
                .placeholder("Найти значок")
        });
        let subscription = cx.observe(&field, |_, _, cx| cx.notify());
        let mut dialog = Dialog {
            page,
            index,
            id: node.id.clone(),
            folder: map.id.clone(),
            original: node.appearance,
            style: node.appearance,
            slot: Slot::Center,
            pack: "",
            query: String::new(),
            results: Vec::new(),
            field,
            _subscription: subscription,
            scroll: UniformListScrollHandle::new(),
            cursor: None,
            track: Default::default(),
            dragging: false,
        };
        dialog.refill();
        self.note_style = Some(dialog);
        self.assignment = None;
        self.stage_popup = None;
        self.tools = None;
        self.notice = None;
        self.space = false;
        self.focus.focus(w, cx);
        self.clear_hover(cx);
        cx.notify();
    }

    fn close_style(&mut self, apply: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.note_style.take() else {
            return;
        };
        self.focus.focus(w, cx);
        // Discard hit boxes laid out around a transient marker, even on Esc.
        self.label_hits.borrow_mut().clear();
        if apply {
            if !edit.current(self) {
                self.notice = Some("Заметка изменилась. Откройте настройки заново");
            } else {
                match self.board.change_appearance(
                    &mut self.maps[FOLDERS..],
                    edit.page,
                    &edit.id,
                    edit.style,
                ) {
                    Ok(true) => *self.label_hits.borrow_mut() = LabelHits::default(),
                    Ok(false) => (),
                    Err(msg) => self.notice = Some(msg),
                }
            }
        }
        cx.notify();
    }

    pub(super) fn style_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        let d = self.note_style.as_mut().unwrap();
        let key = crate::shortcuts::key(k);
        let focused = d.field.read(cx).focus_handle(cx).is_focused(w);
        match key {
            "escape" if !d.query.is_empty() => {
                d.field.update(cx, |f, cx| f.set_display_value("", w, cx));
                d.query.clear();
                d.refill();
            }
            "escape" => return self.close_style(false, w, cx),
            "tab" if focused => self.focus.focus(w, cx),
            "tab" | "f" if key == "tab" || k.modifiers.control || k.modifiers.platform => {
                d.field.update(cx, |f, cx| f.focus_and_select(w, cx))
            }
            "enter" if d.cursor.is_some() || focused => {
                if let Some(item) = d.results.get(d.cursor.unwrap_or(0)) {
                    d.set_icon(Some(item.id));
                    d.cursor = None;
                    self.focus.focus(w, cx);
                }
            }
            "enter" => return self.close_style(true, w, cx),
            "left" | "right" | "up" | "down" | "home" | "end" if !d.results.is_empty() => {
                self.focus.focus(w, cx);
                let last = d.results.len() - 1;
                let i = d.cursor.map_or(0, |n| match key {
                    "left" => n.saturating_sub(1),
                    "right" => (n + 1).min(last),
                    "up" => n.saturating_sub(COLS),
                    "down" => (n + COLS).min(last),
                    "end" => last,
                    _ => 0,
                });
                d.cursor = Some(i);
                d.scroll.scroll_to_item(i / COLS, ScrollStrategy::Nearest);
            }
            _ => return,
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Appearance, Preview, filter, icons, radius_at};

    #[test]
    fn only_the_drawn_node_and_its_automatic_frames_follow_the_draft() {
        use videron_map::{Scene, Shape, board::FrameGroup, folders::FolderMap};
        let mut map = FolderMap {
            scene: Scene::stress(2),
            ..Default::default()
        };
        let node = &map.scene.nodes[0];
        let other_map = node.clone();
        let style = Appearance {
            shape: Shape::Diamond,
            radius: Some(76),
            ..Default::default()
        };
        let draft = Preview(Some((node, style)));
        assert_eq!(draft.appearance(node), style);
        assert_eq!(draft.project(&map.scene, node), (node.pos, 76.));
        assert_eq!(draft.radius(&other_map), other_map.r);
        assert_eq!(draft.appearance(&other_map).shape, other_map.shape);
        assert_eq!(
            Preview(Some((node, Appearance::default()))).radius(node),
            node.auto_radius
        );

        // A single frame uses a scan. Multiple frames share a membership index.
        for (i, member) in map.scene.nodes.iter().enumerate() {
            map.frames.push(FrameGroup {
                id: i as u64,
                members: vec![member.id.clone()],
                ink: vec![],
            });
            let before = map.frame_bounds().collect::<Vec<_>>();
            let projected = map
                .frame_bounds_with(|n| draft.radius(n))
                .collect::<Vec<_>>();
            let mut committed = node.clone();
            committed.set_appearance(style);
            let expected = map.frames[0].bounds(&[committed]).unwrap();
            assert_eq!((projected[0].1, projected[0].2), expected);
            assert_eq!(projected[1..], before[1..]);
            assert_eq!(map.frame_bounds().collect::<Vec<_>>(), before);
        }
    }

    #[test]
    fn search_covers_the_whole_whitelist_in_both_languages() {
        let mut ids = icons().iter().map(|i| i.id).collect::<Vec<_>>();
        ids.sort_unstable();
        assert_eq!(ids, Appearance::icons());
        assert_eq!(filter("", "lucide").len(), 144);
        assert_eq!(filter("", "phosphor").len(), 144);
        assert!(
            filter("ФЛАГ flag", "")
                .iter()
                .any(|i| i.id == "lucide/flag")
        );
        assert!(
            filter("list checks", "lucide")
                .iter()
                .any(|i| i.id == "lucide/list-checks")
        );
        assert!(filter("zz-no-match", "").is_empty());
    }
    #[test]
    fn diameter_is_even_and_clamped_to_original_limits() {
        assert_eq!(radius_at(-80., 210.), 16);
        assert_eq!(radius_at(105., 210.), 47);
        assert_eq!(radius_at(280., 210.), 78);
    }
}
