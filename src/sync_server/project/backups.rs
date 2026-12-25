//! A backup belongs to one active binding. A restored folder has a new
//! identity, no sync registration and no access to the original profile.
use super::*;
use crate::{
    storage::OpenFile,
    sync_server::{Project as CatalogProject, remote::digest_matches},
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Backup {
    pub id: String,
    pub kind: String,
    pub created: i64,
    pub size: u64,
    pub encrypted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Backups {
    pub revision: String,
    pub limit: u8,
    pub items: Vec<Backup>,
}

impl Backups {
    pub fn rolling_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.kind != "maintenance")
            .count()
    }

    pub(crate) fn parse(raw: &[u8], encrypted: bool) -> Result<Self> {
        let mut list: Self = serde_json::from_slice(raw).map_err(|_| Error::Protocol)?;
        if !valid_id(&list.revision)
            || !(1..=30).contains(&list.limit)
            || list.items.len() > 10_000
            || list.rolling_count() > usize::from(list.limit)
        {
            return Err(Error::Protocol);
        }
        let mut ids = HashSet::with_capacity(list.items.len());
        for item in &list.items {
            if !valid_id(&item.id)
                || !ids.insert(&item.id)
                || !matches!(item.kind.as_str(), "manual" | "auto" | "maintenance")
                || !(1..=253_402_300_799_999).contains(&item.created)
                || !(1..=(70u64 << 30)).contains(&item.size)
                || item.encrypted != encrypted
            {
                return Err(Error::Protocol);
            }
        }
        list.items
            .sort_unstable_by(|a, b| b.created.cmp(&a.created).then_with(|| a.id.cmp(&b.id)));
        Ok(list)
    }
}

impl Project {
    fn backup_binding(&self, link: &Link, store: &Store) -> Result<()> {
        self.cancel.check()?;
        if link.protected_lineage.is_some() {
            return Err(Error::Protected);
        }
        if !link.matches(store)
            || link.id() != self.id
            || !link.same_server(&self.access)
            || link.paused
            || link.pending
        {
            return Err(Error::Space);
        }
        if Link::for_store(&self.dir, &self.access, store)?.as_ref() != Some(link) {
            return Err(Error::Changed);
        }
        Ok(())
    }

    pub fn backups(&self, link: &Link, store: &Store) -> Result<Backups> {
        self.backup_binding(link, store)?;
        self.remote()?
            .backup_catalog(&link.lineage, link.encrypted, None, &self.cancel.request)
    }

    /// The caller flushes the editor and waits for normal sync. Verify the
    /// actual on-disk revision on the server before authorizing any eviction.
    pub fn create_backup(&self, link: &Link, store: &Store, revision: &str) -> Result<Backups> {
        self.backup_binding(link, store)?;
        if !valid_id(revision) {
            return Err(Error::BackupChanged);
        }
        let remote = self.remote()?;
        let index = remote.backup_manifest(&self.cancel.request)?;
        if !link.encrypted && link.lineage == index.previous_lineage {
            return Err(Error::Protected);
        }
        if index.lineage != link.lineage || index.main.is_empty() {
            return Err(Error::Space);
        }
        working::no_pending(store.path())?;
        let files = local(store.server_files())?;
        let confirmed = match store.server_head() {
            Some(head) => index.files.contains_key(&format!(
                ".videron-sync/{}/revisions/{head}.json",
                link.lineage
            )),
            None => digest_matches(&local(files.main())?, &index.main),
        };
        if !confirmed {
            return Err(Error::BackupBusy);
        }
        drop(index);
        self.backup_binding(link, store)?;
        let list = remote.backup_catalog(
            &link.lineage,
            link.encrypted,
            Some((revision, 0)),
            &self.cancel.request,
        )?;
        if list.revision == revision || !list.items.iter().any(|b| b.kind == "manual") {
            return Err(Error::Protocol);
        }
        Ok(list)
    }

    pub fn set_backup_limit(
        &self,
        link: &Link,
        store: &Store,
        revision: &str,
        limit: u8,
    ) -> Result<Backups> {
        self.backup_binding(link, store)?;
        if !valid_id(revision) || !(1..=30).contains(&limit) {
            return Err(Error::BackupChanged);
        }
        let list = self.remote()?.backup_catalog(
            &link.lineage,
            link.encrypted,
            Some((revision, limit)),
            &self.cancel.request,
        )?;
        if list.limit != limit {
            return Err(Error::Protocol);
        }
        Ok(list)
    }

