//! Windows updates. GitHub provides discovery and transport only. Authorization to
//! install comes from the embedded distribution key, independently of the API.
use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tempfile::TempPath;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const ARCH: &str = if cfg!(target_arch = "aarch64") {
    "arm64"
} else {
    "amd64"
};
const REPO: &str = "https://github.com/JordexDef/Videron/releases";
const CATALOG: &str = "https://api.github.com/repos/JordexDef/Videron/releases?per_page=30";
const KEY: &str = include_str!("../assets/windows/update-public.hex");
const MAX_SIZE: u64 = 160 * 1024 * 1024;
const STAGE_PREFIX: &str = "Videron-Setup-";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Network,
    Invalid,
    Storage,
    Launch,
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    size: u64,
    hash: [u8; 32],
}

impl Release {
    pub fn url(&self) -> String {
        format!("{REPO}/tag/rust-v{}", self.version)
    }
}

#[derive(Deserialize)]
struct Entry {
    tag_name: String,
    draft: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: String,
    arch: String,
    size: u64,
    sha256: String,
    signature: String,
}

fn decode<const N: usize>(s: &str) -> Result<[u8; N], Error> {
    if s.len() != N * 2 || !s.is_ascii() {
        return Err(Error::Invalid);
    }
    let mut bytes = [0; N];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| Error::Invalid)?;
    }
    Ok(bytes)
}

fn manifest_name() -> String {
    format!("Videron-Update-{ARCH}.json")
}

fn newest(entries: &[Entry], current: &Version) -> Option<Version> {
    let name = manifest_name();
    let setup = format!("Videron-Setup-{ARCH}.exe");
    entries
        .iter()
        .filter(|e| {
            !e.draft
                && e.assets.iter().any(|a| a.name == name)
                && e.assets.iter().any(|a| a.name == setup)
        })
        .filter_map(|e| Version::parse(e.tag_name.strip_prefix("rust-v")?).ok())
        .filter(|v| {
            v > current
                && v.build.is_empty()
                && (v.pre.is_empty()
                    || (!current.pre.is_empty()
                        && v.pre
                            .as_str()
                            .strip_prefix("preview.")
                            .and_then(|n| n.parse::<u32>().ok())
                            .is_some_and(|n| n > 0)))
        })
        .max()
}

fn signed_release(data: &[u8], version: &Version, key: &[u8; 32]) -> Result<Release, Error> {
    let m: Manifest = serde_json::from_slice(data).map_err(|_| Error::Invalid)?;
    if m.version != version.to_string() || m.arch != ARCH || !(1..=MAX_SIZE).contains(&m.size) {
        return Err(Error::Invalid);
    }
    let hash = decode(&m.sha256)?;
    let signature = decode::<64>(&m.signature)?;
    let payload = format!(
        "Videron/windows/1\n{}\n{}\n{}\n{}\n",
        m.version, m.arch, m.size, m.sha256
    );
    UnparsedPublicKey::new(&ED25519, key)
        .verify(payload.as_bytes(), &signature)
        .map_err(|_| Error::Invalid)?;
    Ok(Release {
        version: m.version,
        size: m.size,
        hash,
    })
}

fn fetch(url: &str, seconds: u64) -> Result<ureq::Body, Error> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(4)
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_global(Some(Duration::from_secs(seconds)))
        .user_agent("Videron-Windows-Updater")
        .build()
        .into();
    let response = agent.get(url).call().map_err(|_| Error::Network)?;
    if response.status() != 200 {
        return Err(Error::Network);
    }
    Ok(response.into_body())
}

fn asset_url(version: &str, name: &str) -> String {
    format!("{REPO}/download/rust-v{version}/{name}")
}

fn download_manifest(version: &Version) -> Result<Release, Error> {
    let uri = asset_url(&version.to_string(), &manifest_name());
    let data = fetch(&uri, 15)?
        .into_with_config()
        .limit(4096)
        .read_to_vec()
        .map_err(|_| Error::Network)?;
    signed_release(&data, version, &decode(KEY.trim())?)
}

pub fn check() -> Result<Option<Release>, Error> {
    cleanup();
    let body = fetch(CATALOG, 15)?
        .into_with_config()
        .limit(4 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| Error::Network)?;
    let entries: Vec<Entry> = serde_json::from_slice(&body).map_err(|_| Error::Invalid)?;
    let current = Version::parse(VERSION).map_err(|_| Error::Invalid)?;
    newest(&entries, &current)
        .as_ref()
        .map(download_manifest)
        .transpose()
}

