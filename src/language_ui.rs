//! A window owns its active translator. Rendering borrows it through a weak
//! binding on GPUI's foreground thread. Locking drops the private dictionary
//! and all cached labels together, even if a different window renders next.
use super::*;
use std::{cell::RefCell, collections::HashMap, rc::Weak};
use videron_map::{extensions::LanguagePack, i18n::Translator};

struct Labels {
    dictionary: Translator,
    name: String,
    cache: RefCell<HashMap<&'static str, SharedString>>,
}
thread_local! {
    static CURRENT:RefCell<Weak<Labels>> = const { RefCell::new(Weak::new()) };
}
fn active() -> Option<Rc<Labels>> {
    CURRENT.with(|c| c.borrow().upgrade())
}

pub(crate) fn tr(key: &'static str) -> SharedString {
    let Some(labels) = active() else {
        return shortcuts::label(key).into_owned().into();
    };
    if labels.dictionary.locale() == "ru"
        && !(cfg!(target_os = "macos") && shortcuts::has_shortcut(key))
    {
        return key.into();
    }
    labels
        .cache
        .borrow_mut()
        .entry(key)
        .or_insert_with(|| {
            shortcuts::label(labels.dictionary.text(key))
                .into_owned()
                .into()
        })
        .clone()
}
pub(crate) fn tr_owned(key: &str) -> String {
    let labels = active();
    let text = labels.as_ref().map_or(key, |l| l.dictionary.text(key));
    shortcuts::label(text).into_owned()
}
pub(crate) fn grouped_count(value: usize, locale: &str) -> String {
    let separator = match locale.split(['-', '_']).next().unwrap_or_default() {
        "ru" | "uk" | "pl" | "cs" | "sv" | "fi" => '\u{a0}',
        "fr" => '\u{202f}',
        "de" | "nl" | "es" | "it" | "pt" => '.',
        _ => ',',
    };
    let mut count = value.to_string();
    for index in (1..=count.len().saturating_sub(3)).rev().step_by(3) {
        count.insert(index, separator);
    }
    count
}

pub(crate) fn tr_format(key: &str, params: &[(&str, &str)]) -> String {
    let labels = active();
    let text = labels.as_ref().map_or(key, |l| l.dictionary.text(key));
    Translator::interpolate(&shortcuts::label(text), params)
}

#[derive(Default)]
pub(super) struct State {
    preferred: String,
    labels: Option<Rc<Labels>>,
}
impl State {
    pub fn bind(&self) {
        CURRENT.with(|c| {
            *c.borrow_mut() = self.labels.as_ref().map(Rc::downgrade).unwrap_or_default()
        });
    }
    pub fn locale(&self) -> &str {
        self.labels.as_ref().map_or("ru", |l| l.dictionary.locale())
    }
    pub fn name(&self) -> &str {
        self.labels.as_ref().map_or("Русский", |l| l.name.as_str())
    }
    pub fn start(&mut self, locale: String) {
        self.preferred = locale;
        self.reset();
    }
    pub fn reset(&mut self) {
        if self.preferred.is_empty() {
            self.preferred = "ru".into()
        }
        self.apply(&[]);
    }
    pub fn apply(&mut self, packs: &[LanguagePack]) {
        let pack = packs.iter().find(|p| p.locale == self.preferred);
        let dictionary = Translator::new(&self.preferred, pack);
        let name = match dictionary.locale() {
            "ru" => "Русский".into(),
            "en" => "English".into(),
            _ => pack.unwrap().name.clone(),
        };
        self.labels = Some(Rc::new(Labels {
            dictionary,
            name,
            cache: Default::default(),
        }));
        self.bind();
    }
    pub fn select(&mut self, locale: String, packs: &[LanguagePack]) {
        self.preferred = locale;
        self.apply(packs)
    }
}

impl MapView {
    // Map labels are a transient projection. Always consult the source note:
    // a literal title like "Без названия" belongs to its author, even when it
    // is identical to the UI fallback. Never write these labels to a note.
    pub(super) fn translate_node_labels(&mut self, previous: Option<&str>) {
        let Some(store) = self.io.store.as_mut() else {
            return;
        };
        let locale = self.library.language.locale();
        if let Some(maps) = self.maps.get_mut(FOLDERS..) {
            store.project_demo_text(maps, locale);
        }
        if previous.is_none() && locale == "ru" {
            return;
        }
        // Skip document lookups for named nodes. Check the original placeholder
        // too, since undo can restore a projection loaded in Russian.
        let previous = previous.unwrap_or("Без названия");
        let empty = tr("Без названия");
        let locked = tr("Зашифрованная заметка");
        for map in self.maps.iter_mut().skip(FOLDERS) {
            for node in &mut map.scene.nodes {
                let text = if node.locked {
                    &locked
                } else if (node.title == previous || node.title == "Без названия")
                    && store
                        .public_title(&node.id)
                        .is_some_and(|s| s.trim().is_empty())
                {
                    &empty
                } else {
                    continue;
                };
                if node.title != text.as_str() {
                    node.title.clear();
                    node.title.push_str(text);
                }
            }
        }
    }

    pub(super) fn refresh_language(&mut self, previous: &str) {
        if self.maps.len() <= FOLDERS {
            return;
        }
        self.translate_node_labels(Some(previous));
        if self
            .io
            .store
            .as_ref()
            .is_some_and(|s| s.active() == Some("demo"))
        {
            self.editors.refresh_demo = self.editors.current.is_some();
            self.search.invalidate_map();
        }
        self.explorer
            .refresh_names(&self.maps[FOLDERS..], self.io.store.as_ref());
        self.explorer.tiles.invalidate();
        self.layers = Rc::default();
    }

    // Pack data comes exclusively from the personal library. The preferred
    // locale alone is available before authentication.
    pub(super) fn restore_language(&mut self, cx: &mut Context<Self>) {
        let state = &self.library.language;
        if state.preferred.is_empty() || state.preferred == state.locale() {
            return;
        }
        let Some(profile) = self.library.profile.clone() else {
            return;
        };
        let Some(store) = &self.io.store else { return };
        let library = store.library().then(|| store.clone());
        let Some(labels) = state.labels.as_ref().map(Rc::downgrade) else {
            return;
        };
        let ticket = session::epoch(cx);
        let task = cx.background_spawn(async move {
            match library {
                Some(store) => store.language_packs(),
                None => profile.language_packs(),
            }
        });
        cx.spawn(async move |view, cx| {
            let Ok(packs) = task.await else { return };
            let _ = view.update(cx, |v, cx| {
                if session::valid(ticket, cx) && labels.upgrade().is_some() && !v.shielded() {
                    let previous = tr("Без названия");
                    v.library.language.apply(&packs);
                    v.refresh_language(&previous);
                    cx.notify()
                }
            });
        })
        .detach();
    }
}

// Generated filenames and Markdown must never interpolate arbitrary strings
// from installed packs. Carry only the trusted built-in language to workers.
pub(crate) fn output_language() -> Translator {
    Translator::new(if russian() { "ru" } else { "en" }, None)
}

pub(crate) fn russian() -> bool {
    active().is_none_or(|l| l.dictionary.locale() == "ru")
}
