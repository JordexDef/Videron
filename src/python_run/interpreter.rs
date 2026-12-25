use super::Control;
use std::{
    env,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const PROBE: &str = "import sys; sys.stdout.buffer.write(sys.executable.encode('utf-8')) if sys.version_info.major == 3 else sys.exit(1)";

// Only the byte count is visible in the command line. The code itself
// travels over the same pipe that input() will use. An interrupted write
// must never turn a valid prefix of an incomplete script into a program.
const BOOTSTRAP: &str = r#"import sys, types, linecache, traceback
path = '<videron>'
size = int(sys.argv[1])
raw = sys.stdin.buffer.read(size)
if len(raw) != size:
    sys.exit(1)
source = raw.decode('utf-8-sig')
del raw
linecache.cache[path] = (len(source), None, source.splitlines(True), path)
def report(kind, value, tb):
    traceback.print_exception(kind, value, tb.tb_next if tb and tb.tb_frame.f_code.co_filename == '<string>' else tb)
sys.excepthook = report
sys.argv = [path]
module = types.ModuleType('__main__')
module.__file__ = path
sys.modules['__main__'] = module
exec(compile(source, path, 'exec'), module.__dict__)
"#;

pub(super) const MISSING: &str =
    "Не найден Python 3. Установите Python 3, добавьте его в PATH и перезапустите Videron.";

pub(super) fn command(control: &Control, len: usize) -> Result<Command, &'static str> {
    let path = candidates()
        .into_iter()
        .take_while(|_| !control.stopped())
        .find_map(|p| probe(control, &p))
        .ok_or(MISSING)?;
    let dir = env::home_dir()
        .filter(|p| p.is_absolute() && p.is_dir())
        .ok_or("Недоступен домашний каталог для запуска Python")?;
    let mut cmd = Command::new(path);
    cmd.args(["-B", "-u", "-X", "utf8", "-c", BOOTSTRAP])
        .arg(len.to_string())
        .current_dir(dir)
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Ok(cmd)
}

fn candidates() -> Vec<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let mut paths = Vec::new();
    #[cfg(windows)]
    let names = ["python.exe", "py.exe", "python3.exe"];
    #[cfg(not(windows))]
    let names = ["python3", "python"];
    for name in names {
        for dir in env::split_paths(&path).filter(|p| p.is_absolute()) {
            let path = dir.join(name);
            #[cfg(windows)]
            if dir.ends_with("Microsoft/WindowsApps") && path.metadata().is_ok_and(|m| m.len() == 0)
            {
                // App Installer aliases may open the Store instead of Python.
                continue;
            }
            if path.is_file() && !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        // Finder launches do not necessarily inherit Homebrew's PATH.
        for path in ["/opt/homebrew/bin/python3", "/usr/local/bin/python3"].map(PathBuf::from) {
            if path.is_file() && !paths.contains(&path) {
                paths.push(path);
            }
        }
        paths.sort_by_key(|p| p == Path::new("/usr/bin/python3"));
    }
    paths
}

fn probe(control: &Control, path: &Path) -> Option<PathBuf> {
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    if path.file_name()?.eq_ignore_ascii_case("py.exe") {
        cmd.arg("-3");
    }
    cmd.args(["-I", "-S", "-c", PROBE])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = control.spawn(&mut cmd).ok()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    let ok = loop {
        match child.try_wait() {
            Ok(Some(exit)) => break exit.success(),
            Ok(None) if !control.stopped() && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            _ => {
                control.close_tree();
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    control.close_tree();
    if !ok || control.stopped() {
        return None;
    }
    let mut output = String::new();
    child
        .stdout?
        .take(64 * 1024)
        .read_to_string(&mut output)
        .ok()?;
    let executable = PathBuf::from(output);
    (executable.is_absolute() && executable.is_file()).then_some(executable)
}
