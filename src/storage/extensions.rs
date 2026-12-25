//! Views belong to the library. A folder's shared Videron.space never supplies
//! executable content and never receives this device's extension catalogue.
use super::{Layout, Result, Store, legacy_history, parse};
use crate::{
    extensions::{ExtensionEdit, Manifest},
    profile::Profile,
};
use serde_json::{Value, json};
use std::{collections::HashSet, path::Path, sync::Arc};

const DAMAGED: &str = "Проверьте список расширений в личной библиотеке";
pub(super) const DUPLICATE: &str = "Расширение с таким идентификатором уже установлено";
const UNAVAILABLE: &str = "Расширение недоступно. Откройте список заново";
pub(super) const OPEN_LIBRARY: &str = "Для управления расширениями откройте личную библиотеку";
const READ: &str = "Не удалось прочитать файл расширения";
// Go's readExtensionManifests rebuilds views from a fixed list of fields.
// Keep this preference at the library root so it survives a round trip.
const DISABLED: &str = "_videronDisabledPlugins";

/// Read the explicit picker selection once. The UI reviews this value
/// before passing it to Install, even if the source file later changes.
pub(super) fn read_manifest(path: &Path) -> Result<Value> {
    let path = legacy_history::checked_path(path).map_err(|_| READ)?;
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        return Err("Выберите манифест расширения в файле .json");
    }
    let dir = legacy_history::Directory::root(path.parent().ok_or(READ)?).map_err(|_| READ)?;
    let raw = dir
        .bytes(path.file_name().ok_or(READ)?, legacy_history::SIZE)
        .map_err(|error| match error {
            legacy_history::LIMIT => super::LARGE,
            _ => READ,
        })?;
    parse(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw))
        .map_err(|_| "Проверьте JSON манифеста и повторяющиеся поля")
}

impl Manifest {
    pub fn from_path(path: &Path) -> Result<Self> {
        Self::parse(&read_manifest(path)?)
    }
}

pub(super) fn rows<'a>(doc: &'a Value, key: &str) -> Result<&'a [Value]> {
    match doc.get(key) {
        Some(value) => value.as_array().map(Vec::as_slice).ok_or(DAMAGED),
        None => Ok(&[]),
    }
}

pub(super) fn check_install_id(doc: &Value, id: &str) -> Result<()> {
    if rows(doc, "plugins")?
        .iter()
        .chain(rows(doc, "languagePacks")?)
        .any(|v| v["id"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(id)))
    {
        return Err(DUPLICATE);
    }
    Ok(())
}

fn installed(doc: &Value) -> Result<Vec<(usize, Manifest)>> {
    let mut disabled = HashSet::new();
    for item in rows(doc, DISABLED)? {
        let id = item
            .as_str()
            .filter(|id| Manifest::valid_id(id))
            .ok_or(DAMAGED)?;
        disabled.insert(id.to_ascii_lowercase());
    }
    let mut ids = HashSet::new();
    let mut views = Vec::new();
    for (index, item) in rows(doc, "plugins")?.iter().enumerate() {
        // Never reinterpret a language pack, an unaddressable record or a
        // spoof of the built-in as a user-supplied view. Preserve it as is.
        let Some(id) = item["id"].as_str().filter(|id| Manifest::valid_id(id)) else {
            continue;
        };
        let key = id.to_ascii_lowercase();
        let enabled = !disabled.contains(&key);
        if !ids.insert(key) {
            return Err(DAMAGED);
        }
        if item["type"] != "language" {
            views.push((index, Manifest::installed(item, id, enabled)));
        }
    }
    for pack in rows(doc, "languagePacks")? {
        if let Some(id) = pack["id"].as_str()
            && ids.contains(&id.to_ascii_lowercase())
        {
            return Err(DAMAGED);
        }
    }
    Ok(views)
}

