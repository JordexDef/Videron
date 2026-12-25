#![cfg(feature = "server")]
//! One disposable data directory is upgraded by tools/check_legacy_servers.py.
use std::env;
use videron_map::{
    save_layout::Layout,
    storage::Store,
    sync_server::{
        self, Error,
        project::{Cancel, Project},
    },
};

#[test]
#[ignore = "requires the local archived servers started by tools/check_legacy_servers.py"]
fn legacy_project_upgrade() {
    let v: u32 = env::var("VD_LEGACY_VERSION").unwrap().parse().unwrap();
    let url = env::var("VD_LEGACY_URL").unwrap();
    let port: u16 = url
        .strip_prefix("https://127.0.0.1:")
        .unwrap()
        .parse()
        .unwrap();
    assert_ne!(port, 0);
    let pass = zeroize::Zeroizing::new(env::var("VD_LEGACY_PASSWORD").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path();
    let session = sync_server::login(profile, &url, &pass, false, None).unwrap();
    assert_eq!(session.catalog, v >= 46);
    assert_eq!(session.can_manage, v >= 47);
    assert!(session.projects.iter().any(|p| p.id.is_empty()));
    let access = &session.access;
    let default = Project::new(profile, access, "", Cancel::default());
    if v == 45 {
        assert!(default.open().unwrap().is_none());
        let file = Store::create_personal(&profile.join("library.json"))
            .unwrap()
            .store
            .create_note("Original 0.45", "keep me", None, 0., 0.)
            .unwrap();
        default
            .publish(&file.store, &Layout::capture(&file.file.maps))
            .unwrap();
        assert!(matches!(
            access.create_project(profile, "Other"),
            Err(Error::Legacy)
        ));
        let named = Project::new(profile, access, &"a".repeat(64), Cancel::default());
        assert!(
            named.open().is_err(),
            "named access must never fall back to default"
        );
    } else if v == 46 {
        let project = access.create_project(profile, "Empty 0.46").unwrap();
        assert!(!project.id.is_empty());
        assert!(
            Project::new(profile, access, &project.id, Cancel::default())
                .open()
                .unwrap()
                .is_none()
        );
    } else {
        let project = session
            .projects
            .iter()
            .find(|p| p.name == "Empty 0.46")
            .unwrap();
        let renamed = access
            .rename_project(profile, project, "Changed 0.47")
            .unwrap();
        access.delete_project(profile, &renamed).unwrap();
        assert_eq!(access.check(profile).unwrap().projects.len(), 1);
    }
    let second = tempfile::tempdir().unwrap();
    let link = Project::new(second.path(), access, "", Cancel::default())
        .open()
        .unwrap()
        .unwrap();
    let copy = Store::open(link.path(), None).unwrap();
    assert_eq!(copy.store.current_space().notes, 1);
    assert_eq!(copy.file.maps[0].scene.nodes[0].title, "Original 0.45");
}
