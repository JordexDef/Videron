//! ZIP clients opt in before launch. Freeze this choice for the lifetime of
//! the process so unplugging a disk cannot redirect later writes to AppData.
use super::{Profile, ROOT, Result, absolute, verify_components};
use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::OnceLock,
};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

impl Profile {
    pub fn portable_dir() -> Result<Option<&'static Path>> {
        static ROOT_DIR: OnceLock<Result<Option<PathBuf>>> = OnceLock::new();
        ROOT_DIR
            .get_or_init(|| {
                let exe = std::env::current_exe().map_err(|_| ROOT)?;
                select(exe.parent().ok_or(ROOT)?)
            })
            .as_ref()
            .map(|dir| dir.as_deref())
            .map_err(|&e| e)
    }
}

fn select(bin: &Path) -> Result<Option<PathBuf>> {
    if bin
        .join("videron-installed.txt")
        .try_exists()
        .map_err(|_| ROOT)?
    {
        return Ok(None);
    }
    match fs::symlink_metadata(bin.join("videron-portable.txt")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_file() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 => {}
        _ => return Err(ROOT),
    }
    let dir = absolute(&bin.join("Videron-Data")).map_err(|_| ROOT)?;
    verify_components(&dir, true).map_err(|_| ROOT)?;
    Ok(Some(dir))
}

pub(super) fn prepare(dir: &Path) -> Result<()> {
    verify_components(dir, true).map_err(|_| ROOT)?;
    if !dir.is_dir() {
        fs::create_dir(dir).map_err(|_| ROOT)?;
    }
    // Test actual write access, including for an existing read-only library.
    // Never open the local profile as a fallback on a failed portable launch.
    let probe = tempfile::NamedTempFile::new_in(dir).map_err(|_| ROOT)?;
    probe.close().map_err(|_| ROOT)
}
