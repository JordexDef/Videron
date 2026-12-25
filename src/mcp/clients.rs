//! Device-local MCP registrations. This file authorizes discovery only.
//! Neither a workspace nor an active share is stored in the registry.
use crate::{
    atomic_file,
    legacy_history::{Directory, MISSING, checked_path},
    recovery_file::Journal,
};
use base64::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path, PathBuf},
};
use zeroize::{Zeroize, Zeroizing};

#[cfg(windows)]
mod dpapi;
#[cfg(test)]
mod tests;

pub const PAIRED_ARG: &str = "--agent-mcp-paired";
pub const CLIENT_ENV: &str = "VIDERON_AGENT_CLIENT";
pub const KEY_ENV: &str = "VIDERON_AGENT_KEY";

type Result<T> = std::result::Result<T, &'static str>;
const NAME: &str = "Введите имя агента длиной от 1 до 64 символов.";
const DUPLICATE: &str = "Агент с таким именем уже добавлен.";
const FULL: &str = "Можно добавить до 64 агентов. Сначала забудьте одного из сохранённых агентов.";
const UNKNOWN: &str = "Агент больше не сохранён на этом компьютере.";
const STORE: &str = "Не удалось открыть или сохранить настройки агентов на этом компьютере.";
const FILE: &str = "clients.key";
const MAX_CLIENTS: usize = 64;
const LIMIT: usize = 64 * 1024;

/// The sole representation used in settings, pickers and activity indicators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    id: String,
    name: String,
    key: String,
}

impl Drop for Pair {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

impl Pair {
    fn public(&self) -> Client {
        Client {
            id: self.id.clone(),
            name: self.name.clone(),
        }
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name == name.trim()
        && name.chars().count() <= 64
        && !name.chars().any(char::is_control)
}

pub(super) fn token<const N: usize>() -> Result<String> {
    let mut random = Zeroizing::new([0u8; N]);
    getrandom::fill(&mut random[..]).map_err(|_| STORE)?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(&random[..]))
}

fn valid_token(s: &str, size: usize) -> bool {
    s.len() == size
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

#[cfg(unix)]
fn private(info: &fs::Metadata) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    if info.uid() != rustix::process::geteuid().as_raw() || info.mode() & 0o077 != 0 {
        return Err(STORE);
    }
    Ok(())
}

struct Registry {
    path: PathBuf,
    // Pin both directories during read, validation and publication.
    _profile: Directory,
    _root: Directory,
    digest: Option<[u8; 32]>,
    entries: Vec<Pair>,
}

// The ACP helper needs the same private profile directory as a paired
// client, but never opens the file containing persistent credentials.
pub(super) fn directories(dir: &Path) -> Result<(Directory, Directory, PathBuf)> {
    if !dir.is_absolute() || dir.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(STORE);
    }
    let dir = checked_path(dir).map_err(|_| STORE)?;
    let profile = Directory::root(dir.parent().ok_or(STORE)?).map_err(|_| STORE)?;
    #[cfg(not(unix))]
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    if let Err(e) = builder.create(&dir)
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(STORE);
    }
    let root = Directory::root(&dir).map_err(|_| STORE)?;
    #[cfg(unix)]
    private(&root.handle.metadata().map_err(|_| STORE)?)?;
    Ok((profile, root, dir))
}

