//! Resolve the executable before setting a project directory. Neither the
//! prompt nor the MCP credentials are arguments or inherited environment.
use super::{CONFIG, Config, FOLDER};
use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::TempDir;

const EXECUTABLE: &str = "VD_AGENT_EXECUTABLE";

pub(super) struct Launch {
    pub command: Command,
    pub directory: PathBuf,
    _scratch: Option<TempDir>,
}

impl Launch {
    pub fn prepare(config: &Config) -> Result<Self, &'static str> {
        let name = config.command.trim();
        if name.is_empty()
            || name.len() > 4096
            || name.contains(['\0', '\r', '\n'])
            || config.args.len() > 128
            || config
                .args
                .iter()
                .any(|a| a.len() > 16_384 || a.contains('\0'))
            || config.prompt.trim().is_empty()
            || config.prompt.len() > 8 << 20
            || config
                .resume
                .as_ref()
                .is_some_and(|s| s.is_empty() || s.len() > 512 || s.contains(['\0', '\r', '\n']))
        {
            return Err(CONFIG);
        }
        if config.resume.is_some() && config.cwd.is_none() {
            return Err("VD_AGENT_RESUME_FOLDER");
        }
        let exe = resolve(name).ok_or(EXECUTABLE)?;
        let mut command = program(&exe)?;
        let scratch = if let Some(dir) = &config.cwd {
            if !dir.is_absolute() || !dir.is_dir() {
                return Err(FOLDER);
            }
            None
        } else {
            Some(
                tempfile::Builder::new()
                    .prefix("videron-agent-")
                    .tempdir()
                    .map_err(|_| FOLDER)?,
            )
        };
        let directory = config
            .cwd
            .clone()
            .or_else(|| scratch.as_ref().map(|d| d.path().to_owned()))
            .ok_or(FOLDER)?;
        if !directory.is_absolute() || directory.to_str().is_none() {
            return Err(FOLDER);
        }
        command
            .args(&config.args)
            .current_dir(&directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for key in [
            "VIDERON_AGENT_CLIENT",
            "VIDERON_AGENT_KEY",
            "VIDERON_AGENT_ACCESS",
            "VIDERON_AGENT_TOKEN",
            "VIDERON_AGENT_ENDPOINT",
        ] {
            command.env_remove(key);
        }
        Ok(Self {
            command,
            directory,
            _scratch: scratch,
        })
    }
}

fn lookup(path: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    if path.extension().is_none() {
        for ext in ["exe", "com", "cmd"] {
            let candidate = path.with_extension(ext);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = path.metadata().ok()?.permissions().mode();
        if mode & 0o111 == 0 {
            return None;
        }
    }
    path.is_file().then(|| path.to_owned())
}

fn resolve(name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    if path.is_absolute() {
        return lookup(path);
    }
    if name.contains(['/', '\\']) || path.file_name() != Some(path.as_os_str()) {
        return None;
    }
    env::split_paths(&env::var_os("PATH")?)
        .filter(|d| d.is_absolute())
        .find_map(|dir| lookup(&dir.join(path)))
}

#[cfg(unix)]
fn program(path: &Path) -> Result<Command, &'static str> {
    Ok(Command::new(path))
}

#[cfg(windows)]
fn program(path: &Path) -> Result<Command, &'static str> {
    use std::{fs::File, io::Read, path::Component};
    const LAUNCHER: &str = "VD_AGENT_LAUNCHER";
    let ext = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default();
    if ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("com") {
        return Ok(Command::new(path));
    }
    if !ext.eq_ignore_ascii_case("cmd") {
        return Err(LAUNCHER);
    }
    // npm emits .cmd shims. Extract only a Node entry point. Never hand a
    // custom command or interpolated arguments to cmd.exe or PowerShell.
    let mut shim = String::new();
    File::open(path)
        .map_err(|_| super::START)?
        .take(64 << 10)
        .read_to_string(&mut shim)
        .map_err(|_| LAUNCHER)?;
    let re = regex::Regex::new(
        r#"(?im)"%_prog%"[ \t]+"%dp0%[\\/](node_modules[\\/][^"%\r\n]+)"[ \t]+%\*[ \t]*\r?$"#,
    )
    .unwrap();
    let target = re.captures(&shim).ok_or(LAUNCHER)?;
    let relative = Path::new(&target[1]);
    if !relative
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(LAUNCHER);
    }
    let dir = path.parent().ok_or(LAUNCHER)?;
    let script = dir.join(relative);
    if !script.is_file() {
        return Err(LAUNCHER);
    }
    let node = lookup(&dir.join("node.exe"))
        .or_else(|| resolve("node.exe"))
        .ok_or("VD_AGENT_NODE_MISSING")?;
    let mut command = Command::new(node);
    command.arg(script);
    Ok(command)
}
