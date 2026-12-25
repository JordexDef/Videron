//! Device-local folder display choices. Keep one row per explicit choice so
//! we can evict old entries and forget a file even while it is locked.
use super::{camera::digest, *};
use crate::{folders::FolderMap, profile::Profile};
use serde::Serialize;

const FILE: &str = "folder-views.json";
const MAX_ENTRIES: usize = 512;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FolderView {
    pub tiles: bool,
    pub by_date: bool,
    /// Small (0), medium (1), or large (2).
    pub size: u8,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    file: String,
    space: String,
    folder: String,
    data: String,
}

fn valid_id(id: &str) -> bool {
    // The root has no ID. Match the workspace reader's limit for legacy IDs.
    !id.is_empty() && id.len() <= 512
}

fn folder_key(binding: &str, id: &str) -> String {
    digest(format!("folder:{binding}:{id}"))
}

impl Profile {
    pub(super) fn forget_folder_views(&self, file: &str, space: Option<&str>) -> Result<()> {
        let (mut entries, expected) = self.view_index::<Entry>(FILE)?;
        let n = entries.len();
        entries.retain(|e| e.file != file || space.is_some_and(|s| s != e.space));
        if entries.len() != n {
            self.write_views(FILE, &entries, expected)?;
        }
        Ok(())
    }
}

impl Store {
    /// Only resolve IDs for folders actually in this workspace. An automatic
    /// view remains a UI decision and never creates a local preference.
    pub fn folder_views(
        &self,
        profile: &Profile,
        maps: &[FolderMap],
    ) -> HashMap<String, FolderView> {
        let Ok((entries, _)) = profile.view_index::<Entry>(FILE) else {
            return HashMap::new();
        };
        let (file, space, binding) = self.view_key();
        let start = entries.len().saturating_sub(MAX_ENTRIES);
        let mut pending: HashMap<_, _> = entries
            .into_iter()
            .skip(start)
            .filter(|e| e.file == file && e.space == space)
            .map(|e| (e.folder, e.data))
            .collect();
        let mut views = HashMap::new();
        for map in maps {
            if pending.is_empty() {
                break;
            }
            if !valid_id(&map.id) {
                continue;
            }
            let folder = folder_key(&binding, &map.id);
            if let Some(data) = pending.remove(&folder)
                && let Some(view) = self.decode_view::<FolderView>(&folder, data)
                && view.size <= 2
            {
                views.insert(map.id.clone(), view);
            }
        }
        views
    }

    pub fn save_folder_view(
        &self,
        profile: &Profile,
        folder_id: &str,
        view: FolderView,
    ) -> Result<()> {
        if !valid_id(folder_id) || view.size > 2 {
            return Err(BAD);
        }
        let (file, space, binding) = self.view_key();
        // The digest incorporates file, space and lineage. As authenticated
        // data it also separates these records from ordinary map cameras.
        let folder = folder_key(&binding, folder_id);
        let data = self.encode_view(&folder, &view)?;
        let (mut entries, expected) = profile.view_index::<Entry>(FILE)?;
        entries.retain(|e| e.folder != folder);
        entries.push(Entry {
            file,
            space,
            folder,
            data,
        });
        let start = entries.len().saturating_sub(MAX_ENTRIES);
        profile.write_views(FILE, &entries[start..], expected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const TILES: FolderView = FolderView {
        tiles: true,
        by_date: true,
        size: 2,
    };
    const MAP: FolderView = FolderView {
        tiles: false,
        by_date: false,
        size: 0,
    };

    fn folder(id: &str) -> FolderMap {
        FolderMap {
            id: id.into(),
            title: "Private folder title".into(),
            ..Default::default()
        }
    }

    #[test]
    fn only_explicit_choices_persist_across_first_save_and_restart() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let mut opened = Store::create_personal(profile.personal()).unwrap();
        let id = opened.store.new_folder_id(1).unwrap();
        let maps = &mut opened.file.maps;
        maps.push(folder(&id));
        opened
            .file
            .board
            .run(maps, 0, crate::board::Command::Folder(1, crate::p(0., 0.)))
            .unwrap();
        assert!(opened.store.folder_views(&profile, maps).is_empty());
        assert!(!dir.path().join(FILE).exists());
        opened.store.save_folder_view(&profile, &id, TILES).unwrap();
        opened.store.flush(&Layout::capture(maps)).unwrap();
        let reopened = Store::open(profile.personal(), None).unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        assert_eq!(
            reopened.store.folder_views(&profile, &reopened.file.maps),
            HashMap::from([(id.clone(), TILES)])
        );
        assert!(
            reopened
                .store
                .folder_views(&profile, &[folder("different")])
                .is_empty()
        );
        let raw = fs::read_to_string(dir.path().join(FILE)).unwrap();
        for private in [&*id, "Private folder title", "library.json", "personal"] {
            assert!(!raw.contains(private));
        }
    }

    #[test]
    fn protected_preferences_are_bound_to_the_folder_and_never_update_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let fixture = include_bytes!("../fixtures/protected/library.json");
        fs::write(profile.personal(), fixture).unwrap();
        let store = Store::open(profile.personal(), Some("workspace-fixture-only"))
            .unwrap()
            .store;
        let maps = [folder("hidden-folder-id"), folder("another-folder-id")];
        store
            .save_folder_view(&profile, &maps[0].id, TILES)
            .unwrap();
        store.save_folder_view(&profile, &maps[1].id, MAP).unwrap();
        assert_eq!(fs::read(profile.personal()).unwrap(), fixture);
        let raw = fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(raw.contains(vault::MAP_VIEW));
        for private in [
            "hidden-folder-id",
            "another-folder-id",
            "Private folder title",
            "by_date",
            "tiles",
            "workspace-fixture-only",
        ] {
            assert!(!raw.contains(private));
        }
        let reopened = store
            .access()
            .unwrap()
            .reopen(profile.personal())
            .unwrap()
            .store;
        let views = reopened.folder_views(&profile, &maps);
        assert_eq!(views[&maps[0].id], TILES);
        assert_eq!(views[&maps[1].id], MAP);
        let (mut entries, expected) = profile.view_index::<Entry>(FILE).unwrap();
        entries[0].data = entries[1].data.clone();
        profile.write_views(FILE, &entries, expected).unwrap();
        assert_eq!(
            reopened.folder_views(&profile, &maps),
            HashMap::from([(maps[1].id.clone(), MAP)])
        );
    }

