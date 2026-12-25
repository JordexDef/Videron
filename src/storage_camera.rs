//! Device-local map views. Never serialize the projection, or include camera
//! changes in the workspace save queue, history, undo stack or synchronization.
use super::*;
use crate::{
    Camera,
    folders::FolderMap,
    legacy_history::{Directory, MISSING},
    p,
    profile::{Profile, identity},
};
use serde::{Serialize, de::DeserializeOwned};

const FILE: &str = "map-views.json";
const LIMIT: usize = 1024 * 1024;
const MAX_SPACES: usize = 128;

pub(super) fn digest(input: impl AsRef<[u8]>) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(input) {
        write!(hex, "{byte:02x}").expect("writing to a string");
    }
    hex
}
pub(super) fn file_id(path: &Path) -> String {
    digest(identity(path).as_os_str().as_encoded_bytes())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    file: String,
    space: String,
    data: String,
}

#[derive(Serialize, Deserialize)]
struct View {
    x: f32,
    y: f32,
    zoom: f32,
    anchor: Option<String>,
}

fn valid(camera: Camera) -> bool {
    let c = camera.center;
    c.x.abs() <= 9_007_199_254_740_991.
        && c.y.abs() <= 9_007_199_254_740_991.
        && (0.04..=5.).contains(&camera.zoom)
}

// A path may be reused for a different file. Check a device-local witness to
// the previous scene without persisting a note ID, title or a list of IDs.
// Distances use squared lengths so no roots or per-node hashing are needed.
fn anchor(page: &FolderMap, maps: &[FolderMap], camera: Camera) -> Option<String> {
    let center = camera.center;
    let node = page
        .scene
        .nodes
        .iter()
        .map(|n| ((n.pos - center).norm2(), "note", n.id.as_str()));
    let folder = page.markers.iter().filter_map(|m| {
        Some((
            (m.pos - center).norm2(),
            "folder",
            maps.get(m.target)?.id.as_str(),
        ))
    });
    let nearest = node
        .chain(folder)
        .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.2.cmp(b.2)));
    if let Some((_, kind, id)) = nearest {
        return Some(digest(format!("{kind}:{id}")));
    }
    let grid = page
        .grids
        .iter()
        .map(|g| ((g.center - center).norm2(), "grid", g.id));
    let ink = page
        .ink
        .iter()
        .map(|i| ((i.origin - center).norm2(), "ink", i.id));
    grid.chain(ink)
        .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.2.cmp(&b.2)))
        .map(|(_, kind, id)| digest(format!("{kind}:{id}")))
}

// A newly created note or a dragged object can become the nearest one.
// Only on that uncommon path, look for the old witness elsewhere on this
// same page. Do not let an identical ID in another folder validate it.
fn matches_page(
    page: &FolderMap,
    maps: &[FolderMap],
    camera: Camera,
    expected: Option<&str>,
) -> bool {
    if anchor(page, maps, camera).as_deref() == expected {
        return true;
    }
    let Some(expected) = expected else {
        return false;
    };
    page.scene
        .nodes
        .iter()
        .any(|n| digest(format!("note:{}", n.id)) == expected)
        || page
            .markers
            .iter()
            .filter_map(|m| maps.get(m.target))
            .any(|folder| digest(format!("folder:{}", folder.id)) == expected)
        || page
            .grids
            .iter()
            .any(|g| digest(format!("grid:{}", g.id)) == expected)
        || page
            .ink
            .iter()
            .any(|i| digest(format!("ink:{}", i.id)) == expected)
}

