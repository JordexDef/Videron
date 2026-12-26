//! Only a single plain revision on an existing branch can take this fast path.
//! The base must already be present on both sides, with identical stored bytes.
use super::*;
use crate::sync_server::remote::{delta::eligible, digest_matches};
use serde_json::value::RawValue;
use zeroize::Zeroizing;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revision<'a> {
    #[serde(borrow)]
    parents: &'a RawValue,
    #[serde(borrow)]
    values: &'a RawValue,
    #[serde(borrow)]
    lists: &'a RawValue,
}

// Borrow the (potentially large) lists. Only the two parent IDs are needed.
fn revision(data: &[u8]) -> Option<Revision<'_>> {
    if !eligible(data.len()) || !data.starts_with(br#"{"parents":"#) {
        return None;
    }
    let record: Revision = serde_json::from_slice(data).ok()?;
    (record.values.get().starts_with('{') && record.lists.get().starts_with('{')).then_some(record)
}

fn basis(files: &ServerFiles, index: &Manifest, id: &str) -> Option<(String, Zeroizing<Vec<u8>>)> {
    if !valid_id(id) {
        return None;
    }
    let path = format!(".videron-sync/{}/revisions/{id}.json", files.lineage());
    let digest = index.files.get(&path)?;
    // read() verifies the local logical ID. Never offer an unverified base,
    // a different ciphertext, or a stale reference missing from the index.
    let data = files.read(&path).ok()?;
    revision(&data)?;
    digest_matches(&data, digest).then_some((path, data))
}

impl Project {
    pub(super) fn send_revision(
        &self,
        remote: &Remote,
        index: &Manifest,
        files: &ServerFiles,
        path: &str,
        data: &[u8],
    ) -> Result<Option<u64>> {
        let Some(record) = revision(data) else {
            return Ok(None);
        };
        let raw = record.parents.get();
        if raw.len() > 160 {
            return Ok(None);
        }
        let Ok(parents) = serde_json::from_str::<Vec<&str>>(raw) else {
            return Ok(None);
        };
        if parents.len() > 2 || !parents.iter().all(|id| valid_id(id)) {
            return Ok(None);
        }
        self.cancel.check()?;
        let Some((name, base)) = parents.iter().find_map(|id| basis(files, index, id)) else {
            return Ok(None);
        };
        self.cancel.check()?;
        let result = remote.upload_delta(path, data, &name, &base)?;
        self.cancel.check()?;
        Ok(result)
    }

    pub(super) fn receive_updates(
        &self,
        remote: &Remote,
        index: &Manifest,
        files: &ServerFiles,
        records: &[(&String, &String)],
        objects: usize,
        head: Option<&str>,
    ) -> Result<u64> {
        let install = |path: &str, data: &[u8]| files.put(path, data).map_err(|_| Error::Corrupt);
        let (data, versions) = records.split_at(objects);
        let bytes = self.receive_records(remote, index, data, install)?;
        self.cancel.check()?;
        if index.revision_delta
            && let [(path, expected)] = versions
            && let Some((name, base)) = head.and_then(|id| basis(files, index, id))
            && name != **path
            && let Some((record, size)) = remote.download_delta(path, expected, &name, &base)?
        {
            self.cancel.check()?;
            install(path, &record)?;
            self.cancel.state.done.fetch_add(1, Ordering::Relaxed);
            return Ok(bytes + size);
        }
        Ok(bytes + self.receive_records(remote, index, versions, install)?)
    }
}
