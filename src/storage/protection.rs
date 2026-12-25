//! Switching protection has one commit point: the CAS of Videron.space.
//! Before it, the old graph remains readable and complete. Afterwards only
//! the private, authenticated receipt can authorize retiring old records.
use super::*;
use crate::{
    history_write::Snapshot,
    legacy_history::{
        CHANGED, Directory, INVALID, Marker, UNSAFE, protection::Inventory, valid_id,
    },
    recovery_file::Journal,
};
use serde::Serialize;
use std::fs;

const PENDING: &str =
    "Сначала сохраните правки и проверьте файлы восстановления в папке пространства";
const EXTENSION: &str =
    "У файла есть дополнительные поля оболочки. Шифрование остановлено без потери данных";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    before: Inventory,
    after: Inventory,
}

pub struct Protection {
    source: Store,
    stage: Store,
    _dir: tempfile::TempDir,
    before: Option<Inventory>,
    after: Inventory,
}

pub(super) fn payload(space: &Value) -> Result<Zeroizing<String>> {
    serde_json::to_string(space)
        .map(Zeroizing::new)
        .map_err(|_| BAD)
}

pub(super) fn unwrap_space(disk: &[u8]) -> Result<Value> {
    let mut doc = parse(disk.strip_prefix(b"\xef\xbb\xbf").unwrap_or(disk))?;
    if doc["format"] == SPACE {
        // Encrypted Go spaces enclose the inner document, never the outer
        // wrapper. Do not silently drop fields added by a newer client.
        if doc["version"] != 1 || doc.as_object().ok_or(BAD)?.len() != 3 {
            return Err(EXTENSION);
        }
        doc = doc["space"].take();
    }
    Ok(doc)
}

pub(super) fn snapshot(space: &Value, lineage: &str, key: Option<&Key>) -> Result<Snapshot> {
    let marker: Marker = serde_json::from_value(space[MARKER].clone()).map_err(|_| INVALID)?;
    if marker.lineage != lineage {
        return Err(CHANGED);
    }
    let snap = Snapshot::from_payload(&payload(space)?, key, None)?;
    if !marker.head.is_empty() && marker.head != snap.head {
        return Err(CHANGED);
    }
    Ok(snap)
}

pub(super) fn fresh_lineage() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| UNSAFE)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

impl Store {
    fn protection_source(&self) -> Result<()> {
        if self.library()
            || self.encrypted()
            || !(self.shared_folder() || self.can_start_history())
            || self.path.file_name().is_none_or(|s| s != "Videron.space")
        {
            return Err(INVALID);
        }
        self.ensure_current()?;
        self.check_protection_recovery()
    }

    pub(crate) fn check_protection_recovery(&self) -> Result<()> {
        if self.has_pending_changes()
            || self.recovered
            || self.pending_token()?.is_some()
            || self.recovery_warning.is_some()
            || self.rejected_checkpoint.is_some()
        {
            return Err(PENDING);
        }
        // A shared directory can contain a recovery file from an offline
        // writer at another absolute path, hence with another journal id.
        let library_id = if self.library() {
            let hash = Sha256::digest(self.identity()?.as_os_str().as_encoded_bytes());
            Some(hash.iter().map(|b| format!("{b:02x}")).collect::<String>())
        } else {
            None
        };
        let folder = self.path.parent().ok_or(UNSAFE)?;
        for entry in fs::read_dir(folder).map_err(|_| UNSAFE)? {
            let name = entry.map_err(|_| UNSAFE)?.file_name();
            if let Some((id, kind)) = name
                .to_str()
                .and_then(|s| s.strip_prefix(".videron-recovery-"))
                .and_then(|s| s.split_once('.'))
                && valid_id(id)
                && library_id.as_deref().is_none_or(|own| own == id)
                && (kind == "pending" || kind.starts_with("conflict-"))
            {
                return Err(PENDING);
            }
        }
        Ok(())
    }

    /// The server may have received only the first unencrypted main, or
    /// another branch whose manifest is still missing on this machine.
    #[cfg(feature = "server")]
    pub fn include_protection_bootstrap(&self, main: &[u8]) -> Result<()> {
        let _guard = SAVE.lock().map_err(|_| BAD)?;
        let _lease = Journal::new(self.path())?.try_lease()?;
        self.protection_source()?;
        let space = unwrap_space(main)?;
        snapshot(&space, self.lineage().ok_or(INVALID)?, None)?.publish(self.path(), None)
    }

    #[cfg(feature = "server")]
    pub fn backup_public_key(&self) -> Result<Vec<u8>> {
        self.key
            .as_deref()
            .ok_or(vault::INVALID)?
            .backup_public_key()
    }

    pub fn prepare_protection(&self, password: &str) -> Result<Protection> {
        self.protection_source()?;
        let lineage = fresh_lineage()?;
        self.stage_protection(Arc::new(Key::new(password)?), &lineage, None)
    }