fn apply(doc: &mut Value, edit: ExtensionEdit) -> Result<()> {
    let views = installed(doc)?;
    let (id, disable) = match edit {
        ExtensionEdit::Install(view) => {
            let record = view.record()?;
            check_install_id(doc, &view.id)?;
            if doc.get("plugins").is_none() {
                doc["plugins"] = json!([]);
            }
            doc["plugins"].as_array_mut().ok_or(DAMAGED)?.push(record);
            (view.id, false)
        }
        ExtensionEdit::Enable(id, enabled) => {
            let (_, view) = views.iter().find(|(_, v)| v.id == id).ok_or(UNAVAILABLE)?;
            if let Some(reason) = view.unavailable_reason {
                return Err(reason);
            }
            (id, !enabled)
        }
        ExtensionEdit::Remove(id) => {
            let (index, _) = views.iter().find(|(_, v)| v.id == id).ok_or(UNAVAILABLE)?;
            doc["plugins"].as_array_mut().ok_or(DAMAGED)?.remove(*index);
            (id, false)
        }
    };
    if let Some(items) = doc.get_mut(DISABLED).and_then(Value::as_array_mut) {
        items.retain(|v| {
            !v.as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case(&id))
        });
        if items.is_empty() {
            doc.as_object_mut().ok_or(DAMAGED)?.shift_remove(DISABLED);
        }
    }
    if disable {
        if doc.get(DISABLED).is_none() {
            doc[DISABLED] = json!([]);
        }
        doc[DISABLED].as_array_mut().ok_or(DAMAGED)?.push(id.into());
    }
    Ok(())
}

impl Store {
    pub fn extensions(&self) -> Result<Vec<Manifest>> {
        if !self.library() {
            return Err(OPEN_LIBRARY);
        }
        Ok(installed(&self.original.document)?
            .into_iter()
            .map(|(_, view)| view)
            .collect())
    }

    pub fn edit_extensions(&mut self, edit: ExtensionEdit, layout: &Layout) -> Result<()> {
        self.edit_catalogue(layout, |doc| apply(doc, edit))
    }

    pub(super) fn edit_catalogue(
        &mut self,
        layout: &Layout,
        change: impl FnOnce(&mut Value) -> Result<()>,
    ) -> Result<()> {
        if !self.library() {
            return Err(OPEN_LIBRARY);
        }
        // Keep the live note handles, overlays and session identity. Publish
        // with the normal encryption, revision checks and atomic replacement.
        let mut staged = self.clone();
        change(&mut Arc::make_mut(&mut staged.original).document)?;
        // A pending autosave may not have checkpointed the latest keystroke.
        // Recover those edits, never a catalogue change that failed to save.
        if self.changed(layout) {
            self.checkpoint(layout)?;
        }
        // Store::history always returns None for a library.
        staged.save(layout)?;
        *self = staged;
        Ok(())
    }
}

impl Profile {
    // For standalone workspaces only. Never unlock another document on an
    // extension's behalf or silently commit its pending recovery journal.
    pub(super) fn extension_library(&self) -> Result<Store> {
        if self.was_encrypted(self.personal()) {
            return Err(OPEN_LIBRARY);
        }
        let file = Store::open(&self.resolve(self.personal())?, None)
            .map_err(|e| if e == super::LOCKED { OPEN_LIBRARY } else { e })?;
        if file.store.recovered() || file.store.recovery_warning().is_some() {
            return Err(OPEN_LIBRARY);
        }
        Ok(file.store)
    }

    pub fn extensions(&self) -> Result<Vec<Manifest>> {
        self.extension_library()?.extensions()
    }

