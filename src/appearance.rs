//! Public map styling. Keep only the recognised fields in the scene. The
//! original record, including extensions, remains the source for saving.
use crate::{Shape, ink_color, locked_note::ICONS};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BadgeSize {
    Small,
    #[default]
    Normal,
    Large,
    Hidden,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Appearance {
    pub shape: Shape,
    pub color: Option<u32>,
    pub radius: Option<u8>,
    pub icon: Option<&'static str>,
    pub left_icon: Option<&'static str>,
    pub right_icon: Option<&'static str>,
    pub badge_size: BadgeSize,
}

pub(crate) fn icon(value: &Value) -> Option<&'static str> {
    ICONS.binary_search(&value.as_str()?).ok().map(|i| ICONS[i])
}

pub(crate) fn color(value: &Value) -> Option<u32> {
    let s = value.as_str()?;
    if s.len() != 7 || !s.starts_with('#') {
        return None;
    }
    ink_color::parse_hex(s)
}

impl Appearance {
    pub const MIN_RADIUS: u8 = 16;
    pub const MAX_RADIUS: u8 = 78;

    pub fn icons() -> &'static [&'static str] {
        ICONS
    }

    pub fn valid(self) -> bool {
        // The layout snapshot validates up to three icons per note on the
        // UI thread. Only index static allowlisted IDs, never document data.
        static ALLOWED: std::sync::OnceLock<std::collections::HashSet<&'static str>> =
            std::sync::OnceLock::new();
        self.color.is_none_or(|rgb| rgb <= 0xffffff)
            && self
                .radius
                .is_none_or(|r| (Self::MIN_RADIUS..=Self::MAX_RADIUS).contains(&r))
            && [self.icon, self.left_icon, self.right_icon]
                .into_iter()
                .flatten()
                .all(|id| {
                    ALLOWED
                        .get_or_init(|| ICONS.iter().copied().collect())
                        .contains(id)
                })
    }

    pub(crate) fn read(source: &Value) -> Self {
        if !source.is_object() {
            return Self::default();
        }
        Self {
            shape: source
                .get("shape")
                .filter(|v| v.is_string())
                .and_then(|v| Shape::deserialize(v).ok())
                .unwrap_or_default(),
            color: color(&source["color"]),
            radius: source["radius"].as_f64().and_then(|r| {
                (r.fract() == 0.
                    && (Self::MIN_RADIUS as f64..=Self::MAX_RADIUS as f64).contains(&r))
                .then_some(r as u8)
            }),
            icon: icon(&source["icon"]),
            left_icon: icon(&source["leftIcon"]),
            right_icon: icon(&source["rightIcon"]),
            badge_size: source
                .get("badgeSize")
                .filter(|v| v.is_string())
                .and_then(|v| BadgeSize::deserialize(v).ok())
                .unwrap_or_default(),
        }
    }

    /// Apply only the edited fields to an existing object. A new style and
    /// the public overlay on an unlocked note use all seven fields. In the
    /// Go format cleared colour and centre icon are null, while optional
    /// overrides disappear entirely.
    pub(crate) fn write(self, target: &mut Value, before: Option<Self>) {
        let before = before.filter(|_| target.is_object());
        if !target.is_object() {
            *target = json!({});
        }
        if before.is_none_or(|b| b.shape != self.shape) {
            target["shape"] = json!(self.shape);
        }
        if before.is_none_or(|b| b.icon != self.icon) {
            target["icon"] = json!(self.icon);
        }
        if before.is_none_or(|b| b.color != self.color) {
            target["color"] = json!(self.color.map(|rgb| format!("#{rgb:06x}")));
        }
        let mut optional = |name: &str, value: Value| {
            if value.is_null() {
                target.as_object_mut().unwrap().shift_remove(name);
            } else {
                target[name] = value;
            }
        };
        if before.is_none_or(|b| b.radius != self.radius) {
            optional("radius", json!(self.radius));
        }
        if before.is_none_or(|b| b.badge_size != self.badge_size) {
            optional(
                "badgeSize",
                json!((self.badge_size != BadgeSize::Normal).then_some(self.badge_size)),
            );
        }
        if before.is_none_or(|b| b.left_icon != self.left_icon) {
            optional("leftIcon", json!(self.left_icon));
        }
        if before.is_none_or(|b| b.right_icon != self.right_icon) {
            optional("rightIcon", json!(self.right_icon));
        }
    }
}