    /// target must be an empty directory owned by the caller. Keep and
    /// register it only after this verification and a final UI session check.
    pub fn restore_backup(
        &self,
        link: &Link,
        store: &Store,
        list: &Backups,
        id: &str,
        name: &str,
        target: &Path,
    ) -> Result<OpenFile> {
        self.backup_binding(link, store)?;
        if !CatalogProject::valid_name(name) {
            return Err(Error::Name);
        }
        if !valid_id(id) {
            return Err(Error::BackupChanged);
        }
        let item = list
            .items
            .iter()
            .find(|item| item.id == id)
            .ok_or(Error::BackupChanged)?;
        let destination = Selection::check(&self.dir, target)?.empty()?;
        let folder = destination.parent().ok_or(Error::WrongFolder)?;
        working::no_pending(store.path())?;
        let files = local(store.server_files())?;
        let remote = self.remote()?;
        let fresh =
            remote.backup_catalog(&link.lineage, link.encrypted, None, &self.cancel.request)?;
        if list.revision != fresh.revision
            || list.limit != fresh.limit
            || !fresh.items.contains(item)
        {
            return Err(Error::BackupChanged);
        }
        let restored = remote.download_backup(
            &link.lineage,
            item,
            &self.cancel.request,
            |format, reader| {
                store
                    .restore_backup(folder, name, format, reader, &|| self.cancel.stopped())
                    .map_err(|_| Error::BackupInvalid)
            },
        )?;
        self.backup_binding(link, store)?;
        working::no_pending(store.path())?;
        files.current().map_err(|_| Error::Changed)?;
        if restored.store.path() != destination
            || restored.store.encrypted() != link.encrypted
            || !restored.store.shared_folder()
            || restored.store.server_lineage() == Some(link.lineage.as_str())
            || Link::bound(&self.dir, &restored.store)?
        {
            return Err(Error::BackupInvalid);
        }
        local(restored.store.server_files())?;
        Ok(restored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    #[ignore = "requires a fresh tools/server-test.ps1 -Tunnel -ManagedBackups fixture"]
    fn encrypted_backup_over_tunnel() {
        use std::{env, net::SocketAddr};
        let profile = tempfile::tempdir().unwrap();
        let dir = profile.path();
        let url = env::var("VIDERON_SERVER_TUNNEL_URL").unwrap();
        let addr: SocketAddr = url.strip_prefix("https://").unwrap().parse().unwrap();
        assert!(addr.ip().is_loopback() && addr.port() != 0);
        assert_eq!(
            env::var("VIDERON_SERVER_MANAGED_BACKUPS").as_deref(),
            Ok("1")
        );
        let password = zeroize::Zeroizing::new(env::var("VIDERON_SERVER_PASSWORD").unwrap());
        let client = crate::sync_server::login(dir, &url, &password, false, None).unwrap();
        assert!(client.access.tunnel());
        assert_eq!(client.tls.pin, env::var("VIDERON_SERVER_PIN").unwrap());
        let project = Project::new(dir, &client.access, "", Cancel::default());
        let pass = Some("test-encrypted-tunnel-79");
        let (link, _) = project.publish_empty("Source", pass, None).unwrap();
        let source = Store::open(link.path(), pass).unwrap();
        let edited = source
            .store
            .create_note("A long note", &"Example ".repeat(24_000), None, 0., 0.)
            .unwrap();
        let id = edited.file.maps[0].scene.nodes[0].id.clone();
        let store = edited.store;
        project
            .exchange(&link, &store, &mut Cache::default())
            .unwrap();
        let empty = project.backups(&link, &store).unwrap();
        let list = project
            .create_backup(&link, &store, &empty.revision)
            .unwrap();
        assert!(list.items[0].encrypted && list.items[0].size > 64 * 1024);
        let target = tempfile::tempdir_in(dir).unwrap();
        let copy = project
            .restore_backup(
                &link,
                &store,
                &list,
                &list.items[0].id,
                "Recovered",
                target.path(),
            )
            .unwrap();
        let reopened = Store::open(copy.store.path(), pass).unwrap();
        assert_eq!(
            reopened.store.editor_note(&id).unwrap()["plain"],
            store.editor_note(&id).unwrap()["plain"]
        );
        assert!(!Link::bound(dir, &reopened.store).unwrap());
    }

    #[test]
    fn catalog_is_bounded_and_distinguishes_maintenance_backups() {
        let row =
            json!({"id":"a".repeat(64),"kind":"manual","size":1,"created":123,"encrypted":true});
        let mut admin = row.clone();
        admin["kind"] = json!("maintenance");
        admin["id"] = json!("b".repeat(64));
        admin["created"] = json!(456);
        let mut doc = json!({"revision":"0".repeat(64),"limit":1,"items":[row,admin]});
        let read = |d: &serde_json::Value| Backups::parse(d.to_string().as_bytes(), true);
        let ok = read(&doc).unwrap();
        assert_eq!(ok.items[0].kind, "maintenance");
        assert_eq!(ok.rolling_count(), 1);
        for (field, bad) in [
            ("kind", json!("auto")),
            ("kind", json!("other")),
            ("created", json!(0)),
            ("size", json!(0)),
            ("size", json!((70u64 << 30) + 1)),
            ("id", row["id"].clone()),
            ("id", json!("untrusted")),
            ("encrypted", json!(false)),
        ] {
            let mut changed = doc.clone();
            changed["items"][1][field] = bad;
            assert_eq!(read(&changed), Err(Error::Protocol))
        }
        doc["limit"] = json!(31);
        assert!(read(&doc).is_err());
    }
}
