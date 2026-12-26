//! Native menus share the focused view's key routing, including its modal,
//! composition and lock checks. Never quit around the normal save path.
use crate::{MapView, language_ui, tr};
use gpui::{
    Action, App, Global, KeyBinding, KeyDownEvent, Keystroke, Menu, MenuItem as Item, OsAction,
    PlatformInput, SystemMenuType, actions,
};

actions!(
    videron_menu,
    [
        Preferences,
        Hide,
        HideOthers,
        ShowAll,
        Quit,
        Minimize,
        FullScreen,
        NewNote,
        NewCanvas,
        Save,
        CloseTab,
        ReopenTab,
        Undo,
        Redo,
        Cut,
        Copy,
        Paste,
        SelectAll,
        Find,
        SearchNotes,
        Back,
        Forward,
        Help
    ]
);

struct MenuLanguage(String);
impl Global for MenuLanguage {}

// The menu reads its key equivalents from GPUI's keymap. Scope these
// bindings to the menu only, so the forwarded event cannot call itself.
fn forward<A: Action>(cx: &mut App, action: A, chord: &'static str) {
    cx.bind_keys([KeyBinding::new(chord, action, Some("VideronMenu"))]);
    cx.on_action(move |_: &A, cx| {
        if let Some(window) = cx.active_window() {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, w, cx| {
                    w.dispatch_event(
                        PlatformInput::KeyDown(KeyDownEvent {
                            keystroke: Keystroke::parse(chord).expect("valid menu shortcut"),
                            is_held: false,
                            prefer_character_input: false,
                        }),
                        cx,
                    );
                });
            });
        }
    });
}

pub(super) fn install(cx: &mut App) {
    cx.set_global(MenuLanguage(String::new()));
    cx.bind_keys([
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("cmd-alt-h", HideOthers, None),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("ctrl-cmd-f", FullScreen, None),
    ]);
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Quit, cx| {
        cx.defer(|cx| {
            for window in cx.windows() {
                if let Some(handle) = window.downcast::<MapView>() {
                    let _ = handle.update(cx, |v, w, cx| v.resume_close(w, cx));
                }
            }
        });
    });
    cx.on_action(|_: &Minimize, cx| {
        if let Some(window) = cx.active_window() {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, w, _| w.minimize_window());
            });
        }
    });
    cx.on_action(|_: &FullScreen, cx| {
        if let Some(window) = cx.active_window() {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, w, _| w.toggle_fullscreen());
            });
        }
    });
    forward(cx, Preferences, "cmd-,");
    forward(cx, NewNote, "cmd-n");
    forward(cx, NewCanvas, "cmd-shift-n");
    forward(cx, Save, "cmd-s");
    forward(cx, CloseTab, "cmd-w");
    forward(cx, ReopenTab, "cmd-shift-t");
    forward(cx, Undo, "cmd-z");
    forward(cx, Redo, "cmd-shift-z");
    forward(cx, Cut, "cmd-x");
    forward(cx, Copy, "cmd-c");
    forward(cx, Paste, "cmd-v");
    forward(cx, SelectAll, "cmd-a");
    forward(cx, Find, "cmd-f");
    forward(cx, SearchNotes, "cmd-shift-f");
    forward(cx, Back, "cmd-[");
    forward(cx, Forward, "cmd-]");
    forward(cx, Help, "f1");
}

pub(super) fn refresh(language: &language_ui::State, cx: &mut App) {
    let Some(current) = cx.try_global::<MenuLanguage>() else {
        return;
    };
    if current.0 == language.locale() {
        return;
    }
    cx.global_mut::<MenuLanguage>().0 = language.locale().to_owned();
    cx.set_menus([
        Menu::new("Videron").items([
            Item::action(tr("Настройки…"), Preferences),
            Item::separator(),
            Item::os_submenu(tr("Службы"), SystemMenuType::Services),
            Item::separator(),
            Item::action(tr("Скрыть Videron"), Hide),
            Item::action(tr("Скрыть остальные"), HideOthers),
            Item::action(tr("Показать все"), ShowAll),
            Item::separator(),
            Item::action(tr("Завершить Videron"), Quit),
        ]),
        Menu::new(tr("Файл")).items([
            Item::action(tr("Новая заметка"), NewNote),
            Item::action(tr("Новый холст"), NewCanvas),
            Item::separator(),
            Item::action(tr("Сохранить"), Save),
            Item::separator(),
            Item::action(tr("Закрыть вкладку"), CloseTab),
            Item::action(tr("Вернуть закрытую вкладку"), ReopenTab),
        ]),
        Menu::new(tr("Правка")).items([
            Item::os_action(tr("Отменить действие"), Undo, OsAction::Undo),
            Item::os_action(tr("Повторить действие"), Redo, OsAction::Redo),
            Item::separator(),
            Item::os_action(tr("Вырезать"), Cut, OsAction::Cut),
            Item::os_action(tr("Копировать"), Copy, OsAction::Copy),
            Item::os_action(tr("Вставить"), Paste, OsAction::Paste),
            Item::os_action(tr("Выделить всё"), SelectAll, OsAction::SelectAll),
            Item::separator(),
            Item::action(tr("Найти"), Find),
            Item::action(tr("Поиск по всем заметкам"), SearchNotes),
        ]),
        Menu::new(tr("Окно")).items([
            Item::action(tr("Свернуть окно"), Minimize),
            Item::action(tr("Полноэкранный режим"), FullScreen),
            Item::separator(),
            Item::action(tr("Назад"), Back),
            Item::action(tr("Вперёд"), Forward),
        ]),
        Menu::new(tr("Справка")).items([Item::action(tr("Сочетания клавиш"), Help)]),
    ]);
}
