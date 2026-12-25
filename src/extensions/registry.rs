//! Metadata only. Parsing or enabling a view never starts it or grants access.
use serde_json::{Value, json};
use std::collections::HashSet;

const TAG_SPECTRUM: &str = "videron.tag-spectrum";
const NOTE_TYPES: &[&str] = &["text", "canvas", "data"];
const PERMISSIONS: &[&str] = &["notes.read", "notes.append", "notes.create"];
const BAD_ID: &str = "Проверьте идентификатор расширения";
const BAD_COMMAND: &str = "Проверьте идентификатор, название и область действия команды";
const BAD_TYPES: &str = "Укажите в noteTypes типы text, canvas или data без повторов";
const BAD_PERMISSIONS: &str = "Удалите повторы и неизвестные разрешения из манифеста";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Debug)]
pub enum ExtensionEdit {
    Install(Manifest),
    Enable(String, bool),
    Remove(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub description: String,
    pub html: String,
    pub commands: Vec<Command>,
    pub permissions: Vec<String>,
    pub enabled: bool,
    pub unavailable_reason: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Command {
    pub id: String,
    pub title: String,
    pub scope: String,
    #[serde(rename = "noteTypes", skip_serializing_if = "Vec::is_empty")]
    pub note_types: Vec<String>,
}

fn identifier(id: &str) -> bool {
    id.len() <= 96
        && id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn trim(s: &str) -> &str {
    // JS String.trim also treats the byte-order mark as whitespace.
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

fn choices(value: &Value, allowed: &[&str], error: &'static str) -> Result<Vec<String>> {
    let items = value
        .as_array()
        .filter(|a| a.len() <= allowed.len())
        .ok_or(error)?;
    let mut result = Vec::new();
    for item in items {
        let name = item
            .as_str()
            .filter(|name| allowed.contains(name))
            .ok_or(error)?;
        if result.iter().any(|entry| entry == name) {
            return Err(error);
        }
        result.push(name.to_owned());
    }
    Ok(result)
}

impl Command {
    pub fn supports(&self, kind: &str) -> bool {
        self.scope == "note"
            && NOTE_TYPES.contains(&kind)
            && (self.note_types.is_empty() || self.note_types.iter().any(|t| t == kind))
    }

    fn parse(value: &Value) -> Result<Self> {
        let fields = value.as_object().ok_or(BAD_COMMAND)?;
        if fields
            .keys()
            .any(|k| !matches!(k.as_str(), "id" | "title" | "scope" | "noteTypes"))
        {
            return Err(BAD_COMMAND);
        }
        let id = value["id"]
            .as_str()
            .filter(|s| identifier(s))
            .ok_or(BAD_COMMAND)?;
        let title = value["title"].as_str().ok_or(BAD_COMMAND)?;
        let scope = value["scope"].as_str().ok_or(BAD_COMMAND)?;
        if !matches!(scope, "note" | "workspace")
            || trim(title).is_empty()
            || title.encode_utf16().count() > 120
            || title.bytes().any(|b| b.is_ascii_control())
        {
            return Err(BAD_COMMAND);
        }
        let note_types = match value.get("noteTypes") {
            None => Vec::new(),
            Some(types) if scope == "note" => {
                let selected = choices(types, NOTE_TYPES, BAD_TYPES)?;
                if selected.is_empty() {
                    return Err(BAD_TYPES);
                }
                selected
            }
            _ => return Err(BAD_TYPES),
        };
        Ok(Self {
            id: id.into(),
            title: trim(title).into(),
            scope: scope.into(),
            note_types,
        })
    }
}

impl Manifest {
    pub(crate) fn valid_id(id: &str) -> bool {
        identifier(id) && !id.eq_ignore_ascii_case(TAG_SPECTRUM)
    }

    // Install only reviewed fields. Requests for access remain declarations,
    // never a persisted grant. Recheck callers that built a Manifest directly.
    pub(crate) fn record(&self) -> Result<Value> {
        let mut value = json!({
            "apiVersion": 1, "id": self.id, "name": self.name,
            "description": self.description, "html": self.html,
        });
        if !self.commands.is_empty() {
            value["commands"] = json!(self.commands);
        }
        if !self.permissions.is_empty() {
            value["permissions"] = json!(self.permissions);
        }
        if &Self::parse(&value)? != self {
            return Err("Манифест изменился. Откройте его заново");
        }
        Ok(value)
    }

    pub(crate) fn installed(value: &Value, id: &str, enabled: bool) -> Self {
        match Self::parse(value) {
            Ok(view) => Self { enabled, ..view },
            Err(reason) => Self {
                id: id.into(),
                name: value["name"]
                    .as_str()
                    .filter(|s| !trim(s).is_empty())
                    .unwrap_or(id)
                    .into(),
                description: String::new(),
                html: String::new(),
                commands: Vec::new(),
                permissions: Vec::new(),
                enabled: false,
                unavailable_reason: Some(reason),
            },
        }
    }

    pub(crate) fn parse(value: &Value) -> Result<Self> {
        if value["type"] == "language" {
            return Err("Выберите расширение, а не языковой пакет");
        }
        if value["apiVersion"] != 1 {
            return Err("Укажите apiVersion со значением 1");
        }
        let id = value["id"]
            .as_str()
            .filter(|s| Self::valid_id(s))
            .ok_or(BAD_ID)?;
        let nonempty = |key: &str| value[key].as_str().filter(|s| !trim(s).is_empty());
        let name = nonempty("name").ok_or("Укажите название расширения в поле name")?;
        let html = nonempty("html").ok_or("Добавьте содержимое расширения в поле html")?;
        let description = match value.get("description") {
            Some(description) => description
                .as_str()
                .ok_or("Поле description должно быть строкой")?,
            None => "",
        };
        let mut commands = Vec::new();
        if let Some(items) = value.get("commands") {
            let items = items
                .as_array()
                .filter(|a| a.len() <= 32)
                .ok_or("В commands нужен список до 32 команд")?;
            let mut ids = HashSet::new();
            for item in items {
                let action = Command::parse(item)?;
                if !ids.insert(action.id.to_ascii_lowercase()) {
                    return Err("Идентификаторы команд должны быть уникальными");
                }
                commands.push(action);
            }
        }
        let permissions = match value.get("permissions") {
            Some(items) => choices(items, PERMISSIONS, BAD_PERMISSIONS)?,
            None => Vec::new(),
        };
        Ok(Self {
            id: id.into(),
            name: name.into(),
            description: description.into(),
            html: html.into(),
            commands,
            permissions,
            enabled: true,
            unavailable_reason: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({"apiVersion":1,"id":"example.actions","name":"Actions","html":"<p>Actions</p>"})
    }

    #[test]
    fn api_v1_round_trips_optional_fields_and_limits_commands_to_public_note_types() {
        let mut raw = sample();
        let legacy = Manifest::parse(&raw).unwrap();
        assert!(legacy.enabled && legacy.commands.is_empty() && legacy.permissions.is_empty());
        assert!(legacy.record().unwrap().get("commands").is_none());
        raw["permissions"] = json!(["notes.read", "notes.create", "notes.append"]);
        raw["commands"] = json!([
            {"id":"follow-up","title":"  Follow up  ","scope":"note","noteTypes":["text","data"]},
            {"id":"general","title":"General","scope":"note"},
            {"id":"summary","title":"Summary","scope":"workspace"}
        ]);
        let view = Manifest::parse(&raw).unwrap();
        assert_eq!(view.commands[0].title, "Follow up");
        assert!(view.commands[0].supports("text"));
        assert!(view.commands[0].supports("data"));
        assert!(!view.commands[0].supports("canvas"));
        assert!(view.commands[1].supports("canvas"));
        assert!(!view.commands[1].supports("quick"));
        assert!(!view.commands[2].supports("text"));
        assert_eq!(Manifest::parse(&view.record().unwrap()).unwrap(), view);
    }

    #[test]
    fn only_known_permissions_and_distinct_command_ids_are_valid() {
        let mut raw = sample();
        for (key, bad) in [
            ("id", json!("VIDeRON.Tag-Spectrum")),
            ("id", json!(".")),
            ("id", json!("a".repeat(97))),
            ("apiVersion", json!("1")),
            ("type", json!("language")),
            ("name", json!("   ")),
            ("description", Value::Null),
            ("html", json!("\u{feff}")),
            ("permissions", Value::Null),
            ("permissions", json!("notes.read")),
            ("permissions", json!(["notes.*"])),
            ("permissions", json!(["notes.READ"])),
            ("permissions", json!(["notes.read", "notes.read"])),
            ("commands", Value::Null),
            ("commands", json!([null])),
            (
                "commands",
                json!([
                    {"id":"one","title":"A","scope":"note"},
                    {"id":"ONE","title":"B","scope":"workspace"}
                ]),
            ),
        ] {
            let mut value = sample();
            value[key] = bad;
            assert!(Manifest::parse(&value).is_err(), "{value}");
        }
        let mut actions: Vec<_> = (0..33)
            .map(|i| json!({"id":format!("n{i}"),"title":"A","scope":"note"}))
            .collect();
        raw["commands"] = json!(actions);
        assert!(Manifest::parse(&raw).is_err());
        actions.pop();
        raw["commands"] = json!(actions);
        assert_eq!(Manifest::parse(&raw).unwrap().commands.len(), 32);
    }

    #[test]
    fn command_titles_count_utf16_units_and_filters_must_be_explicit_and_unique() {
        let action = json!({"id":"a".repeat(96),"title":"📝".repeat(60),"scope":"note"});
        assert!(Command::parse(&action).is_ok());
        for (key, bad) in [
            ("extra", json!(true)),
            ("id", json!("bad id")),
            ("id", json!("a".repeat(97))),
            ("title", json!("📝".repeat(61))),
            ("title", json!("A\nB")),
            ("title", json!(" ")),
            ("scope", json!("device")),
            ("noteTypes", Value::Null),
            ("noteTypes", json!([])),
            ("noteTypes", json!(["text", "text"])),
            ("noteTypes", json!(["quick"])),
        ] {
            let mut invalid = action.clone();
            invalid[key] = bad;
            assert!(Command::parse(&invalid).is_err(), "{invalid}");
        }
        let workspace = json!({"id":"a","title":"A","scope":"workspace","noteTypes":["text"]});
        assert!(Command::parse(&workspace).is_err());
    }
}
