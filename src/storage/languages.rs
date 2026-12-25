//! The personal library owns translations. Only a locale tag lives outside
//! it, so the first unlock prompt can use an available built-in language.
use super::{
    Layout, Result, Store, atomic_file,
    extensions::{DUPLICATE, OPEN_LIBRARY, check_install_id, read_manifest, rows},
    legacy_history::{Directory, MISSING},
};
use crate::{
    extensions::{InstalledFile, LanguageEdit, LanguagePack, Manifest, language::canonical_locale},
    profile::Profile,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, path::Path};

const PACKS: &str = "languagePacks";
const DAMAGED: &str = "Проверьте список языковых пакетов в личной библиотеке";
const UNAVAILABLE: &str = "Языковой пакет недоступен. Откройте список заново";
const DUPLICATE_LOCALE: &str = "Пакет для этого языка уже установлен";
const PREFERENCE: &str = "interface-language.json";
const LIMIT: usize = 1024;
const SAVE: &str = "Не удалось сохранить выбор языка на этом устройстве";

impl InstalledFile {
    pub fn from_path(path: &Path) -> Result<Self> {
        let value = read_manifest(path)?;
        if value["type"] == "language" {
            LanguagePack::parse(&value).map(Self::Language)
        } else {
            Manifest::parse(&value).map(Self::View)
        }
    }
}

impl LanguagePack {
    pub fn from_path(path: &Path) -> Result<Self> {
        Self::parse(&read_manifest(path)?)
    }
}

fn installed(doc: &Value) -> Result<Vec<LanguagePack>> {
    let mut ids = HashSet::new();
    for view in rows(doc, "plugins")? {
        if view["type"] == "language" {
            return Err(DAMAGED);
        }
        if let Some(id) = view["id"].as_str() {
            ids.insert(id.to_ascii_lowercase());
        }
    }
    let mut locales = HashSet::new();
    let mut packs = Vec::new();
    for item in rows(doc, PACKS)? {
        let pack = LanguagePack::parse(item)?;
        if !ids.insert(pack.id.to_ascii_lowercase()) {
            return Err(DUPLICATE);
        }
        if !locales.insert(pack.locale.clone()) {
            return Err(DUPLICATE_LOCALE);
        }
        packs.push(pack);
    }
    Ok(packs)
}

fn apply(doc: &mut Value, edit: LanguageEdit) -> Result<()> {
    let packs = installed(doc)?;
    let index = |id: &str| packs.iter().position(|p| p.id == id).ok_or(UNAVAILABLE);
    match edit {
        LanguageEdit::Install(pack) => {
            check_install_id(doc, &pack.id)?;
            if packs.iter().any(|p| p.locale == pack.locale) {
                return Err(DUPLICATE_LOCALE);
            }
            if doc.get(PACKS).is_none() {
                doc[PACKS] = json!([]);
            }
            doc[PACKS]
                .as_array_mut()
                .ok_or(DAMAGED)?
                .push(pack.record()?);
        }
        LanguageEdit::Update(id, pack) => {
            let i = index(&id)?;
            if pack.id != id || pack.locale != packs[i].locale {
                return Err("Выберите пакет с тем же идентификатором и кодом языка");
            }
            doc[PACKS][i] = pack.record()?;
        }
        LanguageEdit::Remove(id) => {
            let items = doc[PACKS].as_array_mut().ok_or(UNAVAILABLE)?;
            items.remove(index(&id)?);
            if items.is_empty() {
                doc.as_object_mut().ok_or(DAMAGED)?.shift_remove(PACKS);
            }
        }
    }
    Ok(())
}

impl Store {
    pub fn language_packs(&self) -> Result<Vec<LanguagePack>> {
        if !self.library() {
            return Err(OPEN_LIBRARY);
        }
        installed(&self.original.document)
    }

    pub fn extension_catalogue(&self) -> Result<(Vec<Manifest>, Vec<LanguagePack>)> {
        Ok((self.extensions()?, self.language_packs()?))
    }

    pub fn edit_languages(&mut self, edit: LanguageEdit, layout: &Layout) -> Result<()> {
        self.edit_catalogue(layout, |doc| apply(doc, edit))
    }
}

impl Profile {
    pub fn language_packs(&self) -> Result<Vec<LanguagePack>> {
        self.extension_library()?.language_packs()
    }

