//! Go protectwire v2. PUT streams exclusively from an authenticated encrypted
//! graph. The public HPKE recipient is the only key material given to a server.
use super::*;
use crate::{
    storage::Store, storage::server_files::ServerFiles, sync_server::project::ProtectionPolicy,
};
use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
use std::io::{self, Read};
use ureq::http::HeaderMap;

const VERSION: &str = "2";
const MAX_BYTES: u64 = 64 << 30;
const HEADER: usize = 32 + 64 + 4;
const RECORD: usize = 1 + 64 + 8 + 32;

fn policy(headers: &HeaderMap, adopt: bool) -> Result<ProtectionPolicy, Error> {
    let raw = one(headers, "X-Videron-Backup-Count").ok_or(Error::ProtectionUnsupported)?;
    let count = raw
        .parse::<u32>()
        .ok()
        .filter(|&n| n <= i32::MAX as u32 && n.to_string() == raw)
        .ok_or(Error::ProtectionUnsupported)? as usize;
    let managed = match one(headers, "X-Videron-Backups") {
        Some("managed") => true,
        Some("none") if count == 0 => false,
        _ => return Err(Error::ProtectionUnsupported),
    };
    Ok(ProtectionPolicy {
        managed,
        count,
        adopt,
    })
}

// Must include unattached files as well as branches that are not visible
// from this client's current head. Files is a BTreeMap in wire path order.
fn snapshot(index: &Manifest) -> [u8; 32] {
    let mut hash = Sha256::new();
    for field in [
        "videron.protect.v1",
        &index.lineage,
        &index.main,
        index.project_name.as_deref().unwrap_or(""),
    ] {
        hash.update(field.as_bytes());
        hash.update([0]);
    }
    for (path, digest) in &index.files {
        hash.update(path.as_bytes());
        hash.update([0]);
        hash.update(digest.as_bytes());
        hash.update([0]);
    }
    hash.finalize().into()
}

// Byte-oriented reader rather than a second temporary archive. Each record
// is opened and authenticated just before its exact bytes enter the stream.
struct Frames<'a> {
    files: ServerFiles,
    paths: Vec<String>,
    header: [u8; RECORD],
    remaining: std::ops::Range<usize>,
    body: Zeroizing<Vec<u8>>,
    offset: usize,
    total: u64,
    ordinal: usize,
    main_hash: String,
    error: Option<Error>,
    progress: &'a dyn Fn(usize, usize) -> Result<(), Error>,
}

impl<'a> Frames<'a> {
    fn new(
        index: &Manifest,
        staged: &Store,
        progress: &'a dyn Fn(usize, usize) -> Result<(), Error>,
    ) -> Result<Self, Error> {
        if !staged.encrypted()
            || !valid_id(&index.lineage)
            || !valid_id(&index.main)
            || !index.previous_lineage.is_empty()
        {
            return Err(Error::Space);
        }
        let files = staged.server_files().map_err(|_| Error::Local)?;
        let paths = files.list().map_err(|_| Error::Local)?;
        if files.lineage() == index.lineage || paths.len() < 2 || paths.len() + 1 > MAX_RECORDS {
            return Err(Error::Corrupt);
        }
        let mut header = [0; RECORD];
        header[..32].copy_from_slice(&snapshot(index));
        header[32..96].copy_from_slice(files.lineage().as_bytes());
        header[96..HEADER].copy_from_slice(&((paths.len() + 1) as u32).to_be_bytes());
        Ok(Self {
            files,
            paths,
            header,
            remaining: 0..HEADER,
            body: Zeroizing::default(),
            offset: 0,
            total: 0,
            ordinal: 0,
            main_hash: String::new(),
            error: None,
            progress,
        })
    }

    fn advance(&mut self) -> Result<bool, Error> {
        let count = self.paths.len() + 1;
        (self.progress)(self.ordinal, count)?;
        if self.ordinal == count {
            return Ok(false);
        }
        self.body = Zeroizing::default();
        self.offset = 0;
        let (kind, id, data) = if self.ordinal == 0 {
            (
                b'm',
                self.files.lineage(),
                self.files
                    .authenticated_main()
                    .map_err(|_| Error::Corrupt)?,
            )
        } else {
            // ServerFiles::read only accepts the exact lineage, kind and a
            // 64-digit content ID that authenticates under the staged key.
            let name = &self.paths[self.ordinal - 1];
            let data = self.files.read(name).map_err(|_| Error::Corrupt)?;
            let id = name
                .rsplit('/')
                .next()
                .and_then(|s| s.strip_suffix(".json"))
                .filter(|id| valid_id(id))
                .ok_or(Error::Corrupt)?;
            let kind = if name.contains("/objects/") {
                b'o'
            } else {
                b'r'
            };
            (kind, id, data)
        };
        let size = data.len() as u64;
        if size == 0 || size > ENVELOPE_SIZE as u64 || self.total > MAX_BYTES - size {
            return Err(Error::Corrupt);
        }
        self.total += size;
        let digest = Sha256::digest(data.as_slice());
        if kind == b'm' {
            self.main_hash = digest.iter().map(|b| format!("{b:02x}")).collect();
        }
        self.header[0] = kind;
        self.header[1..65].copy_from_slice(id.as_bytes());
        self.header[65..73].copy_from_slice(&size.to_be_bytes());
        self.header[73..].copy_from_slice(&digest);
        self.remaining = 0..RECORD;
        self.body = data;
        self.ordinal += 1;
        Ok(true)
    }
}

