use videron_map::{
    directory::Directory,
    folders::{FolderMap, Marker},
    tab_titles::labels,
};

fn folder(name: &str, children: &[usize]) -> FolderMap {
    FolderMap {
        title: name.into(),
        markers: children
            .iter()
            .map(|&target| Marker {
                pinned: false,
                pos: Default::default(),
                target,
                title: String::new(),
                count: 0,
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn mixed_tabs_number_by_identity_and_never_use_locked_labels() {
    use videron_map::tab_titles::{Entry, mixed};
    let maps = vec![
        folder("Root", &[1, 2]),
        folder("Планы", &[]),
        folder("Дом", &[]),
    ];
    let index = Directory::new(&maps);
    let note = |id, page, locked| Entry {
        name: "Планы",
        id,
        page,
        folder: false,
        locked,
    };
    let folder = Entry::folder(&maps, 1);
    let digest = mixed(
        &maps,
        &index,
        &[
            note("b", 2, false),
            note("a", 2, false),
            note("hidden", 0, true),
            folder,
        ],
    );
    assert_eq!(
        digest,
        [
            "Планы · Дом 2",
            "Планы · Дом 1",
            "Зашифрованная заметка",
            "Планы · Главная"
        ]
    );
    assert_eq!(
        mixed(
            &maps,
            &index,
            &[note("a", 2, false), note("hidden", 2, true)]
        ),
        ["Планы", "Зашифрованная заметка"]
    );
}

#[test]
fn only_open_duplicates_need_a_context_and_each_uses_the_minimum_path() {
    let mut maps = vec![
        folder("Root", &[1, 2, 3]),
        folder("Лето", &[4]),
        folder("Зима", &[5]),
        folder("🌍", &[8]),
        folder("Архив", &[6]),
        folder("Архив", &[7]),
        folder("契約", &[]),
        folder("契約", &[]),
        folder("契約", &[]),
    ];
    let tree = Directory::new(&maps);
    assert_eq!(labels(&maps, &tree, &[7, 2]), ["契約", "Зима"]);
    assert_eq!(
        labels(&maps, &tree, &[7, 8, 6, 2]),
        [
            "契約 · Зима / Архив",
            "契約 · 🌍",
            "契約 · Лето / Архив",
            "Зима"
        ]
    );
    maps[7].title = "予算".into();
    assert_eq!(
        labels(&maps, &tree, &[7, 8, 6, 2]),
        ["予算", "契約 · 🌍", "契約 · Архив", "Зима"]
    );
}

#[test]
fn same_location_numbers_follow_folder_identity_through_reorder() {
    let mut maps = vec![
        folder("Root", &[1, 2, 3]),
        folder("Планы", &[]),
        folder("Планы", &[]),
        folder("Дом", &[4]),
        folder("Планы", &[]),
    ];
    maps[1].id = "z".into();
    maps[2].id = "a".into();
    let tree = Directory::new(&maps);
    assert_eq!(
        labels(&maps, &tree, &[1, 2, 4]),
        ["Планы · Главная 2", "Планы · Главная 1", "Планы · Дом"]
    );
    assert_eq!(
        labels(&maps, &tree, &[4, 2, 1]),
        ["Планы · Дом", "Планы · Главная 1", "Планы · Главная 2"]
    );
    assert_eq!(labels(&maps, &tree, &[1]), ["Планы"]);
}

#[test]
fn identical_branches_share_a_short_context_with_index_tiebreaker() {
    let maps = vec![
        folder("Root", &[1, 2]),
        folder("Проекты", &[3]),
        folder("Проекты", &[4]),
        folder("", &[]),
        folder("  ", &[]),
    ];
    let tree = Directory::new(&maps);
    assert_eq!(
        labels(&maps, &tree, &[4, 3]),
        ["Без названия · Проекты 2", "Без названия · Проекты 1"]
    );
}

#[test]
fn unique_tabs_in_a_deep_tree_are_returned_in_tab_order() {
    let maps: Vec<_> = (0..4096)
        .map(|p| folder(&format!("Папка {p}"), &[p + 1]))
        .collect();
    let tree = Directory::new(&maps);
    let tabs = (1..maps.len()).rev().collect::<Vec<_>>();
    let names = labels(&maps, &tree, &tabs);
    assert!(
        tabs.iter()
            .zip(names)
            .all(|(&page, name)| name == maps[page].title)
    );
    assert!(labels(&maps, &tree, &[]).is_empty());
}
