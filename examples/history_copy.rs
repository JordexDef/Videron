//! Offline verification and non-destructive history rotation.
//! Paths are directories. Never write into a source or a registered profile.
use std::{
    env,
    io::{self, BufRead, Read},
    path::PathBuf,
    process::ExitCode,
};
use videron_map::storage::Store;
use zeroize::Zeroizing;

const USAGE: &str =
    "history_copy [--password-stdin] verify SOURCE | copy SOURCE NEW_DIRECTORY [DEPTH]";

fn run() -> Result<(), &'static str> {
    let mut args = env::args_os().skip(1).peekable();
    let password = args.next_if(|v| v == "--password-stdin").is_some();
    let command = args.next().ok_or(USAGE)?;
    let source = PathBuf::from(args.next().ok_or(USAGE)?)
        .canonicalize()
        .map_err(|_| USAGE)?;
    let dest = if command == "copy" {
        let target = PathBuf::from(args.next().ok_or(USAGE)?);
        let keep = match args.next() {
            Some(n) => n
                .to_str()
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|n| (1..=1000).contains(n))
                .ok_or(USAGE)?,
            None => Store::HISTORY_DEPTH,
        };
        Some((target, keep))
    } else if command == "verify" {
        None
    } else {
        return Err(USAGE);
    };
    if args.next().is_some() {
        return Err(USAGE);
    }
    let mut secret = Zeroizing::new(String::new());
    let pass = if password {
        use io::IsTerminal;
        if io::stdin().is_terminal() {
            return Err("Supply the workspace password via a pipe, never through an argument");
        }
        let bytes = io::stdin()
            .lock()
            .take(16385)
            .read_line(&mut secret)
            .map_err(|_| USAGE)?;
        if bytes == 0 || bytes > 16384 {
            return Err(USAGE);
        }
        Some(secret.trim_end_matches(['\r', '\n']))
    } else {
        None
    };
    let input = Store::open(&source.join("Videron.space"), pass)?;
    let count = input.store.verify_history()?;
    println!("Verified {count} source versions");
    if let Some((target, keep)) = dest {
        // Exclusive creation avoids replacing any prior export. Keep the
        // directory on failure in case another writer added something.
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        let parent = target.parent().ok_or(USAGE)?;
        let parent = if parent.as_os_str().is_empty() {
            std::path::Path::new(".")
        } else {
            parent
        };
        let parent = parent.canonicalize().map_err(|_| USAGE)?;
        if parent.starts_with(&source) {
            return Err("Choose a destination outside the workspace");
        }
        let dest = parent.join(target.file_name().ok_or(USAGE)?);
        builder
            .create(&dest)
            .map_err(|_| "Cannot create a new destination directory")?;
        let path = dest.join("Videron.space");
        let copy = input.store.compact_history_copy(&path, keep)?;
        let reopened = Store::open(&path, pass)?;
        let retained = reopened.store.verify_history()?;
        if retained == 0
            || retained > keep
            || copy.store.server_version() != reopened.store.server_version()
            || input.store.current_space().notes != reopened.store.current_space().notes
        {
            return Err("Copy did not pass the reopen check");
        }
        println!(
            "Reopened and verified {retained} versions, {} notes",
            reopened.store.current_space().notes
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
