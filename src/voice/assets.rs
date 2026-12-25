//! Local speech packages. Planning is read-only. Installation can only request
//! the specific missing components quoted in that plan. No note or audio data
//! is used in requests. Run both operations on a worker, never the UI thread.
mod manifest;
mod package;
#[cfg(test)]
mod tests;

use super::{Language, Mode};
use crate::legacy_history::Directory;
use manifest::*;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, &'static str>;
const UNSUPPORTED: &str = "Голосовой ввод недоступен для этой платформы.";
#[cfg(unix)]
const NEED_CLI: &str =
    "В этой сборке нет Whisper. Для русского или английского выберите «В реальном времени».";
const CACHE: &str = "Не удалось открыть папку моделей. Проверьте права доступа и свободное место.";
const CHANGED: &str = "Состав моделей изменился. Повторите проверку перед загрузкой.";
const NETWORK: &str = "Не удалось загрузить модель. Проверьте подключение и повторите попытку.";
const INVALID: &str = "Файлы распознавания не прошли проверку. Повторите загрузку.";
const CANCELLED: &str = "Загрузка отменена.";

#[derive(Clone, Copy, Debug)]
struct Pin(u64, &'static str);

/// A direct model file (entries empty), or a pinned archive and an exact
/// allow-list of the native files to publish. Paths are compile-time literals.
#[derive(Clone, Copy, Debug)]
struct Package {
    path: &'static str,
    url: &'static str,
    pin: Pin,
    prefix: &'static str,
    entries: &'static [(&'static str, Pin)],
}

#[derive(Clone, Debug)]
pub struct Plan {
    /// Bytes still needed for the selected language and mode.
    pub bytes: u64,
    /// Whether this plan includes a streaming recognizer.
    pub preview: bool,
    root: PathBuf,
    items: Vec<(Package, bool)>,
    vosk: Option<(PathBuf, PathBuf)>,
    whisper: Option<(PathBuf, PathBuf, PathBuf)>,
}

#[derive(Default)]
struct Lease {
    folders: Vec<Directory>,
    files: Vec<File>,
}

/// Retain this value while using an engine. On Windows the open handles
/// block writes and renames of verified inputs until the last clone drops.
#[derive(Clone)]
pub struct Engines {
    pub(super) vosk: Option<(PathBuf, PathBuf)>,
    pub(super) whisper: Option<(PathBuf, PathBuf, PathBuf)>,
    _lease: Arc<Lease>,
}

impl Lease {
    fn merge(&mut self, verified: Self) {
        self.files.extend(verified.files);
        self.folders.extend(verified.folders);
    }
}

impl Plan {
    fn into_engines(self, lease: Lease) -> Engines {
        Engines {
            vosk: self.vosk,
            whisper: self.whisper,
            _lease: Arc::new(lease),
        }
    }
}

pub enum Prepared {
    Ready(Engines),
    Download(Plan),
}

fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCELLED)
    } else {
        Ok(())
    }
}

fn runtime() -> Result<(Package, &'static str)> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok((WINDOWS, "libvosk.dll")),
        ("linux", "x86_64") => Ok((LINUXAMD, "libvosk.so")),
        ("linux", "aarch64") => Ok((LINUXARM, "libvosk.so")),
        ("macos", "x86_64" | "aarch64") => Ok((MAC, "libvosk.dyld")),
        _ => Err(UNSUPPORTED),
    }
}

// As in the Go release, macOS and Linux ship a helper with the application.
// Never run a similarly named program from the environment or workspace.
#[cfg(unix)]
fn bundled_cli() -> Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let exe = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|_| NEED_CLI)?;
    let dir = exe.parent().ok_or(NEED_CLI)?;
    let sibling = if cfg!(target_os = "macos") {
        dir.parent().ok_or(NEED_CLI)?.join("Helpers")
    } else {
        dir.join("videron-voice")
    };
    let _folder = Directory::root(&sibling).map_err(|_| NEED_CLI)?;
    let path = sibling.join("whisper-cli");
    let info = path.symlink_metadata().map_err(|_| NEED_CLI)?;
    if !info.is_file() || info.permissions().mode() & 0o111 == 0 {
        return Err(NEED_CLI);
    }
    Ok(path)
}

#[cfg(test)]
pub fn plan(root: &Path, language: Language, mode: Mode, with_preview: bool) -> Result<Plan> {
    scan(root, language, mode, with_preview, &AtomicBool::new(false)).map(|(plan, _)| plan)
}

/// Reuse the verified handles directly on the common offline path. Release
/// all handles before asking the user whether to download missing assets.
pub fn prepare(
    root: &Path,
    language: Language,
    mode: Mode,
    with_preview: bool,
    cancel: &AtomicBool,
) -> Result<Prepared> {
    let (plan, lease) = scan(root, language, mode, with_preview, cancel)?;
    if plan.bytes == 0 {
        Ok(Prepared::Ready(plan.into_engines(lease)))
    } else {
        Ok(Prepared::Download(plan))
    }
}

