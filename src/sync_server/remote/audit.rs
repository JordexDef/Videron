//! A project-scoped inventory contains only record identifiers and sizes.
//! Never read note bodies, populate the sync cache or download an attachment.
use super::*;

/// A full record ID without the shared path prefix or the .json suffix.
/// The workspace itself is listed under its ordinary filename.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditFile {
    pub id: String,
    pub bytes: Option<u64>,
}

/// Logical records and their uncompressed sizes. Servers with packed
/// storage additionally report the project's on-disk footprint, excluding backups.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Audit {
    pub lineage: String,
    pub main: Option<AuditFile>,
    pub revisions: Vec<AuditFile>,
    pub objects: Vec<AuditFile>,
    pub revision_bytes: Option<u64>,
    pub object_bytes: Option<u64>,
    pub disk_files: Option<usize>,
    pub disk_bytes: Option<u64>,
    pub container_count: Option<usize>,
    pub bytes: Option<u64>,
}

impl Audit {
    pub fn count(&self) -> usize {
        self.revisions.len() + self.objects.len() + usize::from(self.main.is_some())
    }
}

// The server caps each stored file at one GiB, including encrypted envelopes.
const MAX_FILE: u64 = 1 << 30;
const AUDIT_PAGE_BYTES: usize = 512 << 10;
type Sizes = Vec<(String, u64)>;

// Preserve every map entry, including duplicate keys. Uniqueness is checked
// across the entire snapshot below before it is handed to the UI.
fn sizes<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Sizes>, D::Error> {
    struct SizeMap;
    impl<'de> Visitor<'de> for SizeMap {
        type Value = Sizes;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a bounded map of record sizes")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Sizes, A::Error> {
            let mut rows = Vec::new();
            while let Some((path, bytes)) = map.next_entry::<String, u64>()? {
                if bytes > MAX_FILE || rows.len() >= PAGE {
                    return Err(de::Error::custom("invalid record size or page length"));
                }
                rows.push((path, bytes));
            }
            Ok(rows)
        }
    }
    d.deserialize_map(SizeMap).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Chunk {
    #[serde(flatten)]
    page: Page,
    #[serde(default, deserialize_with = "sizes")]
    sizes: Option<Sizes>,
    main_size: Option<u64>,
    revision_count: Option<usize>,
    object_count: Option<usize>,
    disk_files: Option<usize>,
    disk_bytes: Option<u64>,
    container_count: Option<usize>,
}

impl Chunk {
    fn parse(raw: &[u8], measured: bool, default_project: bool) -> Result<Self, Error> {
        let c: Self = serde_json::from_slice(raw).map_err(|_| Error::Protocol)?;
        let p = &c.page;
        // Storage statistics describe the entire snapshot, once only.
        match (c.disk_files, c.disk_bytes, c.container_count) {
            (None, None, None) => {}
            (Some(files), Some(bytes), Some(containers))
                if measured
                    && p.offset == 0
                    && !p.main.is_empty()
                    && files > 0
                    && bytes > 0
                    && containers <= files => {}
            _ => return Err(Error::Protocol),
        }
        let entries = match (&c.sizes, c.main_size, c.revision_count, c.object_count) {
            (Some(rows), Some(main), Some(revisions), Some(objects))
                if measured
                    && p.files.is_empty()
                    && !p.index_cursor.is_empty()
                    && main <= MAX_FILE
                    && (!p.main.is_empty() || main == 0)
                    && revisions.checked_add(objects) == Some(p.page_total)
                    && rows.len() == PAGE.min(p.page_total.saturating_sub(p.offset)) =>
            {
                rows.len()
            }
            (None, None, None, None) if !measured => p.files.len(),
            _ => return Err(Error::Protocol),
        };
        p.validate("", default_project, entries)?;
        if (!p.window.is_empty() && (!valid_id(&p.window) || p.lineage.is_empty()))
            || p.index_cursor.chars().any(char::is_control)
        {
            return Err(Error::Protocol);
        }
        Ok(c)
    }

