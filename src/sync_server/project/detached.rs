//! A newly published empty encrypted space has no immutable revisions.
//! Once its first local edit changes Videron.space we cannot prove common
//! ancestry by comparing a revision or a bootstrap digest. Keep a device-only
//! fingerprint of the former binding for that explicit folder choice. It
//! stores no plaintext paths or URLs, credentials or workspace names.
use super::*;
use crate::legacy_history::protection::remove_copy;

const SIZE: usize = 64;

fn hex_digest(raw: &[u8]) -> String {
    Sha256::digest(raw)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn name(path: &Path) -> String {
    let path = identity(path);
    let id = hex_digest(path.as_os_str().as_encoded_bytes());
    format!(".detached-{id}.sync")
}

pub(super) fn fingerprint(link: &Link) -> Result<String> {
    let scope = serde_json::to_vec(&(
        name(link.path()),
        &link.origin,
        &link.pin,
        &link.project,
        &link.lineage,
        link.encrypted,
    ))
    .map_err(|_| Error::Settings)?;
    Ok(hex_digest(&scope))
}

pub(super) fn read(dir: &Path, path: &Path) -> Result<Option<String>> {
    let root = Directory::root(dir).map_err(|_| Error::Settings)?;
    match root.bytes(name(path).as_ref(), SIZE) {
        Err(MISSING) => Ok(None),
        Ok(raw) => String::from_utf8(raw)
            .ok()
            .filter(|s| valid_id(s))
            .map(Some)
            .ok_or(Error::Settings),
        _ => Err(Error::Settings),
    }
}

pub(super) fn save(dir: &Path, link: &Link) -> Result<()> {
    let prior = read(dir, link.path())?;
    let data = fingerprint(link)?;
    if prior.as_ref() == Some(&data) {
        return Ok(());
    }
    let digest = prior.map(|s| Sha256::digest(s).into());
    atomic_file::write_limited(&dir.join(name(link.path())), data.as_bytes(), digest, SIZE)
        .map_err(|_| Error::Settings)
}

/// Called only after retrieving the manifest through an authenticated
/// connection, never during discovery. The local file still needs ordinary
/// bootstrap checks, password authentication and a verified lineage on sync.
pub(super) fn previous(dir: &Path, mut candidate: Link) -> Result<Option<Link>> {
    let Some(prior) = read(dir, candidate.path())? else {
        return Ok(None);
    };
    for encrypted in [false, true] {
        candidate.encrypted = encrypted;
        if fingerprint(&candidate)? == prior {
            return Ok(Some(candidate));
        }
    }
    Err(Error::WrongFolder)
}

pub(super) fn forget(dir: &Path, path: &Path) {
    if let Ok(Some(value)) = read(dir, path)
        && let Ok(root) = Directory::root(dir)
    {
        let _ = remove_copy(&root, &name(path), &Sha256::digest(value).into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn link(store: &Store) -> Link {
        Link {
            path: store.path().into(),
            origin: "https://127.0.0.1:12345".into(),
            pin: "a".repeat(64),
            project: "b".repeat(64),
            lineage: store.server_lineage().unwrap().into(),
            encrypted: store.encrypted(),
            paused: false,
            pending: false,
            protected_lineage: None,
        }
    }

    #[test]
    fn offline_detach_requires_the_exact_pause_state_and_retains_only_a_fingerprint() {
        for password in [None, Some("offline-only")] {
            let profile = tempdir().unwrap();
            let dir = profile.path();
            let folder = tempdir().unwrap();
            let path = folder.path().join(working::MAIN);
            let initial = Store::create_workspace(&path, "Test", password).unwrap();
            let store = &initial.store;
            let original = link(store);
            original.register(dir, None).unwrap();
            assert_eq!(
                Link::local_for(dir, store).unwrap().as_ref(),
                Some(&original)
            );
            original.pause(dir).unwrap();
            assert_eq!(original.detach(dir), Err(Error::Changed));
            assert_eq!(read(dir, &path).unwrap(), None);
            let paused = Link::local_for(dir, store).unwrap().unwrap();
            assert!(paused.paused());
            let saved = fs::read(&path).unwrap();
            paused.detach(dir).unwrap();
            assert_eq!(fs::read(&path).unwrap(), saved);
            assert_eq!(fs::read(dir.join(FILE)).unwrap(), b"[]");
            let id = read(dir, &path).unwrap().unwrap();
            assert!(valid_id(&id));
            assert!(!id.contains(&original.pin));
            let edit = store
                .create_note("First edit", "Offline", None, 1., 1.)
                .unwrap();
            assert_eq!(Link::local_for(dir, &edit.store).unwrap(), None);
            assert!(!Link::bound(dir, &edit.store).unwrap());
            let candidate = link(&edit.store);
            assert_eq!(previous(dir, candidate).unwrap(), Some(original.clone()));
            let mut access = Access {
                endpoint: crate::sync_server::address::endpoints(&original.origin)
                    .unwrap()
                    .remove(0),
                pin: original.pin.clone(),
                token: Default::default(),
                device: String::new(),
                paired: false,
            };
            assert!(Link::can_reattach(dir, &access, original.id(), &edit.store));
            assert!(!Link::can_reattach(dir, &access, "", &edit.store));
            access.pin = "0".repeat(64);
            assert!(!Link::can_reattach(
                dir,
                &access,
                original.id(),
                &edit.store
            ));
            access.pin.clone_from(&original.pin);
            for wrong in 0..4 {
                let mut other = original.clone();
                match wrong {
                    0 => other.origin = "https://127.0.0.1:12346".into(),
                    1 => other.pin = "c".repeat(64),
                    2 => other.project = "d".repeat(64),
                    _ => other.lineage = "e".repeat(64),
                }
                assert_eq!(previous(dir, other), Err(Error::WrongFolder));
            }
            assert!(registry(dir).unwrap().0.is_empty());
            forget(dir, &path);
            assert!(!Link::can_reattach(
                dir,
                &access,
                original.id(),
                &edit.store
            ));
            assert_eq!(previous(dir, original).unwrap(), None);
        }
    }

    #[test]
    fn stale_pending_and_half_migrated_entries_are_not_manageable_offline() {
        let profile = tempdir().unwrap();
        let dir = profile.path();
        let folder = tempdir().unwrap();
        let file =
            Store::create_workspace(&folder.path().join(working::MAIN), "Test", None).unwrap();
        let store = &file.store;
        let original = link(store);
        let mut stale = original.clone();
        stale.lineage = "f".repeat(64);
        let mut pending = original.clone();
        pending.pending = true;
        let mut migrating = original.clone();
        migrating.protected_lineage = Some("d".repeat(64));
        for (entry, error) in [
            (stale, Error::Changed),
            (pending, Error::Changed),
            (migrating, Error::ProtectionPending),
        ] {
            let bytes = serde_json::to_vec(&[&entry]).unwrap();
            fs::write(dir.join(FILE), &bytes).unwrap();
            assert_eq!(Link::local_for(dir, store), Err(error));
            assert_eq!(original.detach(dir), Err(Error::Changed));
            if entry.pending || entry.protected_lineage.is_some() {
                assert_eq!(entry.detach(dir), Err(error));
            }
            assert_eq!(fs::read(dir.join(FILE)).unwrap(), bytes);
            assert_eq!(read(dir, store.path()).unwrap(), None);
        }
    }

    #[test]
    fn stale_open_store_cannot_authorize_management_of_a_changed_file() {
        let profile = tempdir().unwrap();
        let dir = profile.path();
        let folder = tempdir().unwrap();
        let file =
            Store::create_workspace(&folder.path().join(working::MAIN), "Test", None).unwrap();
        let original = link(&file.store);
        original.register(dir, None).unwrap();
        let current = file
            .store
            .create_note("Elsewhere", "Offline", None, 1., 1.)
            .unwrap();
        assert_eq!(Link::local_for(dir, &file.store), Err(Error::Changed));
        assert_eq!(
            Link::local_for(dir, &current.store).unwrap(),
            Some(original)
        );
    }

    #[test]
    fn malformed_receipt_does_not_replace_or_erase_existing_files() {
        let profile = tempdir().unwrap();
        let dir = profile.path();
        let folder = tempdir().unwrap();
        let file =
            Store::create_workspace(&folder.path().join(working::MAIN), "Test", None).unwrap();
        let original = link(&file.store);
        original.register(dir, None).unwrap();
        let filename = dir.join(name(original.path()));
        fs::write(&filename, b"unrelated").unwrap();
        assert_eq!(original.detach(dir), Err(Error::Settings));
        assert_eq!(previous(dir, original.clone()), Err(Error::Settings));
        forget(dir, original.path());
        assert_eq!(fs::read(&filename).unwrap(), b"unrelated");
        assert_eq!(Link::local_for(dir, &file.store).unwrap(), Some(original));
    }
}