fn scan(
    root: &Path,
    language: Language,
    mode: Mode,
    with_preview: bool,
    cancel: &AtomicBool,
) -> Result<(Plan, Lease)> {
    check(cancel)?;
    let (library, name) = runtime()?;
    if !root.is_absolute() {
        return Err(CACHE);
    }
    let live = mode == Mode::Live && language != Language::Auto;
    let preview = live || (with_preview && language != Language::Auto);
    let mut list = Vec::new();
    let vosk = if preview {
        let model = match language {
            Language::Ru => RUSSIAN,
            Language::En => ENGLISH,
            Language::Auto => return Err(UNSUPPORTED),
        };
        list.extend([library, model]);
        Some((root.join(library.path).join(name), root.join(model.path)))
    } else {
        None
    };
    let whisper = if live {
        None
    } else {
        #[cfg(windows)]
        let cli = {
            list.push(CLI);
            root.join(CLI.path).join("whisper-cli.exe")
        };
        #[cfg(unix)]
        let cli = bundled_cli()?;
        list.push(VAD);
        // Hybrid mode uses Vosk for every draft. The compact model is
        // needed only for Whisper drafts or as the primary fast model.
        if !preview || mode != Mode::Accurate {
            list.push(BASE);
        }
        let model = if mode == Mode::Accurate {
            list.push(SMALL);
            SMALL
        } else {
            BASE
        };
        Some((cli, root.join(model.path), root.join(VAD.path)))
    };
    let mut plan = Plan {
        bytes: 0,
        preview,
        root: root.to_path_buf(),
        items: Vec::new(),
        vosk,
        whisper,
    };
    let mut lease = Lease::default();
    for pack in list {
        check(cancel)?;
        match pack.verify(root, cancel) {
            Ok(valid) => {
                lease.merge(valid);
                plan.items.push((pack, false));
            }
            Err(CANCELLED) => return Err(CANCELLED),
            Err(_) => {
                plan.bytes += pack.pin.0;
                plan.items.push((pack, true));
            }
        }
    }
    check(cancel)?;
    Ok((plan, lease))
}

pub(super) fn install(
    plan: Plan,
    cancel: &AtomicBool,
    mut approve_alternate: impl FnMut(u64) -> Result<()>,
    mut progress: impl FnMut(u64, u64),
) -> Result<Engines> {
    check(cancel)?;
    let mut lease = Lease::default();
    let mut budget = plan.bytes;
    let mut total = 0;
    let mut last = Instant::now();
    for &(pack, quoted) in &plan.items {
        check(cancel)?;
        let mut size = pack.pin.0;
        let verified = match pack.verify(&plan.root, cancel) {
            Ok(valid) => valid,
            Err(CANCELLED) => return Err(CANCELLED),
            // No silent expansion of the approved download if an existing
            // model disappears between the status check and the button click.
            Err(_) if !quoted || plan.bytes == 0 => return Err(CHANGED),
            Err(_) => {
                let primary = pack.install(&plan.root, cancel, |written| {
                    if written == size || last.elapsed() >= Duration::from_millis(80) {
                        progress(total + written, budget);
                        last = Instant::now();
                    }
                });
                if let Err(error) = primary {
                    check(cancel)?;
                    let (base, bytes) = pack.alternate(error).ok_or(error)?;
                    // A different host and uncompressed files require a new
                    // quote. Previously verified packages are already on disk.
                    budget = budget - total - size + bytes;
                    approve_alternate(budget)?;
                    check(cancel)?;
                    total = 0;
                    size = bytes;
                    let agent = http_client();
                    pack.install_files(&plan.root, cancel, |name, pin, out, offset| {
                        fetch(&agent, &format!("{base}/{name}"), pin, out, cancel, |n| {
                            let written = offset + n;
                            if written == size || last.elapsed() >= Duration::from_millis(80) {
                                progress(written, budget);
                                last = Instant::now();
                            }
                        })
                    })?;
                }
                pack.verify(&plan.root, cancel)?
            }
        };
        if quoted {
            total += size;
        }
        lease.merge(verified);
    }
    check(cancel)?;
    Ok(plan.into_engines(lease))
}

fn http_client() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(8)
        .timeout_global(Some(Duration::from_secs(900)))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(20)))
        .build();
    ureq::Agent::new_with_config(config)
}

fn fetch(
    agent: &ureq::Agent,
    url: &str,
    pin: Pin,
    out: &mut File,
    cancel: &AtomicBool,
    progress: impl FnMut(u64),
) -> Result<()> {
    check(cancel)?;
    let mut response = agent
        .get(url)
        .header("Accept-Encoding", "identity")
        .call()
        .map_err(|_| NETWORK)?;
    if response.status() != 200 {
        return Err(NETWORK);
    }
    if let Some(size) = response.headers().get("Content-Length")
        && size.to_str().ok().and_then(|v| v.parse::<u64>().ok()) != Some(pin.0)
    {
        return Err(INVALID);
    }
    pin.copy(
        response.body_mut().as_reader(),
        &mut *out,
        cancel,
        progress,
        NETWORK,
    )?;
    out.sync_all().map_err(|_| CACHE)
}
