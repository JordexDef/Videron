//! Contextual, read-only guide. Search never executes the matching action.
use super::*;
use Topic::*;
use ink_text::CaptionInput;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Topic {
    General,
    Map,
    Tree,
    Tabs,
    Text,
    Canvas,
    Data,
}
const TOPICS: [Topic; 7] = [General, Map, Tree, Tabs, Text, Canvas, Data];
impl Topic {
    fn title(self) -> &'static str {
        match self {
            General => "Общие",
            Map => "Карта",
            Tree => "Дерево",
            Tabs => "Вкладки",
            Text => "Текст",
            Canvas => "Холст",
            Data => "Данные",
        }
    }
    fn next(self, back: bool) -> Self {
        let i = TOPICS.iter().position(|&t| t == self).unwrap();
        TOPICS[(i + if back { TOPICS.len() - 1 } else { 1 }) % TOPICS.len()]
    }
}
struct Binding(Topic, &'static str, &'static str);
const BINDINGS: &[Binding] = &[
    Binding(General, "Ctrl+Shift+F", "Поиск по всем заметкам"),
    Binding(General, "Ctrl+Shift+E", "Перейти в дерево или вернуться"),
    Binding(General, "F6", "Перейти к вкладкам или вернуться"),
    Binding(General, "F8", "Режим сосредоточения в редакторе"),
    Binding(General, "Ctrl+N", "Новая заметка"),
    Binding(General, "Ctrl+Shift+N", "Новый холст"),
    Binding(General, "Ctrl+,", "Настройки"),
    Binding(General, "Ctrl+S", "Сохранить изменения"),
    Binding(General, "Ctrl+Z", "Отменить действие"),
    Binding(General, "Ctrl+Y / Ctrl+Shift+Z", "Повторить действие"),
    Binding(General, "F1", "Открыть или закрыть справку"),
    Binding(General, "Ctrl+Tab", "Следующий раздел настроек"),
    Binding(General, "Ctrl+Shift+Tab", "Предыдущий раздел настроек"),
    Binding(General, "← / →", "Сменить тему в общих настройках"),
    Binding(
        General,
        "Ctrl++ / Ctrl+− / Ctrl+0",
        "Масштаб интерфейса в настройках",
    ),
    Binding(General, "Esc", "Закрыть окно или вернуться"),
    Binding(Map, "F10", "Меню «Создать»"),
    Binding(Map, "Shift+F10", "Меню «Вид»"),
    Binding(Map, "Ctrl+Alt+Shift+N", "Новая папка"),
    Binding(Map, "Ctrl+Alt+N", "Текст с заголовком"),
    Binding(Map, "Ctrl+K", "Поиск по заметкам"),
    Binding(Map, "Ctrl+Enter", "Подсветить результаты поиска на карте"),
    Binding(Map, "Ctrl+1 / Ctrl+2", "Карта или список"),
    Binding(Map, "Ctrl+3 / Ctrl+4", "Все заметки или закреплённые"),
    Binding(Tree, "Shift+F10", "Меню строки в списке или дереве"),
    Binding(Map, "Ctrl+Shift+K", "Открытые задачи"),
    Binding(Map, "← / →", "В задачах переключить источник"),
    Binding(
        Map,
        "Ctrl+Enter / Esc",
        "Показать задачи на карте и вернуться к списку",
    ),
    Binding(Map, "Ctrl+Shift+O", "Переключить пространство"),
    Binding(Map, "Ctrl+B", "Показать или скрыть дерево"),
    Binding(Map, "Alt+↓", "Путь к папке"),
    Binding(Map, "Ctrl+A", "Выделить всё на карте"),
    Binding(
        Map,
        "Ctrl+C / Ctrl+V",
        "Скопировать заметки и вставить на карту или в папку",
    ),
    Binding(Map, "Ctrl+D", "Дублировать выбранные заметки"),
    Binding(Map, "Ctrl+G", "Сгруппировать выделение"),
    Binding(Map, "Ctrl+Shift+G", "Разгруппировать выделение"),
    Binding(Map, "L", "Режим создания связей"),
    Binding(Map, "P", "Закрепить выбранные заметки"),
    Binding(Map, "V / H", "Выделение или рука"),
    Binding(
        Map,
        "Space",
        "Короткое нажатие — быстрый просмотр, удержание — перемещение карты",
    ),
    Binding(Map, "← / →", "Листать заметки в быстром просмотре"),
    Binding(Map, "Space / Esc", "Закрыть быстрый просмотр"),
    Binding(
        Map,
        "Enter",
        "Создать заметку из поиска, если совпадений нет",
    ),
    Binding(Map, "F", "Уместить карту"),
    Binding(
        Map,
        "+ / − / 0",
        "Приблизить, отдалить или сбросить масштаб",
    ),
    Binding(Map, "Enter", "Открыть выбранную заметку"),
    Binding(Map, "Del", "Удалить выделение"),
    Binding(Map, "P", "Рисование без выделенных заметок"),
    Binding(Map, "B / E", "Перо или ластик"),
    Binding(Map, "R / O / T", "Прямоугольник, эллипс или текст"),
    Binding(Map, "F2", "Переименовать выбранную сетку"),
    Binding(Map, "↑ / ↓", "Выбрать пункт меню"),
    Binding(Map, "← / →", "Перейти между «Создать» и «Вид»"),
    Binding(Map, "Enter / Esc", "Выполнить команду меню или закрыть его"),
    Binding(Map, "?", "Показать справку с карты"),
    Binding(Tree, "Ctrl+Shift+E", "Перейти к папкам и заметкам"),
    Binding(Tree, "↑ / ↓", "Выбрать соседнюю строку"),
    Binding(Tree, "→", "Раскрыть папку или перейти внутрь"),
    Binding(Tree, "←", "Свернуть папку или перейти к родителю"),
    Binding(Tree, "Enter", "Открыть заметку или папку"),
    Binding(Tree, "Space", "Добавить к выбору или снять выделение"),
    Binding(Tree, "Shift+↑ / Shift+↓", "Расширить выделение"),
    Binding(Tree, "Ctrl+↑ / Ctrl+↓", "Двигаться без изменения выделения"),
    Binding(Tree, "Ctrl+L", "Связать заметку с другой через поиск"),
    Binding(Tree, "Ctrl+M", "Перенести выбранное в папку"),
    Binding(Tree, "F2", "Переименовать папку"),
    Binding(Tree, "Ctrl+A", "Выбрать все видимые строки"),
    Binding(Tree, "Del", "Удалить выбранные элементы"),
    Binding(Tree, "Home / End", "В начало или конец дерева"),
    Binding(Tree, "PgUp / PgDn", "Листать дерево"),
    Binding(Tree, "Tab", "Перейти из дерева к разделителю и обратно"),
    Binding(
        Tree,
        "← / →",
        "На разделителе изменить ширину панели на 16 пикселей",
    ),
    Binding(
        Tree,
        "Shift+← / Shift+→",
        "На разделителе изменить ширину на 48 пикселей",
    ),
    Binding(
        Tree,
        "Home / End",
        "На разделителе выбрать минимум или максимум ширины",
    ),
    Binding(Tree, "Esc", "Вернуться из дерева"),
    Binding(Tabs, "Ctrl+Tab", "Следующая вкладка"),
    Binding(Tabs, "Ctrl+Shift+Tab", "Предыдущая вкладка"),
    Binding(Tabs, "Ctrl+W", "Закрыть вкладку"),
    Binding(Tabs, "Ctrl+Shift+T", "Вернуть закрытую вкладку"),
    #[cfg(target_os = "macos")]
    Binding(Tabs, "Ctrl+[ / Ctrl+]", "Назад и вперёд по истории"),
    #[cfg(not(target_os = "macos"))]
    Binding(Tabs, "Alt+← / Alt+→", "Назад и вперёд по истории"),
    Binding(Tabs, "F6", "Перейти к полосе вкладок"),
    Binding(Tabs, "F8", "Режим сосредоточения в редакторе"),
    Binding(Tabs, "← / →", "Выбрать вкладку на панели"),
    Binding(Tabs, "Enter / Space", "Открыть выбранную вкладку"),
    Binding(Tabs, "Alt+← / Alt+→", "Переставить вкладку на панели"),
    Binding(Tabs, "Home / End", "Первая или последняя вкладка"),
    Binding(Tabs, "↓", "Поиск по открытым вкладкам"),
    Binding(Tabs, "Del", "Закрыть выбранную вкладку"),
    Binding(Tabs, "Esc", "Вернуться из панели вкладок"),
    Binding(
        Text,
        "Ctrl+A / Ctrl+C",
        "Скопировать текст всех блоков без учётных данных",
    ),
    Binding(Text, "Ctrl+Shift+I", "Вставить блок"),
    Binding(Text, "Shift+F10", "Меню текущего блока"),
    Binding(Text, "Alt+↑ / Alt+↓", "Переместить текущий блок"),
    Binding(Text, "Ctrl+Shift+P", "Стиль абзаца"),
    Binding(Text, "Ctrl+Shift+C", "Цвет текста"),
    Binding(
        Text,
        "Ctrl+B / Ctrl+I / Ctrl+U",
        "Жирный, курсив или подчёркивание",
    ),
    Binding(Text, "Ctrl+K", "Добавить ссылку"),
    Binding(Text, "Ctrl+Shift+V", "Вставить без форматирования"),
    Binding(Text, "Ctrl+F / Ctrl+H", "Найти или заменить текст"),
    Binding(Text, "F3 / Shift+F3", "Следующее или предыдущее совпадение"),
    Binding(Text, "Enter", "Заменить совпадение из поля замены"),
    Binding(Text, "Alt+C", "Учитывать регистр"),
    Binding(Text, "Alt+W", "Только слова целиком"),
    Binding(Text, "Alt+R", "Регулярное выражение"),
    Binding(Text, "Ctrl+Alt+Enter", "Заменить все совпадения"),
    Binding(Text, "Shift+Enter", "Перенос строки в абзаце"),
    Binding(
        Text,
        "Tab / Shift+Tab",
        "Перейти между названием, панелью и блоками",
    ),
    Binding(
        Text,
        "Enter / Esc",
        "Начать или закончить правку выбранного блока",
    ),
    Binding(Text, "Tab / Shift+Tab", "В таблице перейти к другой ячейке"),
    Binding(Text, "Tab / Shift+Tab", "В коде и списке изменить отступ"),
    Binding(Text, "Ctrl+Enter", "Новая запись в быстрой заметке"),
    Binding(Text, "Ctrl+Enter / Ctrl+S", "Сохранить быструю запись"),
    Binding(Text, "Esc", "Закрыть меню или выйти на карту"),
    Binding(Canvas, "V / H", "Выделение или рука"),
    Binding(Canvas, "P / E", "Перо или ластик"),
    Binding(Canvas, "R / O / D", "Прямоугольник, эллипс или ромб"),
    Binding(Canvas, "A / L", "Стрелка или линия"),
    Binding(Canvas, "T / S / B", "Текст, таблица или задача"),
    Binding(Canvas, "Enter", "Редактировать выделенный объект"),
    Binding(Canvas, "Ctrl+D", "Дублировать выделение"),
    Binding(Canvas, "F", "Уместить холст"),
    Binding(
        Canvas,
        "Ctrl+G / Ctrl+Shift+G",
        "Создать или разобрать группу",
    ),
    Binding(
        Canvas,
        "Ctrl+Shift+L",
        "Заблокировать или разблокировать объект",
    ),
    Binding(Canvas, "Ctrl+F / Ctrl+H", "Поиск или замена на холсте"),
    Binding(Canvas, "Alt+C", "Учитывать регистр"),
    Binding(Canvas, "Alt+W", "Только слова целиком"),
    Binding(Canvas, "Alt+R", "Регулярное выражение"),
    Binding(Canvas, "Ctrl+Alt+Enter", "Заменить все совпадения"),
    Binding(Canvas, "F2", "Изменить ячейку таблицы"),
    Binding(Canvas, "Shift+F3", "Открыть список функций таблицы"),
    Binding(Canvas, "Ctrl+Space", "Выбрать столбец таблицы"),
    Binding(Canvas, "Shift+Space", "Выбрать строку таблицы"),
    Binding(Data, "Ctrl+G", "Перейти к строке"),
    Binding(Data, "Ctrl+F / Ctrl+H", "Поиск или замена в данных"),
    Binding(Data, "Ctrl+Alt+Enter", "Заменить все совпадения"),
    Binding(Data, "Ctrl+Enter", "Запустить скрипт Python"),
    Binding(Data, "F2", "Редактировать ячейку CSV или TSV"),
    Binding(Data, "Ctrl+A", "Выделить весь текст"),
    Binding(Data, "Ctrl+Z / Ctrl+Y", "Отменить или повторить правку"),
    Binding(Data, "Ctrl+S", "Сохранить изменения"),
    Binding(Data, "Esc", "Закрыть поиск или вернуться"),
];

