//! Go's paired discovery format. The locator contains a public certificate
//! fingerprint, never the client key, HTTP credential or contents of a note.
use super::{Result, UNAVAILABLE, UNPAIRED};
use crate::{
    atomic_file,
    legacy_history::{Directory, MISSING, checked_path},
};
use hmac::{Hmac, KeyInit as _, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const PATH: &str = "active.json";
const MAX: usize = 4096;
const BUSY: &str = "В другом окне уже открыт доступ для агента";

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Route {
    client: String,
    grant: String,
    endpoint: String,
    pub pin: String,
    signature: String,
}

pub(super) fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        result.push(HEX[(byte >> 4) as usize] as char);
        result.push(HEX[(byte & 15) as usize] as char);
    }
    result
}
fn mac(key: &str, fields: &[&str]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("HMAC key length");
    // All generated fields are ASCII identifiers and a canonical IP URL.
    mac.update(&serde_json::to_vec(fields).expect("list of strings"));
    hex(&mac.finalize().into_bytes())
}

impl Route {
    pub fn new(client: &str, key: &str, addr: SocketAddr, pin: String) -> Result<Self> {
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce).map_err(|_| UNAVAILABLE)?;
        let mut r = Self {
            client: client.into(),
            grant: hex(&nonce),
            endpoint: format!("https://{addr}/mcp"),
            pin,
            signature: String::new(),
        };
        r.signature = r.sign(key);
        Ok(r)
    }
    fn sign(&self, key: &str) -> String {
        mac(
            key,
            &[
                "Videron MCP discovery 1",
                &self.client,
                &self.grant,
                &self.endpoint,
                &self.pin,
            ],
        )
    }
    pub fn bearer(&self, key: &str) -> Zeroizing<String> {
        Zeroizing::new(mac(
            key,
            &["Videron MCP request 1", &self.client, &self.grant],
        ))
    }
    pub fn resolve(dir: &Path, client: &str, key: &str) -> Result<(Self, SocketAddr)> {
        let dir = checked_path(dir).map_err(|_| UNPAIRED)?;
        let root = Directory::root(&dir).map_err(|_| UNPAIRED)?;
        #[cfg(not(windows))]
        let file = root.bytes(PATH.as_ref(), MAX).map_err(|_| UNPAIRED)?;
        #[cfg(windows)]
        let file = read_shared(&root)?;
        let r: Self = serde_json::from_slice(&file).map_err(|_| UNPAIRED)?;
        if r.client != client
            || r.grant.is_empty()
            || r.pin.len() != 64
            || !r.pin.bytes().all(|c| c.is_ascii_hexdigit())
            || !bool::from(r.signature.as_bytes().ct_eq(r.sign(key).as_bytes()))
        {
            return Err(UNPAIRED);
        }
        let port = r
            .endpoint
            .strip_prefix("https://127.0.0.1:")
            .and_then(|s| s.strip_suffix("/mcp"))
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|p| *p > 0)
            .ok_or(UNPAIRED)?;
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        if r.endpoint != format!("https://{addr}/mcp") {
            return Err(UNPAIRED);
        }
        Ok((r, addr))
    }
}

// Directory::bytes deliberately denies deletion on Windows. The short-lived
// locator must instead remain removable during a simultaneous stdio read.
#[cfg(windows)]
fn read_shared(root: &Directory) -> Result<Vec<u8>> {
    use std::{
        io::Read,
        os::windows::fs::{MetadataExt, OpenOptionsExt},
    };
    let file = File::options()
        .read(true)
        .share_mode(7) // FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE
        .custom_flags(0x0020_0000) // FILE_FLAG_OPEN_REPARSE_POINT
        .open(root.path.join(PATH))
        .map_err(|_| UNPAIRED)?;
    let meta = file.metadata().map_err(|_| UNPAIRED)?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() > MAX as u64 {
        return Err(UNPAIRED);
    }
    let mut bytes = Vec::new();
    file.take(MAX as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| UNPAIRED)?;
    if bytes.len() > MAX {
        return Err(UNPAIRED);
    }
    Ok(bytes)
}

// One desktop may publish a grant per device profile. Keep the empty lock
// file stable across processes. The OS releases its lock even after a crash.
pub(super) struct Published {
    root: Directory,
    path: PathBuf,
    bytes: Vec<u8>,
    _lock: File,
}
impl Published {
    pub fn publish(dir: &Path, r: &Route) -> Result<Self> {
        let dir = checked_path(dir).map_err(|_| UNAVAILABLE)?;
        let root = Directory::root(&dir).map_err(|_| UNAVAILABLE)?;
        let mut opts = File::options();
        opts.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            opts.share_mode(3).custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
        }
        #[cfg(unix)]
        {
            use rustix::fs::OFlags;
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600)
                .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
        }
        let lock = opts.open(dir.join("grant.lock")).map_err(|_| UNAVAILABLE)?;
        let meta = lock.metadata().map_err(|_| UNAVAILABLE)?;
        if !meta.is_file() || meta.len() != 0 {
            return Err(UNAVAILABLE);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err(UNAVAILABLE);
            }
        }
        lock.try_lock().map_err(|_| BUSY)?;
        let prior = match root.bytes(PATH.as_ref(), MAX) {
            Ok(raw) => Some(Sha256::digest(raw).into()),
            Err(MISSING) => None,
            Err(_) => return Err(UNAVAILABLE),
        };
        let path = dir.join(PATH);
        let bytes = serde_json::to_vec(r).map_err(|_| UNAVAILABLE)?;
        atomic_file::write_limited(&path, &bytes, prior, MAX).map_err(|_| UNAVAILABLE)?;
        Ok(Self {
            root,
            path,
            bytes,
            _lock: lock,
        })
    }
}
impl Drop for Published {
    fn drop(&mut self) {
        if self
            .root
            .bytes(PATH.as_ref(), MAX)
            .is_ok_and(|bytes| bytes == self.bytes)
        {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
