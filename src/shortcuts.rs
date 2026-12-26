//! Command keys only. Keep the platform's text and IME events untouched.
use gpui::{KeyDownEvent, Keystroke, Window};

/// Only decorate interface strings. Values entered by the user must never
/// go through this conversion, including parameters in localized messages.
pub(crate) fn label(text: &str) -> std::borrow::Cow<'_, str> {
    if cfg!(target_os = "macos") && has_shortcut(text) {
        mac_label(text).into()
    } else {
        text.into()
    }
}

pub(crate) fn has_shortcut(text: &str) -> bool {
    text.contains("Ctrl+") || text.contains("Alt+") || text.contains("Shift+")
}

fn mac_label(text: &str) -> String {
    // Keep Control for tab switching, column selection and Move. Command-M
    // and Command-H belong to macOS, so show the alternative for Replace.
    text.replace("Ctrl+Shift+Tab", "⌃⇧Tab")
        .replace("Ctrl+Tab", "⌃Tab")
        .replace("Ctrl+Space", "⌃Space")
        .replace("Ctrl+M", "⌃M")
        .replace("Ctrl+H", "⌥⌘F")
        .replace("Ctrl+Alt+Shift+", "⌥⇧⌘")
        .replace("Ctrl+Alt+", "⌥⌘")
        .replace("Ctrl+Shift+", "⇧⌘")
        .replace("Ctrl+", "⌘")
        .replace("Shift+", "⇧")
        .replace("Alt+", "⌥")
}

/// A preedit can outlive the key that started it. During that interval the
/// platform may send Delete, Enter or Esc without prefer_character_input.
/// Only inspect the active focus path, never a hidden or unfocused draft.
pub(crate) const PREEDIT: &str = "VideronPreedit";

pub(crate) fn composing(w: &Window) -> bool {
    w.context_stack().iter().any(|c| c.contains(PREEDIT))
}

pub(crate) fn command(k: &Keystroke) -> bool {
    (k.modifiers.control || k.modifiers.platform) && !k.modifiers.alt
}

/// AltGr can arrive as Ctrl+Alt. Leave non-printable chords such as
/// Ctrl+Alt+Enter (Replace all) available to their explicit handlers.
pub(crate) fn prefers_text(e: &KeyDownEvent) -> bool {
    let k = &e.keystroke;
    e.prefer_character_input
        || (k.modifiers.control
            && k.modifiers.alt
            && k.key_char
                .as_deref()
                .is_some_and(|s| s.chars().any(|c| !c.is_control())))
}

/// Some(true) opens replacement. Keep AltGr and shifted shortcuts available
/// for native input, even on keyboards with a Cyrillic layout.
pub(crate) fn find_mode(k: &Keystroke) -> Option<bool> {
    let m = k.modifiers;
    if m.shift {
        return None;
    }
    if cfg!(target_os = "macos") && m.platform && m.alt && !m.control && physical(k) == "f" {
        return Some(true);
    }
    if command(k) {
        match physical(k) {
            "f" => return Some(false),
            "h" if !cfg!(target_os = "macos") || !m.platform => return Some(true),
            _ => {}
        }
    }
    None
}

pub(crate) fn replace_all(k: &Keystroke) -> bool {
    let m = k.modifiers;
    k.key == "enter" && m.alt && (m.control || m.platform) && !m.shift
}

/// Leave global focus traversal and help to the shell before changing any
/// temporary editor state (a selected grip, a completion menu, a table cell).
pub(crate) fn shell_key(e: &KeyDownEvent) -> bool {
    let k = &e.keystroke;
    matches!(k.key.as_str(), "f1" | "f6" | "f8") || (k.key == "tab" && command(k))
}

pub(crate) fn key(k: &Keystroke) -> &str {
    if command(k) { physical(k) } else { &k.key }
}

/// For shortcut dispatch outside text input (e.g. single-letter canvas tools).
/// Windows GPUI only lowercases ASCII, so allow both cases of Russian labels.
/// Use key rather than key_char, which may contain a composed character.
pub(crate) fn physical(k: &Keystroke) -> &str {
    normalize(&k.key)
}