pub(crate) struct Guide {
    pub(crate) input: Entity<CaptionInput>,
    _watch: Subscription,
    topic: Topic,
    query: String,
    pub(crate) hits: Vec<usize>,
    pub(crate) page: usize,
}

// Normalize both macOS keycaps and typed names. Keep the final key separate
// from the modifiers so literal +, arrows and Cyrillic letters still work.
fn chord_name(query: &str) -> String {
    let expanded = query
        .replace('⌘', "cmd+")
        .replace('⌃', "ctrl+")
        .replace('⇧', "shift+")
        .replace('⌥', "alt+");
    let (mut command, mut alt, mut shift) = (false, false, false);
    let mut parts = expanded.split('+').map(str::trim).peekable();
    while let Some(&part) = parts.peek() {
        match part {
            "cmd" | "command" | "ctrl" | "control" => command = true,
            "option" | "opt" | "alt" => alt = true,
            "shift" => shift = true,
            _ => break,
        }
        parts.next();
    }
    let mut names = Vec::new();
    if command {
        names.push("ctrl");
    }
    if alt {
        names.push("alt");
    }
    if shift {
        names.push("shift");
    }
    names.extend(parts.map(shortcuts::normalize));
    let name = names.join("+");
    if name == "ctrl+alt+f" {
        "ctrl+h".into()
    } else {
        name
    }
}

