//! Public map properties only. A raw record (including legacy extensions)
//! must never be serialized for display. Resolve links from the matching
//! snapshot and suppress both titles if either copy has since been sealed.
use super::{Comparison, clip, label, list, private_note, scalar};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const REFERENCES: usize = 16;

#[derive(Default)]
struct References<'a> {
    titles: [HashMap<&'a str, &'a str>; 2],
    hidden: HashSet<&'a str>,
}

impl<'a> References<'a> {
    fn new(notes: [&Value; 2], spaces: [&'a Value; 2]) -> Self {
        if notes[0]["links"] == notes[1]["links"] && notes[0]["agentTask"] == notes[1]["agentTask"]
        {
            return Self::default();
        }
        let wanted = notes
            .into_iter()
            .flat_map(|note| {
                list(&note["links"])
                    .iter()
                    .take(REFERENCES)
                    .map(Value::as_str)
                    .chain([note["agentTask"]["rootId"].as_str()])
            })
            .flatten()
            .filter(|id| !id.is_empty() && id.len() <= 1536)
            .collect::<HashSet<_>>();
        let mut refs = Self::default();
        if !wanted.is_empty() {
            for (i, space) in spaces.into_iter().enumerate() {
                for n in list(&space["notes"]) {
                    let Some(id) = n["id"].as_str().filter(|id| wanted.contains(id)) else {
                        continue;
                    };
                    if private_note(n) || n["isDeleted"] == true || refs.titles[i].contains_key(id)
                    {
                        refs.hidden.insert(id);
                    } else {
                        refs.titles[i].insert(id, n["title"].as_str().unwrap_or_default());
                    }
                }
            }
        }
        refs
    }
    fn title(&self, i: usize, id: &str) -> Option<&str> {
        (!self.hidden.contains(id)).then_some(())?;
        self.titles[i].get(id).copied()
    }
}

fn display_color(value: &Value) -> Option<&str> {
    let s = value.as_str()?;
    (s.len() <= 7 && crate::legacy_note::swatch(s).is_some()).then_some(s)
}

fn identifier(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 256
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    })
}

impl Comparison {
    pub(super) fn boolean(&mut self, name: &'static str, at: &str, values: [Option<bool>; 2]) {
        if values[0] != values[1] {
            self.push(
                name,
                at,
                values.map(|value| {
                    label(match value {
                        Some(true) => "Да",
                        Some(false) => "Нет",
                        None => "Нет в этой версии",
                    })
                }),
            );
        }
    }

    pub(super) fn color(&mut self, name: &'static str, at: &str, pair: [&Value; 2]) {
        if pair[0] != pair[1] {
            let before = self.rows.len();
            self.text(name, at, pair.map(display_color));
            if before == self.rows.len() {
                self.notice(name, at, pair);
            }
        }
    }

    fn location(&mut self, pair: [&Value; 2], spaces: [&Value; 2]) {
        let areas = pair.map(|n| &n["areaId"]);
        if areas[0] != areas[1] {
            let before = self.rows.len();
            let titles = [0, 1].map(|i| {
                let id = areas[i].as_str()?;
                list(&spaces[i]["areas"])
                    .iter()
                    .find(|a| a["id"] == id && !private_note(a))
                    .and_then(|a| a["name"].as_str())
                    .or_else(|| identifier(areas[i]))
            });
            self.text("Папка или сетка", "", titles);
            if before == self.rows.len() {
                self.notice("Папка или сетка", "", areas);
            }
        }
        let positions = pair.map(|n| n["slot"].as_u64().map(|n| n.saturating_add(1).to_string()));
        self.text(
            "Место в сетке",
            "",
            positions.each_ref().map(Option::as_deref),
        );
        self.boolean("Закрепление", "", pair.map(|v| Some(v["pinned"] == true)));
        let groups = pair.map(|n| &n["mapGroupId"]);
        if groups[0] != groups[1] {
            let before = self.rows.len();
            self.text("Группа", "", groups.map(identifier));
            if before == self.rows.len() {
                self.notice("Группа", "", groups);
            }
        }
        if pair
            .iter()
            .any(|n| n["pinned"] == true || !n["mapGroupId"].is_null())
        {
            self.geometry("", pair);
        }
    }