pub(crate) fn normalize(key: &str) -> &str {
    match key {
        "Q" | "й" | "Й" => "q",
        "W" | "ц" | "Ц" => "w",
        "E" | "у" | "У" => "e",
        "R" | "к" | "К" => "r",
        "T" | "е" | "Е" => "t",
        "Y" | "н" | "Н" => "y",
        "U" | "г" | "Г" => "u",
        "I" | "ш" | "Ш" => "i",
        "O" | "щ" | "Щ" => "o",
        "P" | "з" | "З" => "p",
        "х" | "Х" => "[",
        "ъ" | "Ъ" => "]",
        "A" | "ф" | "Ф" => "a",
        "S" | "ы" | "Ы" => "s",
        "D" | "в" | "В" => "d",
        "F" | "а" | "А" => "f",
        "G" | "п" | "П" => "g",
        "H" | "р" | "Р" => "h",
        "J" | "о" | "О" => "j",
        "K" | "л" | "Л" => "k",
        "L" | "д" | "Д" => "l",
        "ж" | "Ж" => ";",
        "э" | "Э" => "'",
        "Z" | "я" | "Я" => "z",
        "X" | "ч" | "Ч" => "x",
        "C" | "с" | "С" => "c",
        "V" | "м" | "М" => "v",
        "B" | "и" | "И" => "b",
        "N" | "т" | "Т" => "n",
        "M" | "ь" | "Ь" => "m",
        "б" | "Б" => ",",
        "ю" | "Ю" => ".",
        "ё" | "Ё" => "`",
        key => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_keycaps_respect_system_shortcuts() {
        assert_eq!(
            mac_label("Ctrl+F / Ctrl+H · Ctrl+Shift+Tab · Ctrl+M"),
            "⌘F / ⌥⌘F · ⌃⇧Tab · ⌃M"
        );
        assert_eq!(mac_label("Ctrl+Alt+Shift+N · Ctrl++"), "⌥⇧⌘N · ⌘+");
        let mut hide = Keystroke::default();
        hide.modifiers.platform = true;
        hide.key = "h".into();
        assert_eq!(
            find_mode(&hide),
            (!cfg!(target_os = "macos")).then_some(true)
        );
    }

    #[test]
    fn replace_shortcuts_do_not_intercept_altgr() {
        let mut k = Keystroke::default();
        k.modifiers.control = true;
        k.key = "р".into();
        assert_eq!(find_mode(&k), Some(true));
        k.key = "а".into();
        assert_eq!(find_mode(&k), Some(false));
        k.modifiers.alt = true;
        assert_eq!(find_mode(&k), None);
        k.modifiers.control = false;
        k.modifiers.platform = true;
        assert_eq!(find_mode(&k), cfg!(target_os = "macos").then_some(true));
    }

    #[test]
    fn russian_and_english_commands_share_positions() {
        let mut k = Keystroke::default();
        for platform in [false, true] {
            k.modifiers.platform = platform;
            k.modifiers.control = !platform;
            for shift in [false, true] {
                k.modifiers.shift = shift;
                for (en, ru) in "`qwertyuiop[]asdfghjkl;'zxcvbnm,."
                    .chars()
                    .zip("ёйцукенгшщзхъфывапролджэячсмитьбю".chars())
                {
                    for label in [ru, en] {
                        for symbol in [label.to_string(), label.to_uppercase().to_string()] {
                            k.key = symbol;
                            assert_eq!(key(&k), en.to_string());
                            assert_eq!(k.modifiers.shift, shift);
                        }
                    }
                }
            }
        }
        for label in ["enter", "escape", "f1", "f6", "tab", "left", "+", "=", "0"] {
            k.key = label.into();
            assert_eq!(key(&k), label);
        }
    }

    #[test]
    fn focus_and_help_pass_through_editors_without_consuming_tab() {
        let mut e = KeyDownEvent {
            keystroke: Keystroke::default(),
            is_held: false,
            prefer_character_input: false,
        };
        for shift in [false, true] {
            e.keystroke.modifiers.shift = shift;
            e.keystroke.modifiers.control = false;
            for key in ["f1", "f6"] {
                e.keystroke.key = key.into();
                assert!(shell_key(&e));
            }
            for key in ["f2", "f3", "enter", "tab"] {
                e.keystroke.key = key.into();
                assert!(!shell_key(&e));
            }
            e.keystroke.modifiers.control = true;
            assert!(shell_key(&e));
        }
    }

    #[test]
    fn text_and_altgr_never_turn_into_shortcuts() {
        let mut e = KeyDownEvent {
            keystroke: Keystroke {
                key: "Й".into(),
                key_char: Some("й".into()),
                ..Default::default()
            },
            is_held: false,
            prefer_character_input: false,
        };
        assert_eq!(key(&e.keystroke), "Й");
        assert_eq!(physical(&e.keystroke), "q");
        assert_eq!(e.keystroke.key_char.as_deref(), Some("й"));
        e.keystroke.modifiers.control = true;
        e.keystroke.modifiers.alt = true;
        assert!(prefers_text(&e));
        assert!(!command(&e.keystroke));
        assert_eq!(key(&e.keystroke), "Й");
        e.keystroke.key = "enter".into();
        e.keystroke.key_char = None;
        assert!(!prefers_text(&e));
        assert!(replace_all(&e.keystroke));
        e.keystroke.modifiers.alt = false;
        assert!(!replace_all(&e.keystroke));
        e.prefer_character_input = true;
        assert!(prefers_text(&e));
    }
}
