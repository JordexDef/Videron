//! Only interface labels explicitly passed by the UI are translated.
//! Document text, identifiers, shortcuts and filenames are never input to a
//! dictionary lookup. English keys also work in partial Go language packs.
use crate::extensions::LanguagePack;
use regex::Regex;
use std::{collections::HashMap, sync::LazyLock};

static ENGLISH: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../assets/language-map.json"))
        .expect("bundled language catalogue")
});
// Language packs are keyed by English phrases. Keep installed translations
// working across copy edits, without applying an old key to unrelated labels
// which happen to have the same new English text.
static PREVIOUS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../assets/language-aliases.json"))
        .expect("bundled language aliases")
});
static TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{([a-zA-Z_][a-zA-Z_0-9]*)\}").unwrap());

pub struct Translator {
    locale: String,
    messages: std::sync::Arc<HashMap<String, String>>,
}

impl Translator {
    pub fn new(locale: &str, pack: Option<&LanguagePack>) -> Self {
        if locale == "ru" || locale == "en" {
            return Self {
                locale: locale.into(),
                messages: Default::default(),
            };
        }
        let Some(pack) = pack.filter(|p| p.locale == locale) else {
            return Self::new("en", None);
        };
        Self {
            locale: locale.into(),
            messages: pack.messages.clone(),
        }
    }

    pub fn locale(&self) -> &str {
        &self.locale
    }

    pub fn text<'a>(&'a self, ru: &'a str) -> &'a str {
        if self.locale == "ru" {
            return ru;
        }
        let english = ENGLISH.get(ru).map_or(ru, String::as_str);
        if self.messages.is_empty() {
            return english;
        }
        self.messages
            .get(english)
            .or_else(|| {
                let old = PREVIOUS.get(ru)?;
                self.messages.get(old).filter(|text| *text != old)
            })
            .map_or(english, String::as_str)
    }

    /// Interpolate exactly once. Values containing braces remain literal.
    pub fn format(&self, ru: &str, params: &[(&str, &str)]) -> String {
        Self::interpolate(self.text(ru), params)
    }

    /// Substitute parameters after any platform-specific presentation changes.
    pub fn interpolate(text: &str, params: &[(&str, &str)]) -> String {
        if params.is_empty() || !text.contains('{') {
            return text.to_owned();
        }
        let mut result = String::with_capacity(text.len());
        let mut offset = 0;
        for cap in TOKEN.captures_iter(text) {
            let item = cap.get(0).unwrap();
            result.push_str(&text[offset..item.start()]);
            result.push_str(
                params
                    .iter()
                    .find(|(k, _)| *k == &cap[1])
                    .map_or(item.as_str(), |(_, value)| *value),
            );
            offset = item.end();
        }
        result.push_str(&text[offset..]);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::ENGLISH_TEMPLATE;
    use serde_json::json;
    #[test]
    fn template_has_all_english_keys_and_only_english_defaults() {
        let template =
            LanguagePack::parse(&serde_json::from_str(ENGLISH_TEMPLATE).unwrap()).unwrap();
        assert!(template.messages.len() >= 2013);
        for english in ENGLISH.values() {
            assert_eq!(template.messages.get(english), Some(english), "{english}");
        }
        assert!(template.messages.iter().all(|(k, v)| k == v));
    }
    #[test]
    fn original_pack_keys_still_work_and_current_keys_take_priority() {
        let mut data = json!({
            "apiVersion": 1, "id": "example.fr", "locale": "fr",
            "type": "language", "name": "Français",
            "messages": {"Until closed":"Jusqu’à la fermeture", "When I leave this space":"When I leave this space"}
        });
        let translate = |data: &serde_json::Value| {
            let pack = LanguagePack::parse(data).unwrap();
            Translator::new("fr", Some(&pack))
        };
        let old = translate(&data);
        assert_eq!(old.text("До закрытия"), "Jusqu’à la fermeture");
        assert_eq!(old.text("До смены пространства"), "Until I switch spaces");
        data["messages"]["Until I close the note"] = json!("Tant que la note reste ouverte");
        assert_eq!(
            translate(&data).text("До закрытия"),
            "Tant que la note reste ouverte"
        );
    }

    #[test]
    fn english_dialogs_distinguish_actions_and_keep_interpolated_counts() {
        let en = Translator::new("en", None);
        for (ru, expected) in [
            ("Повторить", "Redo"),
            ("Повторить попытку", "Retry"),
            ("Пароль заметки", "Note password"),
            ("Разблокировать", "Unlock"),
            ("До закрытия", "Until I close the note"),
            ("До смены пространства", "Until I switch spaces"),
            ("Убрать рамку", "Remove frame"),
            ("Удалить выбранное…", "Delete selection…"),
            ("Подробности", "Details"),
            ("Синхронизировано", "Synced"),
            ("Нет подключения", "Not connected"),
            ("Папка сверена", "Folder checked"),
            ("Сверяю с сервером…", "Syncing…"),
            ("Обмен приостановлен", "Sync paused"),
            ("Параметры подключения", "Connection settings"),
            ("Холсты", "Canvases"),
            ("Место в сетке", "Grid cell"),
            ("Проверить обновления", "Check for updates"),
        ] {
            assert_eq!(en.text(ru), expected);
        }
        assert_eq!(
            en.format(
                "Будут удалены заметки ({count}) и рисунки ({drawings}). Ctrl+Z вернёт их вместе со связями.",
                &[("drawings", "1"), ("count", "12")],
            ),
            "Notes (12) and drawings (1) will be deleted. Press Ctrl+Z to restore them and their links."
        );
        assert_eq!(
            en.format("Доступна версия {version}", &[("version", "1.2.3")]),
            "Version 1.2.3 is available"
        );
    }

    #[test]
    fn partial_pack_uses_english_and_respects_whitespace_and_reordered_arguments() {
        let pack=LanguagePack::parse(&json!({"apiVersion":1,"id":"example.fr","locale":"fr","type":"language","name":"Français",
            "messages":{"Map":"Carte"," {title} ({count}) ":" {count} · {title} "," (copy)":" (copie)"}})).unwrap();
        let fr = Translator::new("fr", Some(&pack));
        assert_eq!(fr.text("Карта"), "Carte");
        assert_eq!(fr.text("Настройки"), "Settings");
        assert_eq!(fr.text(" (copy)"), " (copie)");
        assert_eq!(
            fr.format(
                " {title} ({count}) ",
                &[("title", "{count}"), ("count", "4")]
            ),
            " 4 · {count} "
        );
        assert_eq!(Translator::new("fr", None).text("Карта"), "Map");
        assert_eq!(Translator::new("ru", Some(&pack)).text("Карта"), "Карта");
    }
}