impl Registry {
    fn open(dir: &Path) -> Result<Self> {
        let (profile, root, dir) = directories(dir)?;
        let path = dir.join(FILE);
        #[cfg(unix)]
        {
            match fs::symlink_metadata(&path) {
                Ok(meta) => private(&meta)?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(_) => return Err(STORE),
            }
        }
        let (digest, entries) = match root.bytes(FILE.as_ref(), LIMIT) {
            Err(MISSING) => (None, Vec::new()),
            Err(_) => return Err(STORE),
            Ok(bytes) => {
                let data = Zeroizing::new(bytes);
                let digest = Sha256::digest(&data[..]).into();
                #[cfg(windows)]
                let data = dpapi::unprotect(&data)?;
                let entries: Vec<Pair> = serde_json::from_slice(&data).map_err(|_| STORE)?;
                if entries.len() > MAX_CLIENTS {
                    return Err(STORE);
                }
                for (i, pair) in entries.iter().enumerate() {
                    if !valid_name(&pair.name)
                        || !valid_token(&pair.id, 24)
                        || !valid_token(&pair.key, 43)
                        || entries[..i]
                            .iter()
                            .any(|other| other.id == pair.id || other.key == pair.key)
                    {
                        return Err(STORE);
                    }
                }
                (Some(digest), entries)
            }
        };
        Ok(Self {
            path,
            _root: root,
            _profile: profile,
            digest,
            entries,
        })
    }

    fn save(&self) -> Result<()> {
        // The atomic create is exclusive on first use. Further writes also
        // take a process lease so a stale writer cannot undo another removal.
        let _lease = if self.digest.is_some() {
            Some(
                Journal::new(&self.path)
                    .and_then(|j| j.try_lease())
                    .map_err(|_| STORE)?,
            )
        } else {
            None
        };
        let raw = Zeroizing::new(serde_json::to_vec(&self.entries).map_err(|_| STORE)?);
        #[cfg(windows)]
        let raw = dpapi::protect(&raw)?;
        atomic_file::write_limited(&self.path, &raw, self.digest, LIMIT).map_err(|_| STORE)
    }

    fn index(&self, id: &str) -> Result<usize> {
        self.entries.iter().position(|p| p.id == id).ok_or(UNKNOWN)
    }
}

pub fn list(dir: &Path) -> Result<Vec<Client>> {
    Ok(Registry::open(dir)?
        .entries
        .iter()
        .map(Pair::public)
        .collect())
}

pub fn register(dir: &Path, name: &str) -> Result<Client> {
    let name = name.trim();
    if !valid_name(name) {
        return Err(NAME);
    }
    let mut registry = Registry::open(dir)?;
    // Unicode simple case folding, matching EqualFold in the Go client.
    let same = regex::RegexBuilder::new(&format!(r"\A{}\z", regex::escape(name)))
        .case_insensitive(true)
        .build()
        .map_err(|_| NAME)?;
    if registry
        .entries
        .iter()
        .any(|other| same.is_match(&other.name))
    {
        return Err(DUPLICATE);
    }
    if registry.entries.len() >= MAX_CLIENTS {
        return Err(FULL);
    }
    let pair = Pair {
        id: token::<18>()?,
        key: token::<32>()?,
        name: name.into(),
    };
    let result = pair.public();
    registry.entries.push(pair);
    registry.save()?;
    Ok(result)
}

pub fn forget(dir: &Path, id: &str) -> Result<()> {
    let mut registry = Registry::open(dir)?;
    let i = registry.index(id)?;
    registry.entries.remove(i);
    registry.save()
}

pub(super) fn key(dir: &Path, id: &str) -> Result<Zeroizing<String>> {
    let mut registry = Registry::open(dir)?;
    let i = registry.index(id)?;
    Ok(Zeroizing::new(std::mem::take(&mut registry.entries[i].key)))
}

/// Resolve the executable each time, so moving an installation only requires
/// copying its configuration again. Never include a note, grant or file path
/// other than the executable. The API intentionally returns the config alone.
pub fn config(dir: &Path, id: &str) -> Result<String> {
    #[derive(Serialize)]
    struct Command<'a> {
        command: PathBuf,
        args: [&'static str; 1],
        env: BTreeMap<&'static str, &'a str>,
    }
    let secret = key(dir, id)?;
    let command = Command {
        command: std::env::current_exe().map_err(|_| STORE)?,
        args: [PAIRED_ARG],
        env: BTreeMap::from([(CLIENT_ENV, id), (KEY_ENV, secret.as_str())]),
    };
    let config = BTreeMap::from([("mcpServers", BTreeMap::from([("videron", command)]))]);
    serde_json::to_string_pretty(&config).map_err(|_| STORE)
}
