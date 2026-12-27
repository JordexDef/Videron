//! Application inactivity and fixed note deadlines. The UI owns the timers
//! and explicitly signals trusted input, workspace changes and OS locks.
use crate::{
    atomic_file,
    legacy_history::{Directory, MISSING, checked_path},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

pub const IDLE_CHOICES: [u32; 6] = [0, 1, 5, 15, 30, 60];
pub const NOTE_CHOICES: [NoteTerm; 5] = [
    NoteTerm::Close,
    NoteTerm::Minutes(5),
    NoteTerm::Minutes(15),
    NoteTerm::Minutes(60),
    NoteTerm::Workspace,
];
pub const RETRY_AFTER: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stamp {
    mono: Instant,
    wall: SystemTime,
}

impl Stamp {
    pub fn now() -> Self {
        Self::from_clocks(Instant::now(), SystemTime::now())
    }

    pub fn from_clocks(mono: Instant, wall: SystemTime) -> Self {
        Self { mono, wall }
    }

    /// The wall clock counts sleep even on platforms whose monotonic clock
    /// pauses. A backwards wall-clock adjustment cannot subtract active time.
    pub fn elapsed_since(self, start: Self) -> Duration {
        self.mono
            .saturating_duration_since(start.mono)
            .max(self.wall.duration_since(start.wall).unwrap_or_default())
    }
}

fn minutes(n: u32) -> Duration {
    Duration::from_secs(u64::from(n) * 60)
}

#[derive(Clone, Copy, Debug)]
pub struct Idle {
    last: Stamp,
    delay: Option<Duration>,
}

impl Idle {
    pub fn new(idle_minutes: u32, now: Stamp) -> Self {
        Self {
            last: now,
            delay: (idle_minutes != 0).then(|| minutes(idle_minutes)),
        }
    }

    /// Use only after unlock or an explicit policy change. Returning focus
    /// must check the existing deadline, without extending it.
    pub fn reset(&mut self, idle_minutes: u32, now: Stamp) {
        *self = Self::new(idle_minutes, now);
    }

    pub fn remaining(&self, now: Stamp) -> Option<Duration> {
        self.delay
            .map(|limit| limit.saturating_sub(now.elapsed_since(self.last)))
    }

    pub fn expired(&self, now: Stamp) -> bool {
        self.remaining(now) == Some(Duration::ZERO)
    }

    /// True means the caller must consume this event and lock. A queued
    /// keystroke arriving before the scheduled wakeup cannot revive a session.
    #[must_use]
    pub fn touch(&mut self, now: Stamp) -> bool {
        if self.expired(now) {
            return true;
        }
        self.last = now;
        false
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteTerm {
    #[default]
    Close,
    Minutes(u32),
    Workspace,
}

impl NoteTerm {
    /// This interval is measured from authentication, independent of input.
    /// The two event-based policies have no timer.
    pub fn remaining(self, start: Stamp, now: Stamp) -> Option<Duration> {
        match self {
            Self::Minutes(n) => Some(minutes(n).saturating_sub(now.elapsed_since(start))),
            Self::Close | Self::Workspace => None,
        }
    }

    pub fn expired(self, start: Stamp, now: Stamp) -> bool {
        self.remaining(start, now) == Some(Duration::ZERO)
    }
}

/// Persist only policy choices. This file is separate from all libraries,
/// including the Go profile, and contains no identifiers or credentials.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preferences {
    pub idle_minutes: u32,
    pub note: NoteTerm,
}

type Result<T> = std::result::Result<T, &'static str>;
const READ: &str = "Не удалось прочитать настройки блокировки";
const WRITE: &str = "Не удалось сохранить настройки блокировки";
const INVALID: &str = "Неверный формат настроек блокировки";
const FILENAME: &str = "lock-preferences.json";

pub(crate) fn config_dir() -> Result<PathBuf> {
    #[cfg(windows)]
    if let Some(dir) = crate::profile::Profile::portable_dir()? {
        return Ok(dir.to_owned());
    }
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    #[cfg(windows)]
    let base = absolute("LOCALAPPDATA");
    #[cfg(target_os = "macos")]
    let base = absolute("HOME").map(|p| p.join("Library/Application Support"));
    #[cfg(not(any(windows, target_os = "macos")))]
    let base = absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|p| p.join(".config")));
    base.map(|p| p.join("Videron-Rust"))
        .ok_or("Папка настроек блокировки недоступна")
}

fn read_raw(dir: &Path) -> Result<Option<Vec<u8>>> {
    match Directory::root(dir).and_then(|d| d.bytes(FILENAME.as_ref(), 4096)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(MISSING) => Ok(None),
        Err(_) => Err(READ),
    }
}

impl Preferences {
    pub fn idle_choices(self) -> Vec<u32> {
        let mut choices = IDLE_CHOICES.to_vec();
        if let Err(index) = choices.binary_search(&self.idle_minutes) {
            choices.insert(index, self.idle_minutes)
        }
        choices
    }

    pub fn load() -> Result<Self> {
        Self::load_in(&config_dir()?)
    }

    pub fn save(&self) -> Result<()> {
        self.save_in(&config_dir()?)
    }

    pub fn load_in(dir: &Path) -> Result<Self> {
        let path = checked_path(dir).map_err(|_| READ)?;
        let Some(raw) = read_raw(&path)? else {
            return Ok(Self::default());
        };
        if raw.trim_ascii_start().first() != Some(&b'{') {
            return Err(INVALID);
        }
        let preferences: Self = serde_json::from_slice(&raw).map_err(|_| INVALID)?;
        preferences.validate()?;
        Ok(preferences)
    }

    pub fn save_in(&self, dir: &Path) -> Result<()> {
        self.validate()?;
        let path = checked_path(dir).map_err(|_| WRITE)?;
        let bytes = serde_json::to_vec(self).map_err(|_| INVALID)?;
        fs::create_dir_all(&path).map_err(|_| WRITE)?;
        let digest = read_raw(&path)
            .map_err(|_| WRITE)?
            .map(|previous| Sha256::digest(previous).into());
        atomic_file::write(&path.join(FILENAME), &bytes, digest).map_err(|_| WRITE)
    }

    fn validate(&self) -> Result<()> {
        if NOTE_CHOICES.contains(&self.note) {
            Ok(())
        } else {
            Err(INVALID)
        }
    }
}