impl Profile {
    pub(super) fn view_index<T: DeserializeOwned>(
        &self,
        name: &str,
    ) -> Result<(Vec<T>, Option<[u8; 32]>)> {
        let dir = self.personal().parent().ok_or(BAD)?;
        match Directory::root(dir).and_then(|d| d.bytes(name.as_ref(), LIMIT)) {
            Ok(raw) => {
                // A workspace JSON dropped into the profile under the same name
                // must never be treated as an empty preferences file.
                let bytes = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw);
                if bytes.trim_ascii_start().starts_with(b"{") {
                    return Err(BAD);
                }
                Ok((
                    serde_json::from_slice(bytes).unwrap_or_default(),
                    Some(Sha256::digest(&raw).into()),
                ))
            }
            Err(MISSING) => Ok((vec![], None)),
            Err(e) => Err(e),
        }
    }

    pub(super) fn view_data(&self, name: &str, file: &str, space: &str) -> Option<String> {
        let (entries, _) = self.view_index::<Entry>(name).ok()?;
        entries
            .into_iter()
            .rev()
            .take(MAX_SPACES)
            .find(|e| e.file == file && e.space == space)
            .map(|e| e.data)
    }

    fn update_views(
        &self,
        name: &str,
        file: String,
        space: Option<String>,
        data: Option<String>,
    ) -> Result<()> {
        let (mut entries, expected) = self.view_index::<Entry>(name)?;
        let n = entries.len();
        entries.retain(|e| e.file != file || space.as_ref().is_some_and(|s| s != &e.space));
        if let (Some(space), Some(data)) = (space, data) {
            entries.push(Entry { file, space, data });
        } else if entries.len() == n {
            return Ok(());
        }
        self.write_views(
            name,
            &entries[entries.len().saturating_sub(MAX_SPACES)..],
            expected,
        )
    }

    pub(super) fn write_views(
        &self,
        name: &str,
        entries: &[impl Serialize],
        expected: Option<[u8; 32]>,
    ) -> Result<()> {
        let mut start = 0;
        let mut bytes = serde_json::to_vec(&entries[start..]).map_err(|_| BAD)?;
        while bytes.len() > LIMIT && start + 1 < entries.len() {
            start += 1;
            bytes = serde_json::to_vec(&entries[start..]).map_err(|_| BAD)?;
        }
        atomic_file::write_limited(
            &self.personal().with_file_name(name),
            &bytes,
            expected,
            LIMIT,
        )
    }

    pub fn forget_cameras(&self, path: &Path) {
        self.forget_views(file_id(path), None);
    }
    pub fn forget_camera_project(&self, path: &Path, id: &str) {
        self.forget_views(file_id(path), Some(digest(id)));
    }
    fn forget_views(&self, file: String, space: Option<String>) {
        let _ = quick_draft::forget(self, &file, space.as_deref());
        let _ = self.forget_folder_views(&file, space.as_deref());
        let _ = self.update_views(navigation::FILE, file.clone(), space.clone(), None);
        if space.is_none() {
            let _ = self.update_views(navigation::LAYOUT, file.clone(), None, None);
        }
        let _ = self.update_views(FILE, file, space, None);
    }
}

/// Publish once even if the UI is closing while a worker is still queued.
/// The worker never owns the store, a key or a decrypted workspace.
#[derive(Clone)]
pub struct ViewWrite(Arc<std::sync::Mutex<Option<Update>>>);

struct Update {
    profile: Profile,
    name: &'static str,
    file: String,
    space: String,
    data: Option<String>,
}

impl ViewWrite {
    pub(super) fn new(
        profile: &Profile,
        name: &'static str,
        file: String,
        space: String,
        data: Option<String>,
    ) -> Self {
        let update = Update {
            profile: profile.clone(),
            name,
            file,
            space,
            data,
        };
        Self(Arc::new(std::sync::Mutex::new(Some(update))))
    }

    pub fn finish(&self) -> Result<()> {
        let mut guard = self.0.lock().map_err(|_| BAD)?;
        if let Some(update) = guard.take() {
            // Keep the lock through atomic publication. A second caller must
            // wait for the first one before switching or forgetting a project.
            update.profile.update_views(
                update.name,
                update.file,
                Some(update.space),
                update.data,
            )?;
        }
        Ok(())
    }
}

impl Store {
    pub(super) fn view_key(&self) -> (String, String, String) {
        let file = file_id(self.path());
        let space = digest(self.active().unwrap_or_default());
        let binding = format!("{file}:{space}:{}", digest(self.file_binding()));
        (file, space, binding)
    }

    pub(super) fn encode_view(&self, binding: &str, value: &impl Serialize) -> Result<String> {
        if let Some(key) = &self.key {
            let raw = Zeroizing::new(serde_json::to_vec(value).map_err(|_| BAD)?);
            key.seal(vault::MAP_VIEW, binding, &raw).map_err(|_| BAD)
        } else {
            serde_json::to_string(value).map_err(|_| BAD)
        }
    }

    pub(super) fn decode_view<T: DeserializeOwned>(
        &self,
        binding: &str,
        data: String,
    ) -> Option<T> {
        let raw = if let Some(key) = &self.key {
            Envelope::parse(data.as_bytes(), vault::MAP_VIEW)
                .and_then(|env| env.open(key, binding))
                .ok()?
        } else {
            Zeroizing::new(data.into_bytes())
        };
        serde_json::from_slice(&raw).ok()
    }

    pub fn restore_cameras(&self, profile: &Profile, maps: &mut [FolderMap], seen: &mut [bool]) {
        let (file, space, binding) = self.view_key();
        let Some(data) = profile.view_data(FILE, &file, &space) else {
            return;
        };
        let Some(views) = self.decode_view::<HashMap<String, View>>(&binding, data) else {
            return;
        };
        for (i, flag) in seen.iter_mut().enumerate().take(maps.len()) {
            let page = &maps[i];
            let Some(view) = views.get(&digest(&page.id)) else {
                continue;
            };
            let camera = Camera {
                center: p(view.x, view.y),
                zoom: view.zoom,
            };
            if valid(camera) && matches_page(page, maps, camera, view.anchor.as_deref()) {
                maps[i].scene.camera = camera;
                *flag = true;
            }
        }
    }

