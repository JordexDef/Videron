//! Catalog writes never upload a workspace or change a binding. The UI can
//! offer a separate, explicit publication after creating an empty project.
use super::{Access, Error, Project, address::Prefs, valid_id, wire};
use serde_json::json;
use std::{collections::HashSet, path::Path, time::Duration};

const DEFAULT_LABEL: &str = "Основной проект";

impl Project {
    /// Translate only the placeholder for a server slot with no name. A
    /// user can give another project the same text in any language.
    pub fn display_name(&self, translate: impl FnOnce(&'static str) -> String) -> String {
        if self.unnamed {
            translate(DEFAULT_LABEL)
        } else {
            self.name.clone()
        }
    }

    pub fn valid_name(name: &str) -> bool {
        !name.is_empty()
            && name.trim() == name
            && name.chars().count() <= 80
            && !name.chars().any(char::is_control)
    }

    fn named(id: String, name: &str) -> Result<Self, Error> {
        let name = name.trim();
        if !Self::valid_name(name) {
            return Err(Error::Name);
        }
        Ok(Self {
            id,
            name: name.to_owned(),
            unnamed: false,
        })
    }

    pub(super) fn unnamed_default() -> Self {
        Self {
            id: String::new(),
            name: DEFAULT_LABEL.into(),
            unnamed: true,
        }
    }

    fn expected_name(&self) -> Result<&str, Error> {
        if self.unnamed && self.id.is_empty() && self.name == DEFAULT_LABEL {
            return Ok("");
        }
        if self.unnamed
            || !Self::valid_name(&self.name)
            || (!self.id.is_empty() && !valid_id(&self.id))
        {
            return Err(Error::Changed);
        }
        Ok(&self.name)
    }
}

pub(super) fn parse(data: &[u8], can_manage: bool) -> Result<Vec<Project>, Error> {
    let mut list: Vec<Project> = serde_json::from_slice(data).map_err(|_| Error::Protocol)?;
    let mut ids = HashSet::new();
    for p in &mut list {
        if p.id.is_empty() && p.name.is_empty() {
            *p = Project::unnamed_default();
        } else if (p.id.is_empty() && !can_manage)
            || (!p.id.is_empty() && !valid_id(&p.id))
            || !Project::valid_name(&p.name)
        {
            return Err(Error::Protocol);
        }
        if !ids.insert(p.id.as_str()) {
            return Err(Error::Protocol);
        }
    }
    // Only a v2 management server can have no default project.
    if !can_manage && !ids.contains("") {
        return Err(Error::Protocol);
    }
    Ok(list)
}

enum Change<'a> {
    Create,
    Rename { expected: &'a str },
    Delete { expected: &'a str },
}

impl Access {
    pub fn can_edit_catalog(&self) -> bool {
        !self.paired
    }

    pub fn create_project(&self, dir: &Path, name: &str) -> Result<Project, Error> {
        // A reused name must never reactivate a retired ID or an old copy.
        let mut key = [0; 32];
        getrandom::fill(&mut key).map_err(|_| Error::Local)?;
        let id = key.iter().map(|b| format!("{b:02x}")).collect();
        let target = Project::named(id, name)?;
        self.write_project(dir, &target, Change::Create)?;
        Ok(target)
    }

    pub fn rename_project(
        &self,
        dir: &Path,
        project: &Project,
        name: &str,
    ) -> Result<Project, Error> {
        let expected = project.expected_name()?;
        let target = Project::named(project.id.clone(), name)?;
        self.write_project(dir, &target, Change::Rename { expected })?;
        Ok(target)
    }

    pub fn delete_project(&self, dir: &Path, project: &Project) -> Result<(), Error> {
        let expected = project.expected_name()?;
        self.write_project(dir, project, Change::Delete { expected })
    }

    fn write_project(
        &self,
        dir: &Path,
        project: &Project,
        change: Change<'_>,
    ) -> Result<(), Error> {
        if !self.can_edit_catalog() {
            return Err(Error::Auth);
        }
        let (_, strict) = Prefs::configured(dir, self.origin()).map_err(|_| Error::Settings)?;
        let channel = wire::Channel::new(
            &self.endpoint,
            Some(self.pin.clone()),
            strict,
            Duration::from_secs(30),
        );
        let url = format!("{}/v1/projects", self.origin());
        let id = project.id.as_str();
        let key = if id.is_empty() { "default" } else { id };
        let (req, payload) = match change {
            Change::Create => (
                channel.client.post(url),
                json!({"id": id, "name":project.name}),
            ),
            Change::Rename { expected } => (
                channel.client.patch(format!("{url}/{key}")),
                json!({"expectedName": expected, "name":project.name}),
            ),
            Change::Delete { expected } => (
                channel
                    .client
                    .delete(format!("{url}/{key}"))
                    .force_send_body(),
                json!({"expectedName": expected}),
            ),
        };
        let mut response = wire::authorize(req, &self.token)?
            .content_type("application/json")
            .send(payload.to_string().as_bytes())
            .map_err(|e| channel.failure(e))?;
        match response.status().as_u16() {
            200 if !matches!(change, Change::Delete { .. }) => {}
            201 if matches!(change, Change::Create) => {}
            204 if matches!(change, Change::Delete { .. }) => {}
            401 | 403 => return Err(Error::Auth),
            404 if matches!(change, Change::Create) => return Err(Error::Legacy),
            404 => return Err(Error::Missing),
            405 => return Err(Error::Legacy),
            409 => return Err(Error::Exists),
            410 => return Err(wire::gone(response.headers(), id)),
            412 => return Err(Error::Changed),
            429 => return Err(Error::Rate),
            500..=599 => return Err(Error::Offline),
            _ => return Err(Error::Protocol),
        }
        if !matches!(change, Change::Create) && !wire::project_matches(response.headers(), id) {
            return Err(Error::Protocol);
        }
        if matches!(change, Change::Delete { .. }) {
            return Ok(());
        }
        let bytes = response
            .body_mut()
            .with_config()
            .limit(2048)
            .read_to_vec()
            .map_err(|_| Error::Protocol)?;
        let result: Project = serde_json::from_slice(&bytes).map_err(|_| Error::Protocol)?;
        if &result != project {
            return Err(Error::Protocol);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ureq::http::HeaderMap;

    #[test]
    fn distinct_default_names_require_distinct_confirmations() {
        let unnamed = parse(br#"[{"id":"","name":""}]"#, false).unwrap().remove(0);
        assert_eq!(unnamed.name, DEFAULT_LABEL);
        assert_eq!(unnamed.expected_name(), Ok(""));
        let raw = json!([{"id":"","name":DEFAULT_LABEL}]).to_string();
        let named = parse(raw.as_bytes(), true).unwrap().remove(0);
        assert_eq!(named.name, unnamed.name);
        assert_ne!(named, unnamed);
        let label = |key: &'static str| {
            assert_eq!(key, DEFAULT_LABEL);
            "Main project".to_owned()
        };
        assert_eq!(unnamed.display_name(label), "Main project");
        assert_eq!(named.display_name(label), DEFAULT_LABEL);
        assert_eq!(named.expected_name(), Ok(DEFAULT_LABEL));
        assert_eq!(parse(raw.as_bytes(), false), Err(Error::Protocol));
        assert_eq!(parse(b"[]", true), Ok(Vec::new()));
        assert_eq!(parse(b"[]", false), Err(Error::Protocol));
    }

    #[test]
    fn catalog_validates_ids_names_and_unicode_length() {
        let id = "a".repeat(64);
        let max = "🗂".repeat(80);
        assert!(Project::valid_name(&max));
        assert!(!Project::valid_name(&(max + "Б")));
        for invalid in ["", "  ", " Тест", "Тест ", "a\nb", "a\u{85}b"] {
            assert!(!Project::valid_name(invalid));
        }
        for value in [
            json!([{"id":"../x","name":"Folder"}]),
            json!([{"id":id,"name":""}]),
            json!([{"id":id,"name":"First"},{"id":id,"name":"Second"}]),
            json!([{"id":"","name":""},{"id":"","name":"Second"}]),
        ] {
            assert_eq!(
                parse(value.to_string().as_bytes(), true),
                Err(Error::Protocol)
            );
        }
    }

    #[test]
    fn tombstone_requires_an_unambiguous_project_and_deletion_header() {
        let id = "a".repeat(64);
        let mut headers = HeaderMap::new();
        assert_eq!(wire::gone(&headers, ""), Error::Protocol);
        headers.insert("X-Videron-Project-Deleted", "1".parse().unwrap());
        assert_eq!(wire::gone(&headers, ""), Error::Deleted);
        assert_eq!(wire::gone(&headers, &id), Error::Protocol);
        headers.insert("X-Videron-Project", id.parse().unwrap());
        assert_eq!(wire::gone(&headers, ""), Error::Protocol);
        assert_eq!(wire::gone(&headers, &id), Error::Deleted);
        headers.append("X-Videron-Project", id.parse().unwrap());
        assert_eq!(wire::gone(&headers, &id), Error::Protocol);
    }
}