// Match key names separately from words. A single Russian key in a chord
// denotes the same position as its English counterpart. Free text is literal.
fn find(topic: Topic, query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase().replace('−', "-");
    let words: Vec<_> = query.split_whitespace().collect();
    let chord = chord_name(&query);
    let english = videron_map::i18n::Translator::new("en", None);
    BINDINGS
        .iter()
        .enumerate()
        .filter_map(|(i, Binding(t, keys, title))| {
            if words.is_empty() {
                return (*t == topic).then_some(i);
            }
            let matches_key = keys.split(" / ").any(|s| {
                let code = s.to_lowercase().replace('−', "-");
                code == chord
                    || code
                        .strip_prefix(&chord)
                        .is_some_and(|suffix| suffix.starts_with('+'))
            });
            if matches_key {
                return Some(i);
            }
            if chord.contains('+')
                || chord
                    .strip_prefix('f')
                    .is_some_and(|s| s.parse::<u8>().is_ok())
            {
                return None;
            }
            let text = format!(
                "{title} {} {} {} {} {} {keys}",
                t.title(),
                english.text(title),
                english.text(t.title()),
                crate::tr(title),
                crate::tr(t.title())
            )
            .to_lowercase();
            words.iter().all(|word| text.contains(word)).then_some(i)
        })
        .collect()
}
fn per_page(w: &Window) -> usize {
    (((viewport(w).y - 32.).min(536.) - 216.) / 37.)
        .floor()
        .clamp(2., 8.) as usize
}
fn field_width(w: &Window) -> f32 {
    ((viewport(w).x - 32.).min(784.) - 201. - 40. - 91.).max(60.)
}
impl Guide {
    fn pages(&self, w: &Window) -> usize {
        self.hits.len().div_ceil(per_page(w)).max(1)
    }
    fn step(&mut self, back: bool, w: &Window) {
        let pages = self.pages(w);
        self.page = (self.page.min(pages - 1) + if back { pages - 1 } else { 1 }) % pages;
    }
    fn filter(&mut self) {
        self.page = 0;
        self.hits = find(self.topic, &self.query);
    }
    fn select(&mut self, topic: Topic, w: &mut Window, cx: &mut Context<MapView>) {
        self.topic = topic;
        if !self.query.is_empty() {
            self.query.clear();
            self.input
                .update(cx, |field, cx| field.set_display_value("", w, cx));
        }
        self.input.read(cx).focus_handle(cx).focus(w, cx);
        self.filter();
        cx.notify();
    }
}

