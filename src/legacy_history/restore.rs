//! A server can stream records in any order. Keep a single anonymous file and
//! an index, so restoring long histories never holds the entire archive in RAM.
//! TAR records retain their original protection. VDB records (from before
//! workspace encryption) are sealed individually before reaching the file.
use super::protection::{Cursor, Inventory, MAX_RECORDS, create};
use super::*;
use crate::{history_write::Snapshot, vault::RESTORE};
use std::io::{Seek, SeekFrom, Write};

struct Entry {
    start: u64,
    len: usize,
}

pub(crate) struct Stage<'a> {
    file: File,
    size: u64,
    key: Option<Arc<Key>>,
    from_vdb: bool,
    cancelled: &'a dyn Fn() -> bool,
    lineage: String,
    objects: BTreeMap<String, Entry>,
    revisions: BTreeMap<String, Entry>,
}

impl<'a> Stage<'a> {
    pub fn new(
        target: &Path,
        lineage: &str,
        key: Option<Arc<Key>>,
        from_vdb: bool,
        cancelled: &'a dyn Fn() -> bool,
    ) -> Result<Self> {
        if !valid_id(lineage) || (from_vdb && key.is_none()) {
            return Err(INVALID);
        }
        Ok(Self {
            file: tempfile::tempfile_in(target).map_err(|_| UNSAFE)?,
            size: 0,
            key,
            from_vdb,
            cancelled,
            lineage: lineage.into(),
            objects: BTreeMap::new(),
            revisions: BTreeMap::new(),
        })
    }

    pub fn push(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        let (kind, id) = name
            .strip_suffix(".json")
            .and_then(|n| n.split_once('-'))
            .ok_or(INVALID)?;
        self.append(kind, id, bytes, false)
    }

    // Server bootstrap records may still be waiting for their first upload.
    // Always read the actual wire records when both versions are present:
    // an invalid record must not be hidden by its reconstructed counterpart.
    pub fn bootstrap(&mut self, snap: Snapshot) -> Result<String> {
        for (id, value) in snap.data {
            self.append("objects", &id, value.as_bytes(), true)?;
        }
        self.append("revisions", &snap.head, snap.revision.as_bytes(), true)?;
        Ok(snap.head)
    }

    fn append(&mut self, kind: &str, id: &str, data: &[u8], synthetic: bool) -> Result<()> {
        if (self.cancelled)() {
            return Err(CHANGED);
        }
        if !valid_id(id) {
            return Err(INVALID);
        }
        let count = self.objects.len() + self.revisions.len();
        let index = match kind {
            "objects" => &mut self.objects,
            "revisions" => &mut self.revisions,
            _ => return Err(INVALID),
        };
        if index.contains_key(id) {
            return if synthetic { Ok(()) } else { Err(INVALID) };
        }
        if count >= MAX_RECORDS || data.len() > ENVELOPE_SIZE {
            return Err(LIMIT);
        }
        let sealed;
        let bytes = match self.key.as_deref() {
            Some(key) if self.from_vdb || synthetic => {
                let scope = if self.from_vdb { RESTORE } else { SYNC };
                sealed = key.seal(scope, &format!("{}/{kind}/{id}", self.lineage), data)?;
                sealed.as_bytes()
            }
            Some(_) => {
                // Refuse malformed or cleartext TAR records before staging.
                // Authentication and ID verification happen on every read.
                Envelope::parse(data, SYNC)?;
                data
            }
            None => data,
        };
        self.file.write_all(bytes).map_err(|_| UNSAFE)?;
        index.insert(
            id.into(),
            Entry {
                start: self.size,
                len: bytes.len(),
            },
        );
        self.size += bytes.len() as u64;
        Ok(())
    }

    pub fn rewrite(
        self,
        path: &Path,
        new_lineage: &str,
        head: &str,
    ) -> Result<(String, Zeroizing<String>)> {
        let dst = create(path, new_lineage, self.key.clone())?;
        let mut objects = Records::new(&dst, new_lineage, "objects", usize::MAX)?;
        let revisions = Records::new(&dst, new_lineage, "revisions", usize::MAX)?;
        let input = |kind| Input {
            stage: &self,
            kind,
            prefix: format!("{}/{kind}/", self.lineage),
        };
        let (tip, _) = Inventory::walk_from(
            self.objects.keys(),
            self.revisions.keys(),
            input("objects"),
            input("revisions"),
            Some((&mut objects, revisions)),
            Cursor::Descendant(head),
        )?;
        drop(objects);
        let payload = dst.payload(new_lineage, &tip, &HashSet::new(), &ObjectCache::new())?;
        Ok((tip, payload))
    }
}

struct Input<'a> {
    stage: &'a Stage<'a>,
    kind: &'static str,
    prefix: String,
}

impl RecordReader for Input<'_> {
    fn record(&mut self, id: &str) -> Result<Zeroizing<String>> {
        let stage = self.stage;
        if (stage.cancelled)() {
            return Err(CHANGED);
        }
        let index = if self.kind == "objects" {
            &stage.objects
        } else {
            &stage.revisions
        };
        let entry = index.get(id).ok_or(MISSING)?;
        let mut bytes = Zeroizing::new(vec![0; entry.len]);
        let mut file = &stage.file;
        file.seek(SeekFrom::Start(entry.start))
            .map_err(|_| UNSAFE)?;
        file.read_exact(&mut bytes).map_err(|_| UNSAFE)?;
        let key = if stage.from_vdb {
            bytes = Envelope::parse(&bytes, RESTORE)?.open(
                stage.key.as_deref().ok_or(INVALID)?,
                &format!("{}{id}", self.prefix),
            )?;
            None
        } else {
            stage.key.as_deref()
        };
        let plain = decode_record(key, &self.prefix, id, std::mem::take(&mut *bytes))?;
        if plain.len() > SIZE {
            return Err(LIMIT);
        }
        Ok(plain)
    }
}