    fn same_snapshot(&self, other: &Self) -> bool {
        let (a, b) = (&self.page, &other.page);
        self.main_size == other.main_size
            && self.revision_count == other.revision_count
            && self.object_count == other.object_count
            && a.index_cursor == b.index_cursor
            && a.lineage == b.lineage
            && a.previous_lineage == b.previous_lineage
            && a.main == b.main
            && a.window == b.window
            && a.project_name == b.project_name
            && a.page_total == b.page_total
            && (self.main_size.is_none() || a.cursor == b.cursor)
    }

    fn drain(&mut self, out: &mut Audit) -> Result<(), Error> {
        if let Some(rows) = self.sizes.take() {
            for (path, bytes) in rows {
                out.record(&path, Some(bytes))?;
            }
        } else {
            // An older server ignored audit=1. Its ordinary index is enough
            // to display IDs. Never fetch the individual files to size them.
            for path in std::mem::take(&mut self.page.files).into_keys() {
                out.record(&path, None)?;
            }
        }
        Ok(())
    }
}

impl Audit {
    fn record(&mut self, path: &str, bytes: Option<u64>) -> Result<(), Error> {
        if record_lineage(path)? != self.lineage {
            return Err(Error::Protocol);
        }
        let id = path
            .rsplit('/')
            .next()
            .and_then(|s| s.strip_suffix(".json"))
            .ok_or(Error::Protocol)?;
        let list = if path.contains("/objects/") {
            &mut self.objects
        } else {
            &mut self.revisions
        };
        list.push(AuditFile {
            id: id.into(),
            bytes,
        });
        Ok(())
    }

    fn collect(mut fetch: impl FnMut(&str, usize) -> Result<Chunk, Error>) -> Result<Self, Error> {
        let mut first = fetch("", 0)?;
        if first.page.offset != 0 {
            return Err(Error::Protocol);
        }
        let mut out = Self {
            lineage: first.page.lineage.clone(),
            main: (!first.page.main.is_empty()).then(|| AuditFile {
                id: "Videron.space".into(),
                bytes: first.main_size,
            }),
            revisions: Vec::new(),
            objects: Vec::new(),
            disk_files: first.disk_files,
            disk_bytes: first.disk_bytes,
            container_count: first.container_count,
            revision_bytes: None,
            object_bytes: None,
            bytes: None,
        };
        first.drain(&mut out)?;
        let mut pages = 1;
        loop {
            let offset = out.objects.len() + out.revisions.len();
            if offset >= first.page.page_total {
                break;
            }
            // Limit the request count even for a malformed legacy server
            // advertising a million records but sending one at a time.
            if pages >= MAX_RECORDS.div_ceil(PAGE) {
                return Err(Error::Protocol);
            }
            let mut next = fetch(&first.page.index_cursor, offset)?;
            if !first.same_snapshot(&next) {
                return Err(Error::Changed);
            }
            if next.page.offset != offset {
                return Err(Error::Protocol);
            }
            next.drain(&mut out)?;
            pages += 1;
        }
        if first
            .revision_count
            .is_some_and(|count| count != out.revisions.len())
            || first
                .object_count
                .is_some_and(|count| count != out.objects.len())
        {
            return Err(Error::Protocol);
        }
        out.revision_bytes = finish(&mut out.revisions)?;
        out.object_bytes = finish(&mut out.objects)?;
        // Both count and size are bounded well below u64::MAX.
        out.bytes = first
            .main_size
            .or_else(|| out.main.is_none().then_some(0))
            .zip(out.revision_bytes)
            .zip(out.object_bytes)
            .map(|((main, revisions), objects)| main + revisions + objects);
        Ok(out)
    }
}

fn finish(rows: &mut [AuditFile]) -> Result<Option<u64>, Error> {
    rows.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    if rows.windows(2).any(|p| p[0].id == p[1].id) {
        return Err(Error::Protocol);
    }
    let bytes = rows.iter().map(|row| row.bytes).sum::<Option<u64>>();
    if bytes.is_some() {
        rows.sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.id.cmp(&b.id)));
    }
    Ok(bytes)
}

