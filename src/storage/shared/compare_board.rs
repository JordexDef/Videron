//! Match surviving objects by identity, not by their current z-order. IDs
//! are for lookup only. The reader always sees one-based positions.
use super::{Comparison, displayed, kind, label, line_at, list, private};
use crate::legacy_content::protected;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum Key<'a> {
    Id(&'a str),
    Index(usize),
}
fn key(i: usize, v: &Value) -> Key<'_> {
    v["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map_or(Key::Index(i), Key::Id)
}

fn index(items: &[Value]) -> Option<HashMap<Key<'_>, usize>> {
    if items.len() > 4096 {
        return None;
    }
    let mut map = HashMap::with_capacity(items.len());
    for (i, v) in items.iter().enumerate() {
        if v.is_null() {
            continue;
        }
        if map.insert(key(i, v), i).is_some() {
            return None;
        }
    }
    Some(map)
}

fn shape(v: &Value) -> &'static str {
    match kind(v) {
        "rect" | "rectangle" => "Прямоугольник",
        "ellipse" => "Эллипс",
        "diamond" => "Ромб",
        "arrow" => "Стрелка",
        "line" => "Линия",
        "pen" => "Штрих",
        "text" => "Текст",
        "table" => "Таблица",
        "image" => "Изображение",
        "chart" => "Диаграмма",
        _ => "Объект холста",
    }
}

impl Comparison {
    pub(super) fn board(&mut self, at: &str, pair: [&Value; 2]) {
        if pair[0] == pair[1] || self.full() {
            return;
        }
        if pair.into_iter().any(private) {
            self.notice("Содержимое скрыто", at, pair);
            return;
        }
        let start = self.rows.len();
        let [a, b] = pair.map(|v| list(&v["elements"]));
        if let [Some(left), Some(right)] = [index(a), index(b)] {
            // Insertions and removals shift absolute positions. Only a
            // mismatch in the relative order of shared objects counts.
            let common = a
                .iter()
                .enumerate()
                .filter(|(i, v)| !v.is_null() && right.contains_key(&key(*i, v)));
            let peers = b
                .iter()
                .enumerate()
                .filter(|(i, v)| !v.is_null() && left.contains_key(&key(*i, v)));
            for ((i, x), (j, y)) in common.zip(peers) {
                if key(i, x) != key(j, y) {
                    let target = right[&key(i, x)];
                    if protected(x) || protected(&b[target]) {
                        self.notice("Содержимое скрыто", at, pair);
                    } else {
                        self.count("Порядок слоёв изменён", at, [i + 1, target + 1]);
                    }
                    break;
                }
            }
            for (i, x) in a.iter().enumerate().filter(|(_, v)| !v.is_null()) {
                let j = right.get(&key(i, x)).copied();
                let y = j.map_or(&Value::Null, |j| &b[j]);
                if x == y {
                    continue;
                }
                if self.full() {
                    return;
                }
                let mut pos = line_at(at, i);
                if let Some(j) = j
                    && i != j
                {
                    pos.push_str(&format!(" / {}", line_at(at, j)));
                }
                self.element(&pos, [x, y]);
            }
            for (j, y) in b.iter().enumerate().filter(|(_, v)| !v.is_null()) {
                if left.contains_key(&key(j, y)) {
                    continue;
                }
                if self.full() {
                    return;
                }
                self.element(&line_at(at, j), [&Value::Null, y]);
            }
        } else {
            // Ambiguous IDs or a scene beyond the index budget must not
            // silently produce plausible but unrelated pairs of objects.
            self.count("Объекты холста", at, [a.len(), b.len()]);
            self.notice("Предпросмотр холста недоступен", at, pair);
            return;
        }
        if pair[0]["strokes"] != pair[1]["strokes"] {
            self.count("Штрихи", at, pair.map(|v| list(&v["strokes"]).len()));
        }
        self.color("Фон холста", at, pair.map(|v| &v["background"]));
        if self.rows.len() == start {
            self.notice("Рисунок", at, pair);
        }
        #[cfg(feature = "desktop")]
        self.preview(start, pair, false);
    }

    pub(super) fn element(&mut self, at: &str, pair: [&Value; 2]) {
        if pair.into_iter().any(protected) {
            self.notice("Содержимое скрыто", at, pair);
            return;
        }
        let start = self.rows.len();
        if pair.iter().all(|v| !v.is_null()) && kind(pair[0]) != kind(pair[1]) {
            self.push("Объект холста", at, pair.map(|v| label(shape(v))));
            return;
        }
        let item = pair
            .into_iter()
            .find(|v| !v.is_null())
            .unwrap_or(&Value::Null);
        let ty = kind(item);
        if pair.iter().any(|v| v.is_null()) {
            self.push(
                shape(item),
                at,
                pair.map(|v| {
                    label(if v.is_null() {
                        "Нет в этой версии"
                    } else {
                        "Есть в этой версии"
                    })
                }),
            );
        }
        match ty {
            "table" => self.table(at, pair),
            "text" => {
                let body = pair.map(|v| list(&v["body"]));
                if body.iter().any(|v| !v.is_empty()) {
                    self.blocks(at, body);
                } else {
                    self.prose("Текст", at, pair.map(displayed));
                }
            }
            "image" => {
                self.text(
                    "Изображение",
                    at,
                    pair.map(|v| {
                        v["alt"]
                            .as_str()
                            .filter(|s| Some(*s) != v["src"].as_str())
                            .and_then(|s| s.rsplit(['/', '\\']).next())
                    }),
                );
                if pair[0]["src"] != pair[1]["src"] {
                    self.notice("Содержимое файла отличается", at, pair);
                }
            }
            "pen" | "arrow" | "line" => {
                if pair[0]["points"] != pair[1]["points"] {
                    self.count("Точки штриха", at, pair.map(|v| list(&v["points"]).len()));
                }
            }
            "rect" | "rectangle" | "ellipse" | "diamond" | "chart" => {}
            _ => {
                self.notice("Неподдерживаемый объект холста", at, pair);
                return;
            }
        }
        if !matches!(ty, "text" | "image" | "table") {
            self.prose("Подпись", at, pair.map(|v| v["label"].as_str()));
        }
        self.geometry(at, pair);
        self.color("Обводка", at, pair.map(|v| &v["stroke"]));
        self.color("Заливка", at, pair.map(|v| &v["fill"]));
        if self.rows.len() == start {
            self.notice(shape(item), at, pair);
        }
    }
}