    pub fn edit_extensions(&self, edit: ExtensionEdit) -> Result<()> {
        let mut library = self.extension_library()?;
        let layout = library.original.layout.clone();
        library.edit_extensions(edit, &layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ExtensionEdit::{Enable, Install, Remove};
    use std::fs;

    fn view(id: &str) -> Value {
        json!({"apiVersion":1,"id":id,"name":"Meeting notes","html":"<p>Ready</p>",
            "commands":[{"scope":"note","id":"follow-up","noteTypes":["text"],"title":"Follow up"}],
            "permissions":["notes.append"]})
    }

    fn read(path: &Path) -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn install_commits_only_the_reviewed_manifest_and_never_grants_rights() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        Store::create_personal(profile.personal()).unwrap();
        let path = dir.path().join("view.JSON");
        let mut source = view("example.note");
        source["grants"] = json!(["notes.read"]);
        fs::write(&path, format!("\u{feff}{source}")).unwrap();
        let approved = Manifest::from_path(&path).unwrap();
        fs::write(path, view("replacement").to_string()).unwrap();
        profile.edit_extensions(Install(approved.clone())).unwrap();
        let document = read(profile.personal());
        assert!(document["plugins"][0].get("grants").is_none());
        assert_eq!(
            document["plugins"][0]["permissions"],
            json!(["notes.append"])
        );
        assert_eq!(profile.extensions().unwrap(), vec![approved.clone()]);
        let mut changed = approved;
        changed.permissions.push("invalid".into());
        assert!(profile.edit_extensions(Install(changed)).is_err());
        assert_eq!(read(profile.personal()), document);
    }

    #[test]
    fn installation_rejects_ambiguous_json_oversized_and_redirected_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("selected.json");
        fs::write(
            &path,
            br#"{"id":"a","\u0069d":"b","apiVersion":1,"name":"ok","html":"ok"}"#,
        )
        .unwrap();
        assert!(Manifest::from_path(&path).is_err());
        fs::File::create(&path)
            .unwrap()
            .set_len(legacy_history::SIZE as u64 + 1)
            .unwrap();
        assert_eq!(Manifest::from_path(&path).unwrap_err(), super::super::LARGE);
        fs::write(&path, view("example.note").to_string()).unwrap();
        let link = dir.path().join("link.json");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&path, &link).unwrap();
        #[cfg(windows)]
        if std::os::windows::fs::symlink_file(&path, &link).is_err() {
            return; // Windows may require developer mode to create a link.
        }
        assert!(Manifest::from_path(&link).is_err());
    }

    #[test]
    fn go_library_keeps_packs_unknown_fields_and_unsaved_note_edits_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let path = profile.personal();
        let mut old = view("Example.Note");
        old["future"] = json!({"number":9007199254740993u64});
        let mut future = view("unknown.version");
        future["permissions"] = json!(["future.permission"]);
        let document = json!({
            "version":3,"active":"personal","spaces":{
                "personal":{"areas":[],"notes":[{"id":"one","title":"Old title"}]},
                "inactive":{"areas":[],"notes":[{"id":"one","title":"Keep me"}]}
            },
            "plugins":[old,future],"other":{"preserve":true},
            "languagePacks":[{"id":"example.fr","type":"language","messages":{"Save":"Enregistrer"}}]
        });
        fs::write(path, document.to_string()).unwrap();
        let mut opened = Store::open(path, None).unwrap();
        let layout = Layout::capture(&opened.file.maps);
        let store = &mut opened.store;
        let views = store.extensions().unwrap();
        assert!(views[0].enabled && views[1].unavailable_reason.is_some());
        assert!(!views[1].enabled && views[1].html.is_empty() && views[1].commands.is_empty());
        for id in ["example.note", "Example.FR"] {
            let install = Install(Manifest::parse(&view(id)).unwrap());
            assert_eq!(
                store.edit_extensions(install, &layout).err(),
                Some(DUPLICATE)
            );
        }
        assert!(
            store
                .edit_extensions(Enable("unknown.version".into(), true), &layout)
                .is_err()
        );
        assert!(
            store
                .edit_extensions(Remove("example.fr".into()), &layout)
                .is_err()
        );
        assert_eq!(read(path), document);
        store.rename("one", None, "Checkpoint title").unwrap();
        store.checkpoint(&layout).unwrap();
        store.rename("one", None, "Edited title").unwrap();
        let id = views[0].id.clone();
        store
            .edit_extensions(Enable(id.clone(), false), &layout)
            .unwrap();
        assert!(!store.changed(&layout));
        assert!(store.pending_token().unwrap().is_none());
        assert!(!profile.extensions().unwrap()[0].enabled);
        assert_eq!(read(path)["plugins"], document["plugins"]);
        profile.edit_extensions(Enable(id.clone(), true)).unwrap();
        assert!(profile.extensions().unwrap()[0].enabled);
        let before = fs::read(path).unwrap();
        // Stale live library cannot publish against a newer device-local edit.
        assert!(store.edit_extensions(Remove(id.clone()), &layout).is_err());
        assert_eq!(fs::read(path).unwrap(), before);
        assert!(!store.extensions().unwrap()[0].enabled);
        profile.edit_extensions(Enable(id.clone(), false)).unwrap();
        profile.edit_extensions(Remove(id)).unwrap();
        let after = read(path);
        assert_eq!(after["plugins"], json!([future]));
        assert!(after.get(DISABLED).is_none());
        assert_eq!(
            after["spaces"]["personal"]["notes"][0]["title"],
            "Edited title"
        );
        assert_eq!(after["spaces"]["inactive"], document["spaces"]["inactive"]);
        for field in ["other", "languagePacks"] {
            assert_eq!(after[field], document[field]);
        }
        profile
            .edit_extensions(Remove("unknown.version".into()))
            .unwrap();
        assert!(profile.extensions().unwrap().is_empty());
    }

    #[test]
    fn encrypted_library_edits_keep_live_private_handles_and_manifest_confidential() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let path = profile.personal();
        fs::write(
            path,
            include_bytes!("../../fixtures/protected/library.json"),
        )
        .unwrap();
        let password = "workspace-fixture-only";
        let mut opened = Store::open(path, Some(password)).unwrap();
        let layout = Layout::capture(&opened.file.maps);
        let store = &mut opened.store;
        let mut private = store.unlock("log", "document-fixture-only").unwrap();
        let id = "confidential.extension";
        store
            .edit_extensions(Install(Manifest::parse(&view(id)).unwrap()), &layout)
            .unwrap();
        store
            .rename("log", Some(&mut private), "Encrypted edit")
            .unwrap();
        store
            .edit_extensions(Enable(id.into(), false), &layout)
            .unwrap();
        assert!(!fs::read_to_string(path).unwrap().contains(id));
        assert_eq!(profile.extensions(), Err(OPEN_LIBRARY));
        let next = Store::open(path, Some(password)).unwrap().store;
        assert_eq!(
            next.unlock("log", "document-fixture-only").unwrap().title(),
            "Encrypted edit"
        );
        assert!(
            next.extensions()
                .unwrap()
                .iter()
                .any(|v| v.id == id && !v.enabled)
        );
    }

    #[test]
    fn standalone_workspaces_cannot_supply_or_receive_plugins_or_consume_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let path = dir.path().join("Videron.space");
        let raw = json!({"areas":[],"notes":[],"plugins":[view("untrusted")]});
        fs::write(&path, raw.to_string()).unwrap();
        let mut space = Store::open(&path, None).unwrap();
        assert_eq!(space.store.extensions(), Err(OPEN_LIBRARY));
        let layout = Layout::capture(&space.file.maps);
        assert_eq!(
            space
                .store
                .edit_extensions(Remove("untrusted".into()), &layout)
                .err(),
            Some(OPEN_LIBRARY)
        );
        assert_eq!(read(&path), raw);
        let personal = profile.personal();
        let doc = json!({"version":3,"active":"personal","spaces":{"personal":{
            "areas":[],"notes":[{"id":"one","title":"Old title"}]
        }}});
        fs::write(personal, doc.to_string()).unwrap();
        let mut opened = Store::open(personal, None).unwrap();
        opened.store.rename("one", None, "Recovered title").unwrap();
        opened
            .store
            .checkpoint(&Layout::capture(&opened.file.maps))
            .unwrap();
        drop(opened);
        let install = Install(Manifest::parse(&view("user.chosen")).unwrap());
        assert_eq!(profile.edit_extensions(install), Err(OPEN_LIBRARY));
        assert_eq!(read(personal), doc);
        assert!(Store::open(personal, None).unwrap().store.recovered());
    }
}