impl Remote {
    pub(in crate::sync_server) fn audit(&self, cancel: &EventCancel) -> Result<Audit, Error> {
        cancel.run(&self.channel.client, || {
            let read = || {
                Audit::collect(|snapshot, offset| {
                    if cancel.stopped() {
                        return Err(Error::Cancelled);
                    }
                    let reply = self.get_response(|| {
                        self.index_request(snapshot, offset).query("audit", "1")
                    })?;
                    let measured = reply.headers().contains_key("X-Videron-Audit");
                    if measured && one(reply.headers(), "X-Videron-Audit") != Some("1") {
                        return Err(Error::Protocol);
                    }
                    let limit = if measured {
                        AUDIT_PAGE_BYTES
                    } else {
                        INDEX_BYTES
                    };
                    let bytes = self.response(reply, false, limit)?;
                    Chunk::parse(&bytes, measured, self.project.is_empty())
                })
            };
            // A concurrent publication invalidates the snapshot. Start
            // again once, never mixing rows from two different generations.
            match read() {
                Err(Error::Changed) => read(),
                result => result,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn path(n: usize) -> String {
        format!(".videron-sync/{}/objects/{n:064x}.json", "a".repeat(64))
    }

    fn chunk(total: usize, offset: usize) -> Value {
        let sizes = (offset..total.min(offset + PAGE))
            .map(|n| (path(n), n as u64))
            .collect::<BTreeMap<_, _>>();
        json!({
            "lineage": "a".repeat(64), "main": "b".repeat(64), "files": {},
            "cursor": "event", "indexCursor": "index", "projectName": "Test",
            "offset": offset, "pageTotal": total, "mainSize": 10,
            "objectCount": total, "revisionCount": 0, "sizes": sizes,
        })
    }

    fn read(value: &Value, measured: bool) -> Result<Chunk, Error> {
        Chunk::parse(&serde_json::to_vec(value).unwrap(), measured, false)
    }

    #[test]
    fn groups_sizes_and_orders_largest_first_with_stable_ties() {
        let mut data = chunk(3, 0);
        data["sizes"][path(0)] = json!(9);
        data["sizes"][path(1)] = json!(9);
        data["sizes"][path(2).replace("objects", "revisions")] = json!(6);
        data["objectCount"] = json!(3);
        data["revisionCount"] = json!(1);
        data["pageTotal"] = json!(4);
        let audit = Audit::collect(|_, _| read(&data, true)).unwrap();
        assert_eq!(audit.count(), 5);
        assert_eq!(audit.bytes, Some(36));
        assert_eq!(audit.object_bytes, Some(20));
        assert_eq!(audit.revision_bytes, Some(6));
        assert_eq!(audit.objects[0].id, format!("{:064x}", 0));
        assert_eq!(audit.objects[1].id, format!("{:064x}", 1));
        assert_eq!(audit.objects[2].bytes, Some(2));
        assert_eq!(audit.revisions[0].id, format!("{:064x}", 2));
    }

    #[test]
    fn legacy_inventory_keeps_ids_without_guessing_bytes() {
        let old = json!({
            "cursor":"event", "main":"b".repeat(64), "lineage":"a".repeat(64),
            "files":{(path(1)):"c".repeat(64)}
        });
        let audit = Audit::collect(|_, _| read(&old, false)).unwrap();
        assert_eq!(audit.count(), 2);
        assert_eq!(audit.bytes, None);
        assert_eq!(audit.objects[0].bytes, None);
        assert_eq!(audit.main.unwrap().bytes, None);
        assert!(read(&old, true).is_err());
        assert!(read(&chunk(0, 0), false).is_err());
    }

    #[test]
    fn ten_thousand_records_use_five_bounded_pages_and_u64_totals() {
        let total = 10_000;
        let mut pages = 0;
        let audit = Audit::collect(|cursor, offset| {
            assert_eq!(cursor, if pages == 0 { "" } else { "index" });
            assert_eq!(offset, pages * PAGE);
            pages += 1;
            let mut data = chunk(total, offset);
            for value in data["sizes"].as_object_mut().unwrap().values_mut() {
                *value = json!(MAX_FILE);
            }
            let raw = serde_json::to_vec(&data).unwrap();
            assert!(raw.len() <= AUDIT_PAGE_BYTES);
            Chunk::parse(&raw, true, false)
        })
        .unwrap();
        assert_eq!(pages, 5);
        assert_eq!(audit.count(), total + 1);
        assert_eq!(audit.bytes, Some(MAX_FILE * total as u64 + 10));
    }

    #[test]
    fn disk_footprint_is_optional_and_independent_of_logical_totals() {
        let total = PAGE + 1;
        let mut first = chunk(total, 0);
        let last = chunk(total, PAGE);
        let collect = |start: &Value, end: &Value| {
            Audit::collect(|_, offset| read(if offset == 0 { start } else { end }, true))
        };
        let legacy = collect(&first, &last).unwrap();
        assert_eq!(
            (legacy.disk_files, legacy.disk_bytes, legacy.container_count),
            (None, None, None)
        );
        first["diskFiles"] = json!(14);
        first["diskBytes"] = json!(1792);
        assert_eq!(collect(&first, &last), Err(Error::Protocol));
        for n in [0, 3] {
            first["containerCount"] = json!(n);
            let report = collect(&first, &last).unwrap();
            assert_eq!(report.count(), total + 1);
            assert_eq!(report.bytes, legacy.bytes);
            assert_eq!(
                (report.disk_files, report.disk_bytes, report.container_count),
                (Some(14), Some(1792), Some(n))
            );
        }
        let mut bad = last.clone();
        bad["diskFiles"] = json!(14);
        bad["diskBytes"] = json!(1792);
        bad["containerCount"] = json!(3);
        assert_eq!(collect(&first, &bad), Err(Error::Protocol));
        first["containerCount"] = json!(15);
        assert_eq!(collect(&first, &last), Err(Error::Protocol));
    }

    #[test]
    fn validates_whole_snapshot_and_rejects_repeated_ids_between_pages() {
        let total = PAGE + 1;
        let first = chunk(total, 0);
        let mut second = chunk(total, PAGE);
        let collect = |last: &Value| {
            Audit::collect(|snapshot, offset| match (snapshot, offset) {
                ("", 0) => read(&first, true),
                ("index", PAGE) => read(last, true),
                _ => panic!("unexpected snapshot or offset"),
            })
        };
        let report = collect(&second).unwrap();
        assert_eq!(report.count(), total + 1);
        assert_eq!(report.objects[0].bytes, Some(PAGE as u64));
        assert_eq!(report.objects.last().unwrap().bytes, Some(0));
        second["cursor"] = json!("changed");
        assert_eq!(collect(&second), Err(Error::Changed));
        second["cursor"] = json!("event");
        second["sizes"] = json!({ (path(0)): 22 });
        assert_eq!(collect(&second), Err(Error::Protocol));
    }

    #[test]
    fn rejects_inconsistent_counts_overlarge_sizes_and_untrusted_paths() {
        let data = chunk(1, 0);
        for (field, value) in [
            ("sizes", json!({(path(0)):MAX_FILE+1})),
            (
                "sizes",
                json!({(path(0).replace("objects","../objects")):10}),
            ),
            (
                "sizes",
                json!({(path(0).replace(&"a".repeat(64), &"c".repeat(64))):10}),
            ),
            ("mainSize", json!(-1)),
            ("objectCount", json!(0)),
            ("pageTotal", json!(MAX_RECORDS + 1)),
            ("offset", json!(1)),
            ("files", json!({(path(0)):"e".repeat(64)})),
        ] {
            let mut bad = data.clone();
            bad[field] = value;
            assert_eq!(
                Audit::collect(|_, _| read(&bad, true)),
                Err(Error::Protocol)
            );
        }
        let mut mismatched = data.clone();
        mismatched["revisionCount"] = json!(1);
        mismatched["objectCount"] = json!(0);
        assert_eq!(
            Audit::collect(|_, _| read(&mismatched, true)),
            Err(Error::Protocol)
        );
        let repeated = chunk(2, 0).to_string().replace(&path(1), &path(0));
        assert_eq!(
            Audit::collect(|_, _| Chunk::parse(repeated.as_bytes(), true, false)),
            Err(Error::Protocol)
        );
    }
}