    pub fn prepare_cameras(
        &self,
        profile: &Profile,
        maps: &[FolderMap],
        remembered: &[bool],
    ) -> Result<CameraWrite> {
        let mut views = std::collections::BTreeMap::new();
        for (page, &save) in maps.iter().zip(remembered) {
            let camera = page.scene.camera;
            if save && valid(camera) {
                views.insert(
                    digest(&page.id),
                    View {
                        x: camera.center.x,
                        y: camera.center.y,
                        zoom: camera.zoom,
                        anchor: anchor(page, maps, camera),
                    },
                );
            }
        }
        let (file, space, binding) = self.view_key();
        let data = if views.is_empty() {
            None
        } else {
            Some(self.encode_view(&binding, &views)?)
        };
        Ok(CameraWrite::new(profile, FILE, file, space, data))
    }

    #[cfg(test)]
    fn save_cameras(
        &self,
        profile: &Profile,
        maps: &[FolderMap],
        remembered: &[bool],
    ) -> Result<()> {
        self.prepare_cameras(profile, maps, remembered)?.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const VIEW: Camera = Camera {
        center: p(142.125, -36.625),
        zoom: 1.75,
    };

    fn restored(store: &Store, profile: &Profile, maps: &mut [FolderMap]) -> Option<Camera> {
        let mut seen = vec![false; maps.len()];
        store.restore_cameras(profile, maps, &mut seen);
        seen[0].then_some(maps[0].scene.camera)
    }

    #[test]
    fn encrypted_views_are_bound_to_the_file_and_space_and_omit_private_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let fixture = include_bytes!("../fixtures/protected/library.json");
        fs::write(profile.personal(), fixture).unwrap();
        let mut file = Store::open(profile.personal(), Some("workspace-fixture-only")).unwrap();
        let maps = &mut file.file.maps;
        maps[0].scene.camera = VIEW;
        maps.push(FolderMap {
            id: "hidden-folder-id".into(),
            title: "secret-title".into(),
            ..Default::default()
        });
        file.store
            .save_cameras(&profile, maps, &vec![true; maps.len()])
            .unwrap();
        assert_eq!(fs::read(profile.personal()).unwrap(), fixture);
        let bytes = fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(bytes.contains(vault::MAP_VIEW));
        for secret in [
            "secret-title",
            "hidden-folder-id",
            "personal",
            "library.json",
            "142.125",
            "36.625",
            "workspace-fixture-only",
            "\\\"zoom\\\"",
            "\\\"anchor\\\"",
        ] {
            assert!(!bytes.contains(secret));
        }
        let profile = Profile::load_in(dir.path()).unwrap();
        let mut reopened = file
            .store
            .access()
            .unwrap()
            .reopen(profile.personal())
            .unwrap();
        assert_eq!(
            restored(&reopened.store, &profile, &mut reopened.file.maps),
            Some(VIEW)
        );
        // Even swapping the outer lookup IDs cannot make an authenticated
        // record portable across two files opened with the same key.
        let other = dir.path().join("another-library.json");
        fs::write(&other, fixture).unwrap();
        let mut other = Store::open(&other, Some("workspace-fixture-only")).unwrap();
        let swapped = bytes.replace(&file_id(profile.personal()), &file_id(other.store.path()));
        fs::write(dir.path().join(FILE), swapped).unwrap();
        assert_eq!(restored(&other.store, &profile, &mut other.file.maps), None);
    }

