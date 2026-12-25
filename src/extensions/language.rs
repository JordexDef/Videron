//! Language manifests are dictionaries. They never enter the view host.
use super::{ENGLISH_TEMPLATE, Manifest};
use crate::atomic_file;
use icu_locale::{Locale, LocaleCanonicalizer};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::LazyLock,
};

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "Нужен языковой пакет с apiVersion 1";
const METADATA: &str = "Проверьте название и описание языкового пакета";
const LOCALE: &str = "Укажите код языка, например de или pt-BR";
const ENTRY: &str = "У каждой строки должен быть английский ключ и непустой текст перевода";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguagePack {
    pub id: String,
    pub name: String,
    pub description: String,
    pub locale: String,
    pub messages: std::sync::Arc<HashMap<String, String>>,
}

#[derive(Clone, Debug)]
pub enum InstalledFile {
    View(Manifest),
    Language(LanguagePack),
}

#[derive(Clone, Debug)]
pub enum LanguageEdit {
    Install(LanguagePack),
    Update(String, LanguagePack),
    Remove(String),
}

pub(crate) fn canonical_locale(tag: &str) -> Result<String> {
    // Intl.getCanonicalLocales uses hyphens. ICU also accepts underscores.
    if tag.len() > 128 || tag.contains('_') {
        return Err(LOCALE);
    }
    // ICU4X uses short language subtags. Intl also accepts the reserved
    // 5–8 letter form, for which only the remainder needs canonicalization.
    let language = tag.split('-').next().ok_or(LOCALE)?;
    let long =
        (5..=8).contains(&language.len()) && language.bytes().all(|b| b.is_ascii_alphabetic());
    let mut locale: Locale = if long {
        format!("und{}", &tag[language.len()..]).parse()
    } else {
        tag.parse()
    }
    .map_err(|_| LOCALE)?;
    LocaleCanonicalizer::new_extended().canonicalize(&mut locale);
    let mut code = locale.to_string();
    if long {
        code.replace_range(
            ..locale.id.language.as_str().len(),
            &language.to_ascii_lowercase(),
        );
    }
    Ok(code)
}

fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace()))
}

fn placeholders(s: &str) -> HashSet<&str> {
    static TOKEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\{[a-zA-Z_][a-zA-Z_0-9]*\}").unwrap());
    TOKEN.find_iter(s).map(|m| m.as_str()).collect()
}

impl LanguagePack {
    pub fn parse(value: &Value) -> Result<Self> {
        let fields = value.as_object().ok_or(INVALID)?;
        if value["apiVersion"].as_f64() != Some(1.0) || value["type"] != "language" {
            return Err(INVALID);
        }
        if fields.keys().any(|key| {
            !matches!(
                key.as_str(),
                "apiVersion" | "type" | "id" | "name" | "description" | "locale" | "messages"
            )
        }) {
            return Err("В языковом пакете есть неподдерживаемые поля");
        }
        let id = value["id"]
            .as_str()
            .filter(|s| Manifest::valid_id(s))
            .ok_or("Проверьте идентификатор расширения")?;
        let name = value["name"].as_str().ok_or(METADATA)?;
        let description = match value.get("description") {
            Some(text) => text.as_str().ok_or(METADATA)?,
            None => "",
        };
        if name.contains('\0')
            || trim(name).is_empty()
            || name.encode_utf16().count() > 128
            || description.encode_utf16().count() > 2048
        {
            return Err(METADATA);
        }
        let locale = canonical_locale(value["locale"].as_str().ok_or(LOCALE)?)?;
        if matches!(locale.as_str(), "ru" | "en") {
            return Err("Этот язык уже встроен в приложение");
        }
        let entries = value["messages"]
            .as_object()
            .ok_or("В поле messages нужен словарь переводов")?;
        if !(1..=8192).contains(&entries.len()) {
            return Err("Словарь должен содержать от 1 до 8192 строк");
        }
        let mut messages = HashMap::with_capacity(entries.len());
        let mut size = 0;
        for (key, entry) in entries {
            let text = entry.as_str().ok_or(ENTRY)?;
            // Count UTF-16 code units as the Go frontend does. Keep whitespace
            // in the actual strings, including keys made from UI fragments.
            for (s, limit) in [(key.as_str(), 4096), (text, 16384)] {
                let len = s.encode_utf16().count();
                if trim(s).is_empty() || s.contains('\0') || len > limit {
                    return Err(ENTRY);
                }
                size += len;
            }
            if size > 2 * 1024 * 1024 {
                return Err("Словарь переводов слишком большой");
            }
            if key != text
                && (key.contains('{') || text.contains('{'))
                && placeholders(key) != placeholders(text)
            {
                return Err("Сохраните имена переменных в переводе строки");
            }
            messages.insert(key.clone(), text.to_owned());
        }
        Ok(Self {
            id: id.into(),
            name: trim(name).into(),
            description: description.into(),
            locale,
            messages: messages.into(),
        })
    }

    pub(crate) fn record(&self) -> Result<Value> {
        let value = json!({
            "apiVersion": 1, "type": "language", "id": self.id, "name": self.name,
            "description": self.description, "locale": self.locale, "messages": self.messages.as_ref(),
        });
        if &Self::parse(&value)? != self {
            return Err("Манифест изменился. Откройте его заново");
        }
        Ok(value)
    }
}