    pub fn extension_catalogue(&self) -> Result<(Vec<Manifest>, Vec<LanguagePack>)> {
        self.extension_library()?.extension_catalogue()
    }

    pub fn edit_languages(&self, edit: LanguageEdit) -> Result<()> {
        let mut library = self.extension_library()?;
        let layout = library.original.layout.clone();
        library.edit_languages(edit, &layout)
    }

    fn language_bytes(&self) -> Result<Option<Vec<u8>>> {
        let dir = self.personal().parent().ok_or(SAVE)?;
        match Directory::root(dir).and_then(|d| d.bytes(PREFERENCE.as_ref(), LIMIT)) {
            Ok(data) => Ok(Some(data)),
            Err(MISSING) => Ok(None),
            Err(_) => Err(SAVE),
        }
    }

    pub fn preferred_language(&self) -> String {
        self.language_bytes()
            .ok()
            .flatten()
            .and_then(|data| serde_json::from_slice::<String>(&data).ok())
            .and_then(|code| canonical_locale(&code).ok())
            .unwrap_or_else(|| "ru".into())
    }

    /// Selection is checked against the live library by the caller. A
    /// password prompt temporarily using English must not reset this file.
    pub fn set_preferred_language(&self, locale: &str) -> Result<()> {
        let code = canonical_locale(locale)?;
        let path = self.personal().with_file_name(PREFERENCE);
        let digest = self.language_bytes()?.map(|s| Sha256::digest(s).into());
        let data = serde_json::to_vec(&code).map_err(|_| SAVE)?;
        atomic_file::write_limited(&path, &data, digest, LIMIT).map_err(|_| SAVE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::ExtensionEdit;
    use LanguageEdit::{Install, Remove, Update};
    use std::fs;

    fn pack(id: &str, locale: &str) -> LanguagePack {
        LanguagePack::parse(&json!({
            "apiVersion":1, "type":"language", "id":id, "name":"Português",
            "locale":locale, "messages":{"Task":"Tarefa", "New note":"Nova nota"}
        }))
        .unwrap()
    }

    fn read(path: &Path) -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn picker_dispatches_once_and_a_reviewed_pack_cannot_be_swapped_for_a_view() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        Store::create_personal(profile.personal()).unwrap();
        let source = dir.path().join("pack.JSON");
        let raw = pack("example.pt", "pt-br").record().unwrap();
        fs::write(&source, format!("\u{feff}{raw}")).unwrap();
        let InstalledFile::Language(approved) = InstalledFile::from_path(&source).unwrap() else {
            panic!("expected language pack");
        };
        let view = json!({"id":"example.view","apiVersion":1,"name":"View","html":"<p>OK</p>"});
        fs::write(&source, view.to_string()).unwrap();
        assert!(matches!(
            InstalledFile::from_path(&source),
            Ok(InstalledFile::View(_))
        ));
        assert!(LanguagePack::from_path(&source).is_err());
        profile.edit_languages(Install(approved)).unwrap();
        assert_eq!(read(profile.personal())[PACKS], json!([raw]));
        assert!(profile.extensions().unwrap().is_empty());
        assert_eq!(profile.preferred_language(), "ru");
        fs::write(
            &source,
            raw.to_string()
                .replace(r#""Task":"Tarefa""#, r#""Task":"one","Task":"two""#),
        )
        .unwrap();
        assert!(InstalledFile::from_path(&source).is_err());
    }

    #[test]
    fn catalogue_enforces_unique_ids_and_locales_and_updates_only_the_selected_pack() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let path = profile.personal();
        // A stored Go catalogue, not a document produced by our own serializer.
        let go = json!({
            "languagePacks":[{"apiVersion":1,"type":"language","id":"example.pt",
                "name":"Português","locale":"pt-BR","messages":{"Task":"Tarefa","New note":"Nova nota"}}],
            "version":3,"active":"personal","spaces":{"personal":{"areas":[],
                "notes":[{"id":"one","title":"Old title"}]}},
            "plugins":[{"id":"example.view","apiVersion":1,"name":"View","html":"<p>OK</p>",
                "permissions":["future.permission"]}],
            "other":{"preserve":true}
        });
        let mut pt = pack("example.pt", "pt-BR");
        fs::write(path, go.to_string()).unwrap();
        let (views, packs) = profile.extension_catalogue().unwrap();
        assert!(views[0].unavailable_reason.is_some());
        assert_eq!(packs, vec![pt.clone()]);
        let mut changed = pt.clone();
        std::sync::Arc::make_mut(&mut changed.messages).insert("Move {id}".into(), "Mover".into());
        for edit in [
            Install(pack("EXAMPLE.VIEW", "fr")),
            Install(pack("EXAMPLE.PT", "fr")),
            Install(pack("example.other", "pt-br")),
            Update(pt.id.clone(), pack("example.PT", "pt-br")),
            Update(pt.id.clone(), pack("example.pt", "fr")),
            Update(pt.id.clone(), changed),
            Remove("missing".into()),
        ] {
            assert!(profile.edit_languages(edit).is_err());
        }
        let view = Manifest::parse(&json!({
            "id":"EXAMPLE.pt","apiVersion":1,"name":"Another view","html":"<p>OK</p>"
        }))
        .unwrap();
        assert_eq!(
            profile.edit_extensions(ExtensionEdit::Install(view)),
            Err(DUPLICATE)
        );
        assert_eq!(read(path), go);
        let mut opened = Store::open(path, None).unwrap();
        let layout = Layout::capture(&opened.file.maps);
        opened.store.rename("one", None, "Edited title").unwrap();
        std::sync::Arc::make_mut(&mut pt.messages).insert("Task".into(), "Atividade".into());
        opened
            .store
            .edit_languages(Update(pt.id.clone(), pt.clone()), &layout)
            .unwrap();
        assert_eq!(profile.language_packs().unwrap(), vec![pt.clone()]);
        let restarted = Profile::load_in(dir.path()).unwrap();
        let (views, packs) = restarted.extension_catalogue().unwrap();
        assert_eq!(views.len(), 1);
        assert!(views[0].unavailable_reason.is_some());
        assert_eq!(packs, vec![pt.clone()]);
        assert_eq!(
            read(path)["spaces"]["personal"]["notes"][0]["title"],
            "Edited title"
        );
        profile.edit_languages(Remove(pt.id.clone())).unwrap();
        let after = read(path);
        assert!(after.get(PACKS).is_none());
        assert_eq!(after["plugins"], go["plugins"]);
        assert_eq!(after["other"], go["other"]);
        assert!(opened.store.edit_languages(Remove(pt.id), &layout).is_err());
        assert_eq!(read(path), after);
    }

    #[test]
    fn only_a_locale_tag_survives_outside_the_locked_library() {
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
        let private = pack("private.dictionary", "pt-br");
        opened
            .store
            .edit_languages(Install(private.clone()), &layout)
            .unwrap();
        profile.set_preferred_language("pt-br").unwrap();
        assert_eq!(read(&dir.path().join(PREFERENCE)), "pt-BR");
        let next = Profile::load_in(dir.path()).unwrap();
        assert_eq!(next.preferred_language(), "pt-BR");
        assert_eq!(next.language_packs(), Err(OPEN_LIBRARY));
        assert_eq!(
            next.edit_languages(Remove(private.id.clone())),
            Err(OPEN_LIBRARY)
        );
        assert!(next.set_preferred_language("pt_BR").is_err());
        assert_eq!(next.preferred_language(), "pt-BR");
        let raw = fs::read_to_string(path).unwrap();
        assert!(!raw.contains(&private.id) && !raw.contains("Tarefa"));
        let reopened = Store::open(path, Some(password)).unwrap();
        assert_eq!(reopened.store.language_packs().unwrap(), vec![private]);
        next.set_preferred_language("en").unwrap();
        assert_eq!(profile.preferred_language(), "en");
    }

    #[test]
    fn standalone_workspaces_cannot_supply_or_receive_dictionaries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Videron.space");
        let untrusted = pack("untrusted", "pt");
        let doc = json!({"areas":[],"notes":[],"languagePacks":[untrusted.record().unwrap()]});
        fs::write(&path, doc.to_string()).unwrap();
        let mut opened = Store::open(&path, None).unwrap();
        assert_eq!(opened.store.language_packs(), Err(OPEN_LIBRARY));
        let layout = Layout::capture(&opened.file.maps);
        assert_eq!(
            opened.store.edit_languages(Remove(untrusted.id), &layout),
            Err(OPEN_LIBRARY)
        );
        assert_eq!(read(&path), doc);
    }
}