    fn style(&mut self, pair: [&Value; 2]) {
        self.color("Цвет", "", pair.map(|v| &v["color"]));
        let style = pair.map(|v| &v["appearance"]);
        if style[0] == style[1] {
            return;
        }
        let before = self.rows.len();
        if !style.into_iter().any(private_note) {
            self.color("Цвет заметки", "", style.map(|v| &v["color"]));
            let shapes = style.map(|v| {
                v["shape"].as_str().filter(|s| {
                    matches!(
                        *s,
                        "circle" | "square" | "diamond" | "triangle" | "pentagon" | "hexagon"
                    )
                })
            });
            self.text("Форма", "", shapes);
            let sizes = style.map(|v| v["radius"].as_u64().map(|n| n.to_string()));
            self.text("Радиус", "", sizes.each_ref().map(Option::as_deref));
            for (field, title) in [
                ("icon", "Значок"),
                ("leftIcon", "Значок слева"),
                ("rightIcon", "Значок справа"),
            ] {
                self.text(title, "", style.map(|v| crate::appearance::icon(&v[field])));
            }
            self.text(
                "Размер значка",
                "",
                style.map(|v| {
                    v["badgeSize"]
                        .as_str()
                        .filter(|s| matches!(*s, "small" | "normal" | "large" | "hidden"))
                }),
            );
        }
        if before == self.rows.len() {
            self.notice("Внешний вид", "", style);
        }
    }

    #[cfg(feature = "desktop")]
    fn tasks(&mut self, pair: [&Value; 2], refs: &References<'_>) {
        use crate::storage::AgentRow;
        if pair[0]["agentTask"] == pair[1]["agentTask"] {
            return;
        }
        let tasks = pair.map(AgentRow::from_note);
        let ideas = [0, 1].map(|i| refs.title(i, tasks[i]?.root));
        // A missing root, invalid task or sealed version is not evidence
        // that the other side deleted its task. Do not expose its result.
        if (0..2).any(|i| !pair[i]["agentTask"].is_null() && ideas[i].is_none()) {
            return;
        }
        let states = tasks.map(|task| task.map(|t| t.status));
        if states[0] != states[1] {
            self.push(
                "Статус задачи",
                "",
                states.map(|s| {
                    label(match s {
                        Some("working") => "В работе",
                        Some("blocked") => "Нужна помощь",
                        Some("done") => "Готово",
                        Some("cancelled") => "Отменено",
                        Some(_) => "В очереди",
                        None => "Нет в этой версии",
                    })
                }),
            );
        }
        if tasks[0].map(|t| t.root) != tasks[1].map(|t| t.root) {
            if ideas[0] == ideas[1] {
                self.notice("Идея", "", pair);
            } else {
                self.text("Идея", "", ideas);
            }
        }
        let weights = tasks.map(|t| Some(t?.weight.to_string()));
        self.text(
            "Оценка трудоёмкости",
            "",
            weights.each_ref().map(Option::as_deref),
        );
        self.text("Результат", "", tasks.map(|t| Some(t?.result)));
    }

    pub(super) fn fields(&mut self, pair: [&Value; 2], spaces: [&Value; 2]) {
        self.text(
            "Формат данных",
            "",
            pair.map(|n| n["dataLanguage"].as_str()),
        );
        self.boolean(
            "Первая строка — заголовки",
            "",
            pair.map(|n| Some(n["dataHasHeader"] != false)),
        );
        let refs = References::new(pair, spaces);
        #[cfg(feature = "desktop")]
        self.tasks(pair, &refs);
        self.location(pair, spaces);
        self.style(pair);
        for (key, name) in [("links", "Связи"), ("tags", "Теги")] {
            if pair[0][key] == pair[1][key] {
                continue;
            }
            let before = self.rows.len();
            let values = [0, 1].map(|i| {
                let items = list(&pair[i][key]);
                let mut visible = items
                    .iter()
                    .take(REFERENCES)
                    .filter_map(|v| {
                        let s = v.as_str()?;
                        let name = if key == "links" { refs.title(i, s)? } else { s };
                        (!name.trim().is_empty()).then(|| clip(name, 50))
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                if items.len() > REFERENCES {
                    visible.push('…');
                }
                (!visible.is_empty()).then_some(visible)
            });
            self.text(name, "", values.each_ref().map(Option::as_deref));
            if before == self.rows.len() {
                self.count(name, "", pair.map(|v| list(&v[key]).len()));
            }
        }
        if pair[0]["mapExcerpt"] != pair[1]["mapExcerpt"] {
            self.notice("Закреплённый фрагмент", "", pair.map(|n| &n["mapExcerpt"]));
        }
        let metrics = pair.map(|n| &n["mapMetric"]);
        if metrics[0] != metrics[1] {
            let before = self.rows.len();
            if !metrics.into_iter().any(private_note) {
                self.text(
                    "Диапазон графика",
                    "",
                    metrics.map(|m| {
                        m["range"].as_str().filter(|s| {
                            s.len() <= 32
                                && s.bytes()
                                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b':' | b'$'))
                        })
                    }),
                );
                let goals = metrics.map(|m| m["goal"].as_number().and_then(|_| scalar(&m["goal"])));
                self.text("Цель", "", goals.each_ref().map(Option::as_deref));
            }
            if before == self.rows.len() {
                self.notice("График", "", metrics);
            }
        }
        if pair[0]["title"] != pair[1]["title"] {
            self.text("Название", "", pair.map(|v| v["title"].as_str()));
        }
    }
}