fn install_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let marker = dir.join("videron-installed.txt");
    if fs::metadata(&marker).ok()?.len() > 128
        || fs::read_to_string(marker)
            .ok()?
            .trim()
            .trim_start_matches('\u{feff}')
            != VERSION
    {
        return None;
    }
    Some(dir.to_path_buf())
}

pub fn installed() -> bool {
    install_dir().is_some()
}

fn staging_dir() -> Result<PathBuf, Error> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(Error::Storage)?);
    if !base.is_absolute() {
        return Err(Error::Storage);
    }
    Ok(base.join("Videron-Updates"))
}

// The running installer owns the file until the update completes. On the next
// check only remove our own random staging files, never a user's download.
fn cleanup() {
    let Ok(dir) = staging_dir() else { return };
    let Ok(files) = fs::read_dir(dir) else { return };
    for item in files.flatten().take(128) {
        let name = item.file_name();
        let Some(id) = name
            .to_str()
            .and_then(|s| s.strip_prefix(STAGE_PREFIX))
            .and_then(|s| s.strip_suffix(".exe"))
        else {
            continue;
        };
        if id.len() == 24
            && id.bytes().all(|b| b.is_ascii_alphanumeric())
            && item.file_type().is_ok_and(|t| t.is_file())
            && item
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 3600)
        {
            let _ = fs::remove_file(item.path());
        }
    }
}

#[derive(Debug)]
pub struct Prepared {
    // Deny writes, replacement and deletion from validation until CreateProcess.
    _lock: File,
    path: TempPath,
}

fn stage(mut source: impl Read, release: &Release, dir: &Path) -> Result<Prepared, Error> {
    fs::create_dir_all(dir).map_err(|_| Error::Storage)?;
    let mut file = tempfile::Builder::new()
        .prefix(STAGE_PREFIX)
        .rand_bytes(24)
        .suffix(".exe")
        .tempfile_in(dir)
        .map_err(|_| Error::Storage)?;
    let copied = io::copy(&mut source.by_ref().take(release.size + 1), &mut file).map_err(|e| {
        if e.kind() == io::ErrorKind::StorageFull {
            Error::Storage
        } else {
            Error::Network
        }
    })?;
    if copied != release.size {
        return Err(Error::Invalid);
    }
    file.as_file().sync_all().map_err(|_| Error::Storage)?;
    let path = file.into_temp_path();
    let mut lock = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&path)
        .map_err(|_| Error::Storage)?;
    let mut hash = Sha256::new();
    if lock.metadata().map_err(|_| Error::Storage)?.len() != copied {
        return Err(Error::Invalid);
    }
    let mut buffer = [0; 65536];
    loop {
        let n = lock.read(&mut buffer).map_err(|_| Error::Storage)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    if <[u8; 32]>::from(hash.finalize()) != release.hash {
        return Err(Error::Invalid);
    }
    Ok(Prepared { _lock: lock, path })
}

fn download(release: &Release, dir: &Path) -> Result<Prepared, Error> {
    let url = asset_url(&release.version, &format!("Videron-Setup-{ARCH}.exe"));
    stage(fetch(&url, 240)?.into_reader(), release, dir)
}

pub fn prepare(release: &Release) -> Result<Prepared, Error> {
    if !installed()
        || Version::parse(&release.version).map_err(|_| Error::Invalid)?
            <= Version::parse(VERSION).map_err(|_| Error::Invalid)?
    {
        return Err(Error::Invalid);
    }
    download(release, &staging_dir()?)
}

impl Prepared {
    // Called only after the normal close path has accepted and saved all edits.
    pub fn launch(self) -> Result<(), Error> {
        let dir = install_dir().ok_or(Error::Launch)?;
        let mut destination = std::ffi::OsString::from("/DIR=");
        destination.push(&dir);
        Command::new(&self.path)
            .current_dir(dir)
            .args([
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/SP-",
                "/NOCLOSEAPPLICATIONS",
                "/NORESTARTAPPLICATIONS",
                "/RESTARTVIDERON=1",
            ])
            .arg(format!("/WAITPID={}", std::process::id()))
            .arg(destination)
            .spawn()
            .map_err(|_| Error::Launch)?;
        let _ = self.path.keep();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