    /// An offline copy must keep its own head, mapped into exactly the
    /// server's new graph. The usual sync then merges or prompts as before.
    pub fn adopt_protection(&self, password: &str, new_main: &Path) -> Result<Protection> {
        self.protection_source()?;
        let old = self.lineage().ok_or(INVALID)?;
        let disk = atomic_file::read(new_main)?;
        let (key, clear) = Envelope::parse(&disk, SPACE)?.unlock(password, "")?;
        let key = Arc::new(key);
        let remote = Self::project(
            new_main.to_owned(),
            &disk,
            &clear,
            Some(SPACE),
            Some(key.clone()),
        )?;
        let lineage = remote
            .store
            .lineage()
            .filter(|s| valid_id(s))
            .ok_or(INVALID)?;
        let head = snapshot(&parse(&clear)?, lineage, Some(&key))?.head;
        let archive = Inventory::read(new_main, lineage)?;
        archive.verify_adoption(new_main, key.clone(), old, &head)?;
        self.stage_protection(key, lineage, Some((new_main, archive, head)))
    }

    fn stage_protection(
        &self,
        key: Arc<Key>,
        lineage: &str,
        remote: Option<(&Path, Inventory, String)>,
    ) -> Result<Protection> {
        let dir = tempfile::Builder::new()
            .prefix("videron-protect-")
            .tempdir()
            .map_err(|_| UNSAFE)?;
        let path = dir.path().join("Videron.space");
        if let Some((src, archive, _)) = &remote {
            archive.install(src, &path, key.clone())?;
        }
        let (mut value, old) = {
            let _guard = SAVE.lock().map_err(|_| BAD)?;
            let _lease = Journal::new(self.path())?.try_lease()?;
            self.protection_source()?;
            let disk = Zeroizing::new(atomic_file::read(self.path())?);
            if <[u8; 32]>::from(Sha256::digest(&*disk)) != self.digest {
                return Err(CHANGED);
            }
            let value = unwrap_space(&disk)?;
            let old = if let Some(id) = self.lineage() {
                let current = snapshot(&value, id, None)?;
                current.publish(self.path(), None)?;
                Some((Inventory::read(self.path(), id)?, current.head))
            } else {
                None
            };
            (value, old)
        };
        let before = if let Some((archive, head)) = old {
            let mapped = archive.rewrite(self.path(), &head, &path, lineage, key.clone())?;
            if let Some((_, _, remote_head)) = remote {
                archive.ensure_related(&path, key.clone(), lineage, &mapped.head, &remote_head)?;
            }
            value[MARKER] = json!({"lineage":lineage, "head":mapped.head});
            if let Some(parents) = mapped.parents {
                value[MARKER]["parents"] = json!(parents);
            }
            // The re-keyed revision must still exactly describe the main.
            snapshot(&value, lineage, Some(&key))?;
            Some(archive)
        } else {
            // A standalone Videron.space gets a fresh encrypted root, with
            // no plaintext bootstrap and no trust in nearby history folders.
            value[MARKER] = json!({"lineage":lineage});
            let current = snapshot(&value, lineage, Some(&key))?;
            current.publish(&path, Some(&key))?;
            value[MARKER]["head"] = json!(current.head);
            None
        };
        let clear = payload(&value)?;
        let encrypted = self.encode(&clear, Some(&key))?;
        atomic_file::write(&path, encrypted.as_bytes(), None)?;
        let after = Inventory::read(&path, lineage)?;
        // Do not publish a remote switch for which this client cannot persist
        // an authenticated recovery receipt within the vault payload limit.
        if let Some(old) = &before
            && old.receipt_bound() + after.receipt_bound() > legacy_history::SIZE
        {
            return Err("Слишком много записей истории для смены защиты пространства");
        }
        let staged = Self::project(
            path,
            encrypted.as_bytes(),
            clear.as_bytes(),
            Some(SPACE),
            Some(key),
        )?;
        if !matches!(staged.history, Some(Ok(_))) {
            return Err(INVALID);
        }
        let plan = Protection {
            source: self.clone(),
            stage: staged.store,
            _dir: dir,
            before,
            after,
        };
        plan.verify_source()?;
        Ok(plan)
    }

    fn receipt(&self, profile: &Path) -> Result<(PathBuf, String)> {
        if !profile.is_absolute() || !self.encrypted() {
            return Err(UNSAFE);
        }
        let lineage = self.lineage().filter(|s| valid_id(s)).ok_or(INVALID)?;
        let id: String = Sha256::new()
            .chain_update(b"videron.local-protection.v1\0")
            .chain_update(lineage)
            .chain_update(self.identity()?.as_os_str().as_encoded_bytes())
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok((profile.join(format!(".protection-{id}.pending")), id))
    }