impl Read for Frames<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.remaining.is_empty() && self.offset == self.body.len() {
            match self.advance() {
                Ok(true) => {}
                Ok(false) => return Ok(0),
                Err(e) => {
                    self.error = Some(e);
                    return Err(io::Error::other("cannot stream protected project"));
                }
            }
        }
        let first = self.remaining.len().min(out.len());
        let next = self.remaining.start + first;
        out[..first].copy_from_slice(&self.header[self.remaining.start..next]);
        self.remaining.start = next;
        let n = (self.body.len() - self.offset).min(out.len() - first);
        out[first..first + n].copy_from_slice(&self.body[self.offset..self.offset + n]);
        self.offset += n;
        Ok(first + n)
    }
}

impl Remote {
    pub(crate) fn protection_policy(&self, adopt: bool) -> Result<ProtectionPolicy, Error> {
        let reply = self
            .authorize(self.channel.client.get(format!("{}protect", self.prefix)))?
            .call()
            .map_err(|e| self.channel.failure(e))?;
        let headers = reply.headers();
        match reply.status().as_u16() {
            401 | 403 => Err(Error::Auth),
            410 => Err(wire::gone(headers, &self.project)),
            409 if one(headers, "X-Videron-Protection-Blocked") == Some("history-window") => {
                Err(Error::ProtectionWindow)
            }
            409 | 412 => Err(Error::Changed),
            429 => Err(Error::Rate),
            507 => Err(Error::Backup),
            500..=599 => Err(Error::Offline),
            204 if wire::project_matches(headers, &self.project)
                && one(headers, "X-Videron-Protection") == Some(VERSION) =>
            {
                policy(headers, adopt)
            }
            _ => Err(Error::ProtectionUnsupported),
        }
    }

    pub(crate) fn replace_plaintext(
        &self,
        previous: &Manifest,
        staged: &Store,
        expected: ProtectionPolicy,
        progress: &dyn Fn(usize, usize) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if expected.adopt || self.protection_policy(false)? != expected {
            return Err(Error::BackupPolicy);
        }
        let mut frames = Frames::new(previous, staged, progress)?;
        let mut req = self
            .authorize(self.channel.client.put(format!("{}protect", self.prefix)))?
            .content_type("application/octet-stream")
            .header("X-Videron-Lineage", previous.lineage.as_str())
            .header("X-Videron-Protection", VERSION)
            .header(
                "X-Videron-Backups",
                if expected.managed { "managed" } else { "none" },
            )
            .header("X-Videron-Backup-Count", expected.count.to_string());
        if expected.managed {
            let public = staged.backup_public_key().map_err(|_| Error::Backup)?;
            if public.len() != 1216 {
                return Err(Error::Backup);
            }
            req = req.header("X-Videron-Backup-Key", STANDARD_NO_PAD.encode(&public));
        }
        let result = req
            .config()
            .timeout_global(Some(Duration::from_secs(900)))
            .build()
            .send(ureq::SendBody::from_reader(&mut frames));
        if let Some(err) = frames.error {
            return Err(err);
        }
        let attempted = frames.ordinal == frames.paths.len() + 1
            && frames.remaining.is_empty()
            && frames.offset == frames.body.len();
        match result {
            Ok(reply) => {
                let h = reply.headers();
                match reply.status().as_u16() {
                    204 => {
                        // A missing backup receipt cannot be silently reduced
                        // to a successful project upload.
                        if attempted
                            && wire::project_matches(h, &self.project)
                            && policy(h, false) == Ok(expected)
                            && one(h, "X-Videron-Protected") == Some(frames.main_hash.as_str())
                        {
                            return Ok(());
                        }
                        return Err(Error::ProtectionPending);
                    }
                    401 | 403 => return Err(Error::Auth),
                    410 => return Err(wire::gone(h, &self.project)),
                    409 | 412 => return Err(Error::Changed),
                    429 => return Err(Error::Rate),
                    507 => return Err(Error::Backup),
                    500..=599 if attempted => {}
                    500..=599 => return Err(Error::Offline),
                    _ => return Err(Error::Protocol),
                }
            }
            Err(e) if !attempted => return Err(self.channel.failure(e)),
            Err(_) => {}
        }
        // Never repeat PUT on a lost response. Either prove that the exact
        // new bootstrap was committed or require a new explicit preflight.
        drop(frames.body);
        match self.manifest(None) {
            Ok(now)
                if now.previous_lineage == previous.lineage
                    && now.lineage == frames.files.lineage()
                    && now.main == frames.main_hash =>
            {
                Ok(())
            }
            Ok(now) if now.lineage == previous.lineage => Err(Error::Offline),
            _ => Err(Error::ProtectionPending),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backup_policy_is_single_and_canonical() {
        let mut h = HeaderMap::new();
        h.insert("X-Videron-Backups", "managed".parse().unwrap());
        for count in ["", "01", "2147483648", "+1", "-1"] {
            h.insert("X-Videron-Backup-Count", count.parse().unwrap());
            assert!(policy(&h, false).is_err());
        }
        h.insert("X-Videron-Backup-Count", "3".parse().unwrap());
        assert_eq!(
            policy(&h, false).unwrap(),
            ProtectionPolicy {
                managed: true,
                count: 3,
                adopt: false
            }
        );
        h.insert("X-Videron-Backups", "none".parse().unwrap());
        assert!(policy(&h, false).is_err());
        h.insert("X-Videron-Backup-Count", "0".parse().unwrap());
        assert!(!policy(&h, false).unwrap().managed);
        h.append("X-Videron-Backups", "none".parse().unwrap());
        assert!(policy(&h, false).is_err());
    }
}