    #[test]
    fn removing_one_space_or_an_external_file_preserves_other_choices() {
        let dir = tempfile::tempdir().unwrap();
        let mut profile = Profile::load_in(dir.path()).unwrap();
        let path = profile.personal().with_file_name("external.json");
        let local = Store::create_personal(profile.personal()).unwrap().store;
        let demo = Store::create_personal(&path)
            .unwrap()
            .store
            .add_demo()
            .unwrap()
            .store;
        profile.activate(&path, false).unwrap();
        let other = demo.switch("personal").unwrap().store;
        let maps = [folder("same-id")];
        demo.save_folder_view(&profile, "same-id", MAP).unwrap();
        assert!(other.folder_views(&profile, &maps).is_empty());
        other.save_folder_view(&profile, "same-id", TILES).unwrap();
        assert!(local.folder_views(&profile, &maps).is_empty());
        local.save_folder_view(&profile, "same-id", MAP).unwrap();
        profile.forget_camera_project(&path, "demo");
        assert!(demo.folder_views(&profile, &maps).is_empty());
        assert_eq!(other.folder_views(&profile, &maps)["same-id"], TILES);
        profile.forget(&path).unwrap();
        assert!(other.folder_views(&profile, &maps).is_empty());
        assert_eq!(local.folder_views(&profile, &maps)["same-id"], MAP);
    }

    #[test]
    fn refreshing_a_choice_evicts_the_next_oldest_row_at_capacity() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let store = Store::create_personal(profile.personal()).unwrap().store;
        let (file, space, binding) = store.view_key();
        let entries: Vec<_> = (0..MAX_ENTRIES)
            .map(|i| Entry {
                file: file.clone(),
                space: space.clone(),
                folder: folder_key(&binding, &i.to_string()),
                data: serde_json::to_string(&TILES).unwrap(),
            })
            .collect();
        profile.write_views(FILE, &entries, None).unwrap();
        store.save_folder_view(&profile, "0", MAP).unwrap();
        store.save_folder_view(&profile, "new", TILES).unwrap();
        assert_eq!(
            profile.view_index::<Entry>(FILE).unwrap().0.len(),
            MAX_ENTRIES
        );
        let views = store.folder_views(
            &profile,
            &[folder("0"), folder("1"), folder("2"), folder("new")],
        );
        assert_eq!(
            views,
            HashMap::from([
                ("0".into(), MAP),
                ("2".into(), TILES),
                ("new".into(), TILES)
            ])
        );
    }

    #[test]
    fn invalid_preferences_fall_back_without_overwriting_a_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let store = Store::create_personal(profile.personal()).unwrap().store;
        let maps = [folder("test")];
        let invalid = FolderView { size: 3, ..TILES };
        assert!(store.save_folder_view(&profile, "", TILES).is_err());
        assert!(store.save_folder_view(&profile, "test", invalid).is_err());
        assert!(!dir.path().join(FILE).exists());
        store.save_folder_view(&profile, "test", MAP).unwrap();
        let (mut entries, expected) = profile.view_index::<Entry>(FILE).unwrap();
        entries[0].data = serde_json::to_string(&invalid).unwrap();
        profile.write_views(FILE, &entries, expected).unwrap();
        assert!(store.folder_views(&profile, &maps).is_empty());
        let original = fs::read(profile.personal()).unwrap();
        fs::write(dir.path().join(FILE), &original).unwrap();
        assert!(store.save_folder_view(&profile, "test", MAP).is_err());
        assert_eq!(fs::read(dir.path().join(FILE)).unwrap(), original);
    }
}