impl MapView {
    pub(crate) fn start_guide(&mut self, direct: bool, w: &mut Window, cx: &mut Context<Self>) {
        let topic = if !direct {
            General
        } else if self.explorer.tree_cursor.is_some() {
            Tree
        } else if self
            .library
            .return_focus
            .as_ref()
            .and_then(|f| f.upgrade())
            .as_ref()
            == Some(&self.tab_focus)
        {
            Tabs
        } else if let Some(editor) = &self.editors.current {
            let ed = editor.read(cx);
            if ed.data.is_some() {
                Data
            } else if ed.is_canvas() || ed.expanded_board().is_some() {
                Canvas
            } else {
                Text
            }
        } else {
            Map
        };
        let dark = self.dark(w);
        let input = cx.new(|cx| {
            let mut field = CaptionInput::single_line(String::new(), cx)
                .compact(field_width(w))
                .limit(96)
                .placeholder("Команда или сочетание клавиш");
            field.dark = dark;
            field
        });
        let watch = cx.observe(&input, |v, input, cx| {
            let Some(g) = v.library.help.as_mut().filter(|g| g.input == input) else {
                return;
            };
            let text = input.read(cx).as_str();
            if text != g.query {
                g.query = text.to_owned();
                g.filter();
                cx.notify();
            }
        });
        input.read(cx).focus_handle(cx).focus(w, cx);
        let hits = find(topic, "");
        let page = if topic == Tree && self.explorer.divider_focused() {
            hits.iter()
                .position(|&i| BINDINGS[i].1 == "Tab")
                .unwrap_or(0)
                / per_page(w)
        } else {
            0
        };
        self.library.help = Some(Guide {
            topic,
            query: String::new(),
            input,
            _watch: watch,
            hits,
            page,
        });
    }
    pub(crate) fn guide_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(g) = self.library.help.as_mut() else {
            return false;
        };
        let k = &e.keystroke;
        if g.input.read(cx).composing() {
            return false;
        }
        if shortcuts::command(k) {
            if shortcuts::key(k) == "f" {
                g.input
                    .update(cx, |field, cx| field.focus_and_select(w, cx));
                return true;
            }
            return false;
        }
        if k.modifiers.alt {
            return false;
        }
        match k.key.as_str() {
            "escape" | "f1" if e.is_held => {}
            "escape" if !g.query.is_empty() => g.select(g.topic, w, cx),
            "escape" | "f1" => self.dismiss_session_menu(w, cx),
            "tab" if g.query.trim().is_empty() => g.select(g.topic.next(k.modifiers.shift), w, cx),
            "tab" | "up" | "down" | "pageup" | "pagedown" | "enter" => {
                let back = matches!(k.key.as_str(), "up" | "pageup") || k.modifiers.shift;
                g.step(back, w);
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    pub(crate) fn help_body(&self, w: &Window, p: Palette, cx: &mut Context<Self>) -> Div {
        let Some(g) = &self.library.help else {
            return div();
        };
        let searching = !g.query.trim().is_empty();
        let pages = g.pages(w);
        let page = g.page.min(pages - 1);
        let input = g.input.clone();
        input.update(cx, |f, cx| f.resize(field_width(w), p.bg == DARK.bg, cx));
        let short = viewport(w).x < 795.;
        let search = row()
            .w_full()
            .border_1()
            .rounded_md()
            .py_1()
            .px_2()
            .bg(rgb(p.bg))
            .border_color(rgb(if input.read(cx).focus_handle(cx).is_focused(w) {
                p.outline[0]
            } else {
                p.line
            }))
            .child(library_search::magnifier(p.muted))
            .child(div().min_w_0().flex_1().overflow_hidden().child(input))
            .child(sub(p).child(g.hits.len().to_string()))
            .when(searching, |r| {
                r.child(
                    session_panel::password_control("guide-clear", p)
                        .role(accesskit::Role::Button)
                        .aria_label(crate::tr("Очистить поиск"))
                        .child(icon(Symbol::Close, p.muted))
                        .on_click(cx.listener(|v, _, w, cx| {
                            if let Some(g) = &mut v.library.help {
                                g.select(g.topic, w, cx)
                            }
                        })),
                )
            });
        let topics = row()
            .gap_1()
            .flex_wrap()
            .children(TOPICS.iter().copied().enumerate().map(|(i, t)| {
                let active = !searching && t == g.topic;
                div()
                    .id(("guide-topic", i))
                    .role(accesskit::Role::Button)
                    .aria_label(crate::tr(t.title()))
                    .aria_toggled(active.into())
                    .px(px(if short { 5. } else { 8. }))
                    .py_1()
                    .rounded_md()
                    .text_size(px(12.))
                    .cursor_pointer()
                    .text_color(rgb(if active { p.text } else { p.muted }))
                    .when(active, |s| {
                        s.bg(rgb(p.active)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(move |s| s.bg(rgb(p.active)).text_color(rgb(p.text)))
                    .child(crate::tr(t.title()))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        if let Some(g) = &mut v.library.help {
                            g.select(t, w, cx)
                        }
                    }))
            }));
        let mut list = div()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(rgb(p.line));
        if g.hits.is_empty() {
            list = list.child(sub(p).py_4().child(crate::tr("Ничего не найдено")));
        }
        for &idx in g.hits.iter().skip(page * per_page(w)).take(per_page(w)) {
            let Binding(topic, keys, title) = BINDINGS[idx];
            let chords = row()
                .gap_1()
                .flex_shrink_0()
                .children(keys.split(" / ").map(|s| {
                    div()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(rgb(p.line))
                        .bg(rgb(p.bg))
                        .text_size(px(12.))
                        .child(shortcuts::label(s).into_owned())
                }));
            list = list.child(
                row()
                    .id(("guide-binding", idx))
                    .role(accesskit::Role::Label)
                    .aria_label(format!("{} · {}", crate::tr(title), shortcuts::label(keys)))
                    .min_h(px(37.))
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .justify_between()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .child(crate::tr(title)),
                    )
                    .when(searching, |d| {
                        d.child(sub(p).child(crate::tr(topic.title())))
                    })
                    .child(chords),
            );
        }
        let step = |back: bool, cx: &mut Context<Self>| {
            control(if back { "guide-prev" } else { "guide-next" }, p, false)
                .role(accesskit::Role::Button)
                .aria_label(crate::tr(if back {
                    "Предыдущая страница"
                } else {
                    "Следующая страница"
                }))
                .child(if back { "←" } else { "→" })
                .on_click(cx.listener(move |v, _, w, cx| {
                    if let Some(g) = &mut v.library.help {
                        g.step(back, w);
                        g.input.read(cx).focus_handle(cx).focus(w, cx);
                        cx.notify();
                    }
                }))
        };
        let footer = row()
            .justify_between()
            .text_color(rgb(p.muted))
            .text_size(px(12.))
            .child(if searching {
                crate::tr("Все разделы")
            } else {
                format!("Tab  ·  {}", crate::tr("Разделы")).into()
            })
            .when(pages > 1, |d| {
                d.child(
                    row()
                        .child("PgUp / PgDn")
                        .child(step(true, cx))
                        .child(format!("{} / {}", page + 1, pages))
                        .child(step(false, cx)),
                )
            })
            .child(if searching {
                format!("Esc  ·  {}", crate::tr("Очистить поиск"))
            } else {
                format!("Esc  ·  {}", crate::tr("Закрыть"))
            });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(search)
            .child(topics)
            .child(list)
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::{BINDINGS, TOPICS, Topic::*, find};

    #[test]
    fn search_across_sections_by_command_or_localized_key() {
        for (en, ru) in [
            ("Ctrl+Z", "Ctrl + Я"),
            ("Ctrl+Shift+F", "ctrl+shift+а"),
            ("Ctrl+B", "Ctrl+И"),
            ("Ctrl+,", "Ctrl+Б"),
        ] {
            let hits = find(Map, en);
            assert!(!hits.is_empty());
            assert_eq!(hits, find(Tree, ru));
        }
        for (reference, alias) in [
            ("Ctrl+K", "⌘Л"),
            ("Ctrl+K", "Cmd+K"),
            ("Ctrl+Shift+F", "⇧⌘F"),
            ("Ctrl+Shift+F", "command+shift+f"),
            ("Ctrl+H", "⌥⌘F"),
            ("Ctrl++", "⌘+"),
            ("Ctrl+Shift+Tab", "⌃⇧Tab"),
        ] {
            let hits = find(Map, reference);
            assert!(!hits.is_empty(), "{reference}");
            assert_eq!(hits, find(Tree, alias), "{alias}");
        }
        let save = find(Map, "ctrl+s");
        assert!(!save.is_empty());
        assert!(
            save.iter()
                .all(|&i| BINDINGS[i].1.contains("Ctrl+S") && !BINDINGS[i].1.contains("Shift"))
        );
        assert_eq!(find(Map, "F1").len(), 1);
        assert!(!find(Data, "группиров").is_empty());
        assert!(!find(Text, "Reorder tab").is_empty());
        assert!(find(Tree, "zzz-no-such-shortcut").is_empty());
    }
    #[test]
    fn every_topic_reachable_in_both_directions_and_every_chord_searchable() {
        for topic in TOPICS {
            assert_eq!(topic.next(false).next(true), topic);
            assert!(!find(topic, "").is_empty());
        }
        for (i, binding) in BINDINGS.iter().enumerate() {
            for name in binding.1.split(" / ") {
                assert!(find(Map, name).contains(&i), "{name}");
            }
        }
    }
}
