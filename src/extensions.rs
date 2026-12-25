//! An installed manifest is inert. A new capability is issued only when the
//! user approves a specific view/command and the host binds its target.
pub(crate) mod language;
pub use language::{InstalledFile, LanguageEdit, LanguagePack, save_language_template};
pub const ENGLISH_TEMPLATE: &str = include_str!("../assets/language-template.json");
mod registry;
pub use registry::{Command, ExtensionEdit, Manifest};
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod webkit;
#[cfg(any(test, target_os = "linux", target_os = "macos"))]
mod webkit_protocol;
#[cfg(windows)]
pub mod windows;

use serde_json::Value;
use std::collections::HashSet;

const DENIED: &str = "Нет разрешения на это действие";
const INVALID: &str = "Неверные параметры запроса";

#[derive(Debug, PartialEq)]
pub enum Request<'a, 'b> {
    Read(&'a str),
    Append(&'a str, &'b str),
    Create(&'b str, &'b str),
}

pub struct Grant {
    pub command: Option<String>,
    target: Option<(String, &'static str)>,
    pub read: bool,
    pub append: bool,
    pub create: bool,
    used: HashSet<String>,
}

impl Grant {
    pub fn new(
        manifest: &Manifest,
        index: Option<usize>,
        target: Option<(String, &'static str)>,
    ) -> Result<Self, &'static str> {
        if !manifest.enabled || manifest.unavailable_reason.is_some() {
            return Err(DENIED);
        }
        let command = match index {
            Some(i) => {
                let cmd = manifest.commands.get(i).ok_or(DENIED)?;
                match &target {
                    Some((id, kind)) if !id.is_empty() && cmd.supports(kind) => (),
                    None if cmd.scope == "workspace" => (),
                    _ => return Err(DENIED),
                }
                Some(cmd.id.clone())
            }
            None if target.is_none() => None,
            None => return Err(DENIED),
        };
        let has = |name| manifest.permissions.iter().any(|p| p == name);
        Ok(Self {
            command,
            read: target.is_some() && has("notes.read"),
            append: target.as_ref().is_some_and(|(_, t)| *t == "text") && has("notes.append"),
            create: has("notes.create"),
            target,
            used: HashSet::new(),
        })
    }

    pub fn target(&self) -> Option<&str> {
        self.target.as_ref().map(|(id, _)| id.as_str())
    }

    pub fn authorize<'a, 'b>(
        &'a mut self,
        msg: &'b Value,
        current: Option<&str>,
    ) -> Result<Request<'a, 'b>, &'static str> {
        let id = msg["requestId"]
            .as_str()
            .filter(|id| !id.is_empty() && id.encode_utf16().count() <= 128)
            .ok_or(INVALID)?;
        if self.used.len() >= 512 || !self.used.insert(id.to_owned()) {
            return Err("Повторный запрос или превышен лимит команд за один запуск");
        }
        if self.target.as_ref().map(|(_, kind)| *kind) != current {
            return Err(DENIED);
        }
        let params = msg.get("params");
        if msg["type"] != "videron:request" || params.is_some_and(|p| !p.is_object()) {
            return Err(INVALID);
        }
        let check = |allowed: &[&str]| {
            if params
                .and_then(Value::as_object)
                .is_some_and(|p| p.keys().any(|key| !allowed.contains(&key.as_str())))
            {
                return Err(INVALID);
            }
            Ok(())
        };
        let field = |key: &str| {
            params
                .and_then(|p| p.get(key))
                .and_then(Value::as_str)
                .ok_or(INVALID)
        };
        match msg["method"].as_str() {
            Some("notes.read") if self.read => {
                check(&[])?;
                Ok(Request::Read(self.target().ok_or(DENIED)?))
            }
            Some("notes.append") if self.append => {
                check(&["text"])?;
                Ok(Request::Append(
                    self.target().ok_or(DENIED)?,
                    field("text")?,
                ))
            }
            Some("notes.create") if self.create => {
                check(&["title", "text"])?;
                let text = if params.is_some_and(|p| p.get("text").is_some()) {
                    field("text")?
                } else {
                    ""
                };
                Ok(Request::Create(field("title")?, text))
            }
            _ => Err(DENIED),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn manifest() -> Manifest {
        Manifest {
            name: "Test".into(),
            id: "test".into(),
            description: String::new(),
            html: "view".into(),
            permissions: ["notes.read", "notes.append", "notes.create"]
                .map(str::to_owned)
                .into(),
            enabled: true,
            unavailable_reason: None,
            commands: vec![
                Command {
                    scope: "note".into(),
                    id: "log".into(),
                    title: "Log".into(),
                    note_types: vec![],
                },
                Command {
                    scope: "workspace".into(),
                    id: "new".into(),
                    title: "New".into(),
                    note_types: vec![],
                },
            ],
        }
    }
    fn req(id: &str, method: &str, params: Value) -> Value {
        json!({"type":"videron:request","method":method,"requestId":id,"params":params})
    }
    #[test]
    fn only_a_note_command_can_access_its_own_current_target() {
        let mut m = manifest();
        let target = || Some(("only".to_owned(), "text"));
        assert!(Grant::new(&m, None, target()).is_err());
        assert!(Grant::new(&m, Some(1), target()).is_err());
        assert!(Grant::new(&m, Some(0), None).is_err());
        let mut g = Grant::new(&m, Some(0), target()).unwrap();
        let a = req("1", "notes.append", json!({"text":"ok"}));
        assert_eq!(
            g.authorize(&a, Some("text")),
            Ok(Request::Append("only", "ok"))
        );
        assert!(g.authorize(&a, Some("text")).is_err());
        assert!(
            g.authorize(&req("2", "notes.read", json!({"id":"other"})), Some("text"))
                .is_err()
        );
        assert!(
            g.authorize(&req("3", "notes.read", json!({})), None)
                .is_err()
        );
        assert!(
            g.authorize(&req("4", "notes.read", json!({})), Some("data"))
                .is_err()
        );
        assert!(
            g.authorize(
                &req(&"x".repeat(129), "notes.create", json!({"title":"x"})),
                Some("text")
            )
            .is_err()
        );
        let mut g = Grant::new(&m, Some(0), Some(("sheet".into(), "data"))).unwrap();
        assert!(g.authorize(&a, Some("data")).is_err());
        let mut g = Grant::new(&m, Some(1), None).unwrap();
        assert!(!g.read && !g.append);
        assert_eq!(
            g.authorize(&req("1", "notes.create", json!({"title":"x"})), None),
            Ok(Request::Create("x", ""))
        );
        m.enabled = false;
        assert!(Grant::new(&m, Some(0), target()).is_err());
    }
}
