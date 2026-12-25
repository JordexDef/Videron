//! Device-local navigation for one workspace. Page numbers only have meaning
//! in the current projection, so persist a fingerprint of the folder instead.
use super::{
    BAD, Result, Store,
    camera::{ViewWrite, digest},
};
use crate::{folders::FolderMap, profile::Profile};
use serde::{Deserialize, Serialize};

pub(super) const FILE: &str = "navigation.json";
pub(super) const LAYOUT: &str = "map-layout.json";

// Keep project-specific navigation (including link visibility) independent
// of the library's placement mode. Both writes retain sealed bytes only.
#[derive(Clone)]
pub struct NavigationWrite {
    project: ViewWrite,
    library: Option<ViewWrite>,
}

impl NavigationWrite {
    pub fn finish(&self) -> Result<()> {
        self.project.finish()?;
        if let Some(write) = &self.library {
            write.finish()?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NavigationMode {
    /// The folder's own layout decides between a map and tiles.
    Map,
    List,
    All,
    Pinned,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Navigation {
    /// Preferred tree width in logical pixels, before viewport constraints.
    pub width: f32,
    pub tree: bool,
    /// Index in the active workspace's maps, with the root at zero.
    pub page: usize,
    pub mode: NavigationMode,
    pub floating: bool,
    pub free_layout: bool,
    /// Keep the user's choice while free layout temporarily hides lines.
    pub hide_links: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    width: f32,
    tree: bool,
    folder: String,
    mode: NavigationMode,
    floating: bool,
    #[serde(default)]
    free_layout: Option<bool>,
    #[serde(default)]
    hide_links: Option<bool>,
}

fn width(value: f32) -> Option<f32> {
    (value.is_finite() && value > 0.).then(|| value.clamp(200., 480.))
}

fn folder_key(binding: &str, id: &str) -> String {
    digest(format!("{binding}:{id}"))
}

impl Store {
    /// Seed device preferences from an older Go space on first open only.
    pub fn initial_map_layout(&self) -> (bool, bool) {
        let view = &self.original_space()["view"];
        let library = &self.original.document["view"];
        (
            library["manualLayout"]
                .as_bool()
                .unwrap_or(view["manualLayout"] == true),
            view["links"].as_bool().unwrap_or(library["links"] != false),
        )
    }

    pub fn library_layout(&self, profile: &Profile) -> Option<bool> {
        if !self.library() {
            return None;
        }
        let file = super::camera::file_id(self.path());
        let data = profile.view_data(LAYOUT, &file, &digest(""))?;
        self.decode_view(&format!("layout:{file}"), data)
    }
    pub fn restore_navigation(&self, profile: &Profile, maps: &[FolderMap]) -> Option<Navigation> {
        maps.first()?;
        let (file, space, binding) = self.view_key();
        let data = profile.view_data(FILE, &file, &space)?;
        let binding = format!("navigation:{binding}");
        let saved: Saved = self.decode_view(&binding, data)?;
        let width = width(saved.width)?;
        if saved.folder.len() != 64 || !saved.folder.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let page = maps
            .iter()
            .position(|map| folder_key(&binding, &map.id) == saved.folder);
        // A removed folder must not transfer its layout to the root or to a
        // different folder that now occupies the old slot.
        Some(Navigation {
            width,
            free_layout: self
                .library_layout(profile)
                .or(saved.free_layout)
                .unwrap_or_else(|| self.initial_map_layout().0),
            hide_links: saved
                .hide_links
                .unwrap_or_else(|| !self.initial_map_layout().1),
            tree: saved.tree,
            page: page.unwrap_or(0),
            mode: if page.is_some() {
                saved.mode
            } else {
                NavigationMode::Map
            },
            floating: saved.floating && page.is_some_and(|p| p > 0),
        })
    }

    pub fn prepare_navigation(
        &self,
        profile: &Profile,
        maps: &[FolderMap],
        state: Navigation,
    ) -> Result<NavigationWrite> {
        let map = maps.get(state.page).ok_or(BAD)?;
        let (file, space, binding) = self.view_key();
        let binding = format!("navigation:{binding}");
        let saved = Saved {
            width: width(state.width).ok_or(BAD)?,
            tree: state.tree,
            free_layout: Some(state.free_layout),
            hide_links: Some(state.hide_links),
            folder: folder_key(&binding, &map.id),
            mode: state.mode,
            floating: state.floating && state.page > 0,
        };
        let data = self.encode_view(&binding, &saved)?;
        let library = if self.library() {
            let data = self.encode_view(&format!("layout:{file}"), &state.free_layout)?;
            Some(ViewWrite::new(
                profile,
                LAYOUT,
                file.clone(),
                digest(""),
                Some(data),
            ))
        } else {
            None
        };
        Ok(NavigationWrite {
            project: ViewWrite::new(profile, FILE, file, space, Some(data)),
            library,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{save_layout::Layout, storage::FolderView, vault};
    use std::fs;

    const ROOT: Navigation = Navigation {
        width: 325.5,
        free_layout: false,
        hide_links: false,
        tree: false,
        page: 0,
        mode: NavigationMode::Map,
        floating: false,
    };
    const FOLDER: Navigation = Navigation {
        page: 1,
        mode: NavigationMode::List,
        floating: true,
        ..ROOT
    };

    fn folder(id: &str) -> FolderMap {
        FolderMap {
            id: id.into(),
            title: "Private folder title".into(),
            ..Default::default()
        }
    }

    fn save(store: &Store, profile: &Profile, maps: &[FolderMap], state: Navigation) {
        store
            .prepare_navigation(profile, maps, state)
            .unwrap()
            .finish()
            .unwrap();
    }

    #[test]
    fn old_profiles_start_without_navigation_and_keep_their_camera_and_tile_choices() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let mut opened = Store::create_personal(profile.personal()).unwrap();
        let maps = &mut opened.file.maps;
        let store = &opened.store;
        maps[0].scene.camera.zoom = 1.75;
        store
            .prepare_cameras(&profile, maps, &[true])
            .unwrap()
            .finish()
            .unwrap();
        let tiles = FolderView {
            tiles: true,
            by_date: false,
            size: 2,
        };
        store
            .save_folder_view(&profile, "private-folder-id", tiles)
            .unwrap();
        assert_eq!(store.restore_navigation(&profile, maps), None);
        assert!(!dir.path().join(FILE).exists());

        let before = fs::read(profile.personal()).unwrap();
        maps.push(folder("private-folder-id"));
        let queued = store.prepare_navigation(&profile, maps, ROOT).unwrap();
        let worker = queued.clone();
        queued.finish().unwrap();
        save(store, &profile, maps, FOLDER);
        worker.finish().unwrap();
        assert_eq!(fs::read(profile.personal()).unwrap(), before);
        let raw = fs::read_to_string(dir.path().join(FILE)).unwrap();
        for secret in [
            "private-folder-id",
            "Private folder title",
            "library.json",
            "personal",
        ] {
            assert!(!raw.contains(secret));
        }

        let profile = Profile::load_in(dir.path()).unwrap();
        let store = Store::open(profile.personal(), None).unwrap().store;
        assert_eq!(store.restore_navigation(&profile, maps), Some(FOLDER));
        maps.insert(1, folder("other-id"));
        assert_eq!(
            store.restore_navigation(&profile, maps),
            Some(Navigation { page: 2, ..FOLDER })
        );
        assert_eq!(
            store.folder_views(&profile, maps)["private-folder-id"],
            tiles
        );
        maps.pop();
        assert_eq!(store.restore_navigation(&profile, maps), Some(ROOT));
        maps[0].scene.camera.zoom = 1.;
        let mut seen = [false; 2];
        store.restore_cameras(&profile, maps, &mut seen);
        assert_eq!(seen, [true, false]);
        assert_eq!(maps[0].scene.camera.zoom, 1.75);
    }

    #[test]
    fn inline_projects_share_placement_only_and_other_libraries_keep_their_own_mode() {
        let dir = tempfile::tempdir().unwrap();
        let mut profile = Profile::load_in(dir.path()).unwrap();
        let local = Store::create_personal(profile.personal()).unwrap().store;
        let path = profile.personal().with_file_name("external.json");
        let demo = Store::create_personal(&path)
            .unwrap()
            .store
            .add_demo()
            .unwrap()
            .store;
        profile.activate(&path, false).unwrap();
        let other = demo.switch("personal").unwrap().store;
        let maps = [FolderMap::default(), folder("same-id")];
        let all = Navigation {
            free_layout: true,
            hide_links: true,
            mode: NavigationMode::All,
            ..ROOT
        };
        let pinned = Navigation {
            tree: true,
            mode: NavigationMode::Pinned,
            ..ROOT
        };
        save(&demo, &profile, &maps, FOLDER);
        assert_eq!(other.restore_navigation(&profile, &maps), None);
        assert_eq!(other.initial_map_layout(), (false, true));
        save(&other, &profile, &maps, all);
        let shared = Navigation {
            free_layout: true,
            ..FOLDER
        };
        let reopened = Store::open(&path, None).unwrap().store;
        let personal = reopened.switch("personal").unwrap().store;
        assert_eq!(personal.restore_navigation(&profile, &maps), Some(all));
        assert_eq!(
            personal
                .switch("demo")
                .unwrap()
                .store
                .restore_navigation(&profile, &maps),
            Some(shared)
        );
        assert_eq!(local.restore_navigation(&profile, &maps), None);
        save(&local, &profile, &maps, pinned);
        assert_eq!(demo.restore_navigation(&profile, &maps), Some(shared));
        profile.forget_camera_project(&path, "demo");
        assert_eq!(demo.restore_navigation(&profile, &maps), None);
        assert_eq!(other.restore_navigation(&profile, &maps), Some(all));
        assert_eq!(demo.library_layout(&profile), Some(true));
        profile.forget(&path).unwrap();
        assert_eq!(demo.library_layout(&profile), None);
        assert_eq!(other.restore_navigation(&profile, &maps), None);
        assert_eq!(local.restore_navigation(&profile, &maps), Some(pinned));
    }

    #[test]
    fn password_changes_remove_old_preferences_and_protected_views_use_a_distinct_binding() {
        let dir = tempfile::tempdir().unwrap();
        let mut profile = Profile::load_in(dir.path()).unwrap();
        let opened = Store::create_personal(profile.personal()).unwrap();
        let layout = Layout::capture(&opened.file.maps);
        let maps = [FolderMap::default(), folder("hidden-folder-id")];
        save(&opened.store, &profile, &maps, FOLDER);
        let password = "workspace-fixture-only";
        let locked = opened
            .store
            .change_profile_password(None, Some(password), &layout, &mut profile)
            .unwrap();
        let path = dir.path().join(FILE);
        assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
        assert_eq!(fs::read_to_string(dir.path().join(LAYOUT)).unwrap(), "[]");
        let store = &locked.store;
        let before = fs::read(profile.personal()).unwrap();
        save(store, &profile, &maps, FOLDER);
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains(vault::MAP_VIEW));
        assert!(
            fs::read_to_string(dir.path().join(LAYOUT))
                .unwrap()
                .contains(vault::MAP_VIEW)
        );
        assert_eq!(store.library_layout(&profile), Some(false));
        for secret in [
            "hidden-folder-id",
            "Private folder title",
            "325.5",
            "floating",
            password,
        ] {
            assert!(!raw.contains(secret));
        }
        let (file, space, camera_binding) = store.view_key();
        let data = profile.view_data(FILE, &file, &space).unwrap();
        assert!(store.decode_view::<Saved>(&camera_binding, data).is_none());
        let reopened = store.access().unwrap().reopen(profile.personal()).unwrap();
        assert_eq!(
            reopened.store.restore_navigation(&profile, &maps),
            Some(FOLDER)
        );
        assert_eq!(fs::read(profile.personal()).unwrap(), before);
        reopened
            .store
            .change_profile_password(Some(password), None, &layout, &mut profile)
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
    }

    #[test]
    fn new_navigation_evicts_the_oldest_of_128_projects() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let opened = Store::create_personal(profile.personal()).unwrap();
        let rows: Vec<_> = (0..128)
            .map(|i| serde_json::json!({"file": digest(i.to_string()), "space": digest(""), "data": ""}))
            .collect();
        profile.write_views(FILE, &rows, None).unwrap();
        save(&opened.store, &profile, &opened.file.maps, ROOT);
        save(&opened.store, &profile, &opened.file.maps, ROOT);
        let (actual, _) = profile.view_index::<serde_json::Value>(FILE).unwrap();
        assert_eq!(actual.len(), 128);
        assert_eq!(actual[..127], rows[1..]);
    }

    #[test]
    fn widths_are_logical_and_invalid_data_never_overwrites_a_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let opened = Store::create_personal(profile.personal()).unwrap();
        let store = &opened.store;
        let maps = &opened.file.maps;
        let path = dir.path().join(FILE);
        for width in [f32::NAN, f32::INFINITY, -1., 0.] {
            assert!(
                store
                    .prepare_navigation(&profile, maps, Navigation { width, ..ROOT })
                    .is_err()
            );
        }
        assert!(store.prepare_navigation(&profile, maps, FOLDER).is_err());
        assert!(!path.exists());
        for (input, expected) in [(140., 200.), (325.5, 325.5), (600., 480.)] {
            save(
                store,
                &profile,
                maps,
                Navigation {
                    width: input,
                    ..ROOT
                },
            );
            assert_eq!(
                store.restore_navigation(&profile, maps).unwrap().width,
                expected
            );
        }
        let raw = fs::read_to_string(&path).unwrap();
        fs::write(&path, raw.replace("480.0", "800.0")).unwrap();
        assert_eq!(
            store.restore_navigation(&profile, maps).unwrap().width,
            480.
        );
        fs::write(&path, raw.replace("480.0", "-1.0")).unwrap();
        assert_eq!(store.restore_navigation(&profile, maps), None);
        fs::write(&path, raw.replace("map", "unknown")).unwrap();
        assert_eq!(store.restore_navigation(&profile, maps), None);
        fs::write(&path, b"[").unwrap();
        assert_eq!(store.restore_navigation(&profile, maps), None);
        let workspace = fs::read(profile.personal()).unwrap();
        for prefix in [b"".as_slice(), b"\xef\xbb\xbf  "] {
            let original = [prefix, &workspace].concat();
            fs::write(&path, &original).unwrap();
            assert!(
                store
                    .prepare_navigation(&profile, maps, ROOT)
                    .unwrap()
                    .finish()
                    .is_err()
            );
            assert_eq!(fs::read(&path).unwrap(), original);
        }
    }
}
