//! Short labels for folder and note tabs and their overflow menu.
use crate::{directory::Directory, folders::FolderMap};
use std::collections::{BTreeMap, HashMap};

/// Only synthetic labels are localised, even if a folder or note has the
/// same literal name as one of them. The library stays independent of GPUI.
#[derive(Clone, Copy)]
pub struct Labels<'a> {
    pub home: &'a str,
    pub untitled: &'a str,
    pub locked: &'a str,
}
const DEFAULT: Labels<'static> = Labels {
    home: "Главная",
    untitled: "Без названия",
    locked: "Зашифрованная заметка",
};
impl<'a> Labels<'a> {
    fn title(self, maps: &'a [FolderMap], page: usize) -> &'a str {
        if page == 0 {
            return self.home;
        }
        maps.get(page)
            .map(|m| m.title.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(self.untitled)
    }
}

fn shared(a: &[&str], b: &[&str]) -> usize {
    a.iter().zip(b).take_while(|(a, b)| a == b).count()
}

/// Page indices are relative to the folder workspace, with the root at zero.
/// Only matching titles need to walk their ancestors. Number ties by folder
/// identity so moving a tab does not change its label.
pub fn labels(maps: &[FolderMap], directory: &Directory, tabs: &[usize]) -> Vec<String> {
    let tabs: Vec<_> = tabs.iter().map(|&page| Entry::folder(maps, page)).collect();
    mixed(maps, directory, &tabs)
}

pub struct Entry<'a> {
    pub name: &'a str,
    pub id: &'a str,
    pub page: usize,
    pub folder: bool,
    pub locked: bool,
}
impl<'a> Entry<'a> {
    pub fn folder(maps: &'a [FolderMap], page: usize) -> Self {
        Self {
            name: DEFAULT.title(maps, page),
            id: maps.get(page).map_or("", |m| &m.id),
            page,
            folder: true,
            locked: false,
        }
    }
}

pub fn mixed(maps: &[FolderMap], directory: &Directory, tabs: &[Entry<'_>]) -> Vec<String> {
    mixed_with_labels(maps, directory, tabs, DEFAULT)
}

pub fn mixed_with_labels(
    maps: &[FolderMap],
    directory: &Directory,
    tabs: &[Entry<'_>],
    labels: Labels<'_>,
) -> Vec<String> {
    let mut groups = HashMap::<&str, Vec<usize>>::new();
    let mut result = Vec::with_capacity(tabs.len());
    for (i, tab) in tabs.iter().enumerate() {
        if tab.locked {
            result.push(labels.locked.into());
            continue;
        }
        let name = if tab.folder
            && (tab.page == 0 || maps.get(tab.page).is_none_or(|m| m.title.trim().is_empty()))
        {
            labels.title(maps, tab.page)
        } else if tab.name.trim().is_empty() {
            labels.untitled
        } else {
            tab.name
        };
        result.push(name.to_owned());
        groups.entry(name).or_default().push(i);
    }

    for group in groups.into_values().filter(|g| g.len() > 1) {
        // Compare from the immediate parent outward. Only the two neighbouring
        // distinct paths can share the longest prefix with the current one.
        let mut paths = BTreeMap::<Vec<&str>, Vec<usize>>::new();
        for i in group {
            let mut path: Vec<_> = directory
                .path(tabs[i].page)
                .into_iter()
                .rev()
                .skip(usize::from(tabs[i].folder))
                .map(|p| labels.title(maps, p))
                .collect();
            if path.is_empty() {
                path.push(labels.title(maps, 0));
            }
            paths.entry(path).or_default().push(i);
        }
        let mut paths = paths.into_iter().peekable();
        let mut previous = 0;
        while let Some((path, mut indices)) = paths.next() {
            let next = paths.peek().map_or(0, |(other, _)| shared(&path, other));
            let count = (previous.max(next) + 1).min(path.len());
            previous = next;
            let context = path[..count]
                .iter()
                .rev()
                .copied()
                .collect::<Vec<_>>()
                .join(" / ");
            indices.sort_unstable_by_key(|&i| (tabs[i].id, tabs[i].page));
            for (rank, &i) in indices.iter().enumerate() {
                result[i].push_str(" · ");
                result[i].push_str(&context);
                if indices.len() > 1 {
                    result[i].push(' ');
                    result[i].push_str(&(rank + 1).to_string());
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{Directory, Entry, FolderMap, Labels, mixed_with_labels};

    #[test]
    fn only_synthetic_titles_and_path_components_use_the_current_language() {
        let maps = [FolderMap::default()];
        let tree = Directory::new(&maps);
        let note = |id, name, locked| Entry {
            name,
            id,
            page: 0,
            folder: false,
            locked,
        };
        let entries = [
            Entry::folder(&maps, 0),
            note("a", "Главная", false),
            note("b", "Без названия", false),
            note("c", "  ", false),
            note("d", "secret", true),
            note("e", "Untitled", false),
        ];
        let labels = Labels {
            home: "Home",
            untitled: "Untitled",
            locked: "Encrypted note",
        };
        assert_eq!(
            mixed_with_labels(&maps, &tree, &entries, labels),
            [
                "Home",
                "Главная",
                "Без названия",
                "Untitled · Home 1",
                "Encrypted note",
                "Untitled · Home 2"
            ],
        );
    }
}