    pub fn protection_pending(&self, profile: &Path) -> bool {
        self.receipt(profile)
            .is_ok_and(|(path, _)| path.try_exists().unwrap_or(true))
    }

    pub fn finish_protection(&self, profile: &Path) -> Result<()> {
        if !self.protection_pending(profile) {
            return Ok(());
        }
        let _guard = SAVE.lock().map_err(|_| BAD)?;
        let _lease = Journal::new(self.path())?.try_lease()?;
        self.cleanup(profile)
    }

    fn cleanup(&self, profile: &Path) -> Result<()> {
        self.ensure_current()?;
        let (path, id) = self.receipt(profile)?;
        let _profile = Directory::root(profile)?;
        let data = atomic_file::read(&path)?;
        let key = self.key.as_ref().ok_or(INVALID)?;
        let decrypted = Envelope::parse(&data, vault::CLEANUP)?.open(key, &id)?;
        let receipt: Receipt = serde_json::from_slice(&decrypted).map_err(|_| INVALID)?;
        if Some(receipt.after.lineage.as_str()) != self.lineage()
            || receipt.before.lineage == receipt.after.lineage
        {
            return Err(INVALID);
        }
        receipt
            .after
            .verify(self.path(), Some(key.clone()), false)?;
        self.ensure_current()?;
        receipt.before.retire(self.path())?;
        if atomic_file::read(&path)? != data {
            return Err(CHANGED);
        }
        fs::remove_file(path).map_err(|_| UNSAFE)
    }

    fn save_receipt(&self, profile: &Path, receipt: &Receipt) -> Result<()> {
        let (path, id) = self.receipt(profile)?;
        let _profile = Directory::root(profile)?;
        let key = self.key.as_deref().ok_or(INVALID)?;
        let data = Zeroizing::new(serde_json::to_vec(receipt).map_err(|_| LARGE)?);
        if data.len() > legacy_history::SIZE {
            return Err(LARGE);
        }
        let sealed = key.seal(vault::CLEANUP, &id, &data)?;
        let expected = if path.try_exists().map_err(|_| UNSAFE)? {
            // Recover an interrupted adoption before the main changed. The
            // newly staged receipt includes any subsequent local edits.
            let previous = atomic_file::read(&path)?;
            Envelope::parse(&previous, vault::CLEANUP)?.open(key, &id)?;
            Some(Sha256::digest(previous).into())
        } else {
            None
        };
        atomic_file::write(&path, sealed.as_bytes(), expected)
    }
}

impl Protection {
    pub fn staged(&self) -> &Store {
        &self.stage
    }

    pub fn verify_source(&self) -> Result<()> {
        self.source.protection_source()?;
        self.stage.ensure_current()?;
        if let Some(before) = &self.before {
            before.verify(self.source.path(), None, true)?;
        }
        self.after
            .verify(self.stage.path(), self.stage.key.clone(), true)
    }

    /// The boolean indicates a successful switch with local cleanup still
    /// pending. Never send the caller back to the plaintext editor after CAS.
    pub fn commit(self, profile: &Path) -> Result<(OpenFile, bool)> {
        let _guard = SAVE.lock().map_err(|_| BAD)?;
        let _lease = Journal::new(self.source.path())?.try_lease()?;
        self.verify_source()?;
        let key = self.stage.key.clone().ok_or(INVALID)?;
        let encrypted = atomic_file::read(self.stage.path())?;
        if <[u8; 32]>::from(Sha256::digest(&encrypted)) != self.stage.digest {
            return Err(CHANGED);
        }
        let clear = Envelope::parse(&encrypted, SPACE)?.open(&key, "")?;
        let mut file = Store::project(
            self.source.path.clone(),
            &encrypted,
            &clear,
            Some(SPACE),
            Some(key.clone()),
        )?;
        if file.store.identity()? != self.source.identity()? {
            return Err(CHANGED);
        }
        self.after
            .install(self.stage.path(), self.source.path(), key)?;
        let cleanup = if let Some(before) = self.before {
            before.verify(self.source.path(), None, true)?;
            let receipt = Receipt {
                before,
                after: self.after,
            };
            file.store.save_receipt(profile, &receipt)?;
            true
        } else {
            false
        };
        #[cfg(test)]
        if tests::BEFORE_SWITCH.get() {
            return Err(CHANGED);
        }
        self.source.protection_source()?;
        if let Err(error) =
            atomic_file::write(self.source.path(), &encrypted, Some(self.source.digest))
            && file.store.ensure_current().is_err()
        {
            return Err(error);
        }
        file.store.undo.protected_from(&self.source);
        #[cfg(test)]
        if tests::AFTER_SWITCH.get() {
            return Ok((file, cleanup));
        }
        let pending = cleanup && file.store.cleanup(profile).is_err();
        Ok((file, pending))
    }
}

#[cfg(test)]
mod tests;