/// Only publish baked-in English strings, even when a private pack is active.
pub fn save_language_template(path: &Path) -> Result<()> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        return Err("Сохраните шаблон языка в файле .json");
    }
    atomic_file::write(path, ENGLISH_TEMPLATE.as_bytes(), None).map_err(|error| match error {
        atomic_file::EXISTS => error,
        _ => "Не удалось сохранить шаблон языка",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn sample() -> Value {
        json!({
            "apiVersion":1, "type":"language", "id":"example.pt", "locale":"pt-br",
            "name":"  Português  ", "messages":{
                "Move {note} to {area}": "Em {area}, mover {note} ({note})",
                " Task ": " Tarefa ", "__proto__":"texto", "constructor":"construtor"
            }
        })
    }

    #[test]
    fn locale_aliases_fragments_and_named_placeholders_follow_the_go_frontend() {
        let pack = LanguagePack::parse(&sample()).unwrap();
        assert_eq!(pack.locale, "pt-BR");
        assert_eq!(pack.name, "Português");
        assert!(pack.description.is_empty());
        assert_eq!(pack.messages[" Task "], " Tarefa ");
        assert_eq!(pack.messages["__proto__"], "texto");
        assert_eq!(pack.messages["constructor"], "construtor");
        assert_eq!(LanguagePack::parse(&pack.record().unwrap()).unwrap(), pack);
        assert_eq!(canonical_locale("IW-il").unwrap(), "he-IL");
        assert_eq!(canonical_locale("zh-hant-tw").unwrap(), "zh-Hant-TW");
        assert_eq!(canonical_locale("Abcde-br").unwrap(), "abcde-BR");
        for tag in ["", "a", "de_DE", "not_a_locale", "fr--CA", " DE", "fr-"] {
            assert!(canonical_locale(tag).is_err(), "{tag}");
        }
    }

    #[test]
    fn only_data_manifests_with_nonempty_translations_and_matching_names_are_valid() {
        for (field, invalid) in [
            ("apiVersion", json!("1")),
            ("type", json!("view")),
            ("id", json!("ViDERon.TAG-spectrum")),
            ("id", json!("bad id")),
            ("name", json!("\u{feff} \t")),
            ("name", json!("Name\0")),
            ("name", json!("📝".repeat(65))),
            ("description", Value::Null),
            ("description", json!("x".repeat(2049))),
            ("locale", json!("en")),
            ("locale", json!("RU")),
            ("locale", json!("eng")),
            ("locale", json!(format!("pt-x{}", "-ab".repeat(42)))),
            ("html", json!("<p>Test</p>")),
            ("script", json!("1")),
            ("permissions", json!([])),
            ("commands", json!([])),
            ("messages", json!([])),
            ("messages", json!({})),
            ("messages", json!({"Task":{"text":"Tarefa"}})),
            ("messages", json!({"Task":" \t"})),
            ("messages", json!({"":"Blank"})),
            ("messages", json!({"Task":"Tarefa\0"})),
            ("messages", json!({"Task":"📝".repeat(8193)})),
            ("messages", json!({"Move {note} to {area}":"Mover {note}"})),
            ("messages", json!({"Task":"Tarefa {name}"})),
            ("messages", json!({"Task {_n1}":"Tarefa {_N1}"})),
        ] {
            let mut raw = sample();
            raw[field] = invalid;
            assert!(LanguagePack::parse(&raw).is_err(), "{field}");
        }
    }

    #[test]
    fn dictionary_limits_include_every_key_and_count_utf16_code_units() {
        let mut raw = sample();
        raw["messages"] = json!({"Task":"📝".repeat(8192)});
        assert!(LanguagePack::parse(&raw).is_ok());
        raw["messages"] = json!({});
        for i in 0..128 {
            raw["messages"][format!("{i:04}")] = json!("x".repeat(16384 - 4));
        }
        assert!(LanguagePack::parse(&raw).is_ok());
        raw["messages"]["one more"] = json!("a");
        assert!(LanguagePack::parse(&raw).is_err());
        raw["messages"] = json!({});
        for i in 0..8192 {
            raw["messages"][i.to_string()] = json!("x");
        }
        assert!(LanguagePack::parse(&raw).is_ok());
        raw["messages"]["one more"] = json!("x");
        assert!(LanguagePack::parse(&raw).is_err());
    }

    #[test]
    fn exported_template_imports_verbatim_and_never_replaces_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Videron.language.json");
        save_language_template(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), ENGLISH_TEMPLATE);
        let template = LanguagePack::from_path(&path).unwrap();
        assert_eq!(template.locale, "und");
        assert!(template.messages.iter().all(|(k, v)| k == v));
        assert!(template.messages.contains_key(" (copy)"));
        fs::write(&path, "existing").unwrap();
        assert_eq!(save_language_template(&path), Err(atomic_file::EXISTS));
        assert_eq!(fs::read(&path).unwrap(), b"existing");
        assert!(save_language_template(&dir.path().join("Videron.space")).is_err());
    }
}