    #[test]
    fn new_folder_view_survives_first_save_and_restart() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let mut file = Store::create_personal(profile.personal()).unwrap();
        let id = file.store.new_folder_id(1).unwrap();
        let maps = &mut file.file.maps;
        maps.push(FolderMap {
            id: id.clone(),
            title: "Test".into(),
            ..Default::default()
        });
        file.file
            .board
            .run(maps, 0, crate::board::Command::Folder(1, p(50., 0.)))
            .unwrap();
        maps[1].scene.camera = VIEW;
        file.store
            .save_cameras(&profile, maps, &[false, true])
            .unwrap();
        file.store.flush(&Layout::capture(maps)).unwrap();
        let mut other = Store::open(profile.personal(), None).unwrap();
        assert_eq!(other.file.maps[1].id, id);
        let mut seen = [false; 2];
        other
            .store
            .restore_cameras(&profile, &mut other.file.maps, &mut seen);
        assert_eq!(seen, [false, true]);
        assert_eq!(other.file.maps[1].scene.camera, VIEW);
    }

    #[test]
    fn forgotten_or_replaced_projects_do_not_reuse_the_previous_view() {
        let dir = tempfile::tempdir().unwrap();
        let mut profile = Profile::load_in(dir.path()).unwrap();
        let path = profile.personal().with_file_name("external.json");
        let mut file = Store::create_personal(&path)
            .unwrap()
            .store
            .add_demo()
            .unwrap();
        profile.activate(&path, false).unwrap();
        file.file.maps[0].scene.camera = VIEW;
        file.store
            .save_cameras(&profile, &file.file.maps, &[true])
            .unwrap();
        let mut other = file.store.switch("personal").unwrap();
        assert_eq!(restored(&other.store, &profile, &mut other.file.maps), None);
        assert_eq!(restored(&file.store, &profile, &mut other.file.maps), None);
        assert_eq!(
            restored(&file.store, &profile, &mut file.file.maps),
            Some(VIEW)
        );
        profile.forget_camera_project(&path, "demo");
        assert_eq!(restored(&file.store, &profile, &mut file.file.maps), None);
        file.store
            .save_cameras(&profile, &file.file.maps, &[true])
            .unwrap();
        let before = fs::read(&path).unwrap();
        profile.forget(&path).unwrap();
        assert_eq!(restored(&file.store, &profile, &mut file.file.maps), None);
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn moving_a_neighbor_does_not_invalidate_the_view_but_replacing_the_page_does() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let mut file = Store::create_personal(profile.personal()).unwrap();
        let maps = &mut file.file.maps;
        maps[0].scene.camera = VIEW;
        maps[0]
            .grids
            .push(crate::grid::Grid::new(1, VIEW.center, 2, 2));
        maps[0]
            .grids
            .push(crate::grid::Grid::new(2, p(0., 0.), 2, 2));
        file.store.save_cameras(&profile, maps, &[true]).unwrap();
        maps[0].grids[0].center = p(500., 0.);
        maps[0].scene.camera = Camera::default();
        assert_eq!(restored(&file.store, &profile, maps), Some(VIEW));
        let old = maps[0].grids.remove(0);
        maps.push(FolderMap {
            id: "different-folder".into(),
            grids: vec![old],
            ..Default::default()
        });
        assert_eq!(restored(&file.store, &profile, maps), None);
    }

    #[test]
    fn closing_drains_a_queued_publish_only_once_before_saving_the_latest_view() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let mut file = Store::create_personal(profile.personal()).unwrap();
        let maps = &mut file.file.maps;
        let old = file.store.prepare_cameras(&profile, maps, &[true]).unwrap();
        let worker = old.clone();
        assert!(!dir.path().join(FILE).exists());
        maps[0].scene.camera = VIEW;
        old.finish().unwrap();
        file.store.save_cameras(&profile, maps, &[true]).unwrap();
        worker.finish().unwrap();
        assert_eq!(restored(&file.store, &profile, maps), Some(VIEW));
    }

    #[test]
    fn invalid_zoom_corrupt_json_and_nonfinite_positions_use_normal_fit() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::load_in(dir.path()).unwrap();
        let mut file = Store::create_personal(profile.personal()).unwrap();
        for camera in [
            Camera { zoom: 0., ..VIEW },
            Camera { zoom: 5.1, ..VIEW },
            Camera {
                center: p(f32::NAN, 0.),
                ..VIEW
            },
            Camera {
                center: p(0., f32::INFINITY),
                ..VIEW
            },
        ] {
            file.file.maps[0].scene.camera = camera;
            file.store
                .save_cameras(&profile, &file.file.maps, &[true])
                .unwrap();
            assert!(!dir.path().join(FILE).exists());
        }
        let existing = fs::read(profile.personal()).unwrap();
        fs::write(dir.path().join(FILE), &existing).unwrap();
        file.file.maps[0].scene.camera = VIEW;
        assert!(
            file.store
                .save_cameras(&profile, &file.file.maps, &[true])
                .is_err()
        );
        assert_eq!(fs::read(dir.path().join(FILE)).unwrap(), existing);
        fs::write(dir.path().join(FILE), b"[").unwrap();
        assert_eq!(restored(&file.store, &profile, &mut file.file.maps), None);
        file.file.maps[0].scene.camera = VIEW;
        file.store
            .save_cameras(&profile, &file.file.maps, &[true])
            .unwrap();
        let bytes = fs::read_to_string(dir.path().join(FILE)).unwrap();
        fs::write(dir.path().join(FILE), bytes.replace("1.75", "5.25")).unwrap();
        assert_eq!(restored(&file.store, &profile, &mut file.file.maps), None);
    }
}
