//! Classify the invocation before opening a profile or reserving the desktop.
use std::ffi::OsString;
use videron_map::mcp::clients::PAIRED_ARG;

#[cfg(windows)]
mod instance;
pub(super) mod legacy_mcp;
#[cfg(windows)]
mod note_pipe;
#[cfg(windows)]
pub(crate) mod note_uri;
#[cfg(windows)]
pub(super) use instance::Instance;

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Options {
    pub measure: bool,
    pub desktop: bool,
    pub smoke: bool,
    #[cfg(windows)]
    pub note: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Launch {
    Client(Options),
    Mcp,
    TemporaryMcp,
}

pub(super) fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Launch, i32> {
    let mut options = Options::default();
    let mut mcp = None;
    let mut count = 0;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        count += 1;
        match arg.to_str() {
            #[cfg(windows)]
            Some("--open-note-uri") if count == 1 => {
                let arg = args.next().ok_or(2)?;
                options.note = Some(note_uri::parse(arg.to_str().ok_or(2)?).ok_or(2)?);
                return if args.next().is_none() {
                    Ok(Launch::Client(options))
                } else {
                    Err(2)
                };
            }
            Some(s) if s.starts_with("--open-note-uri") => return Err(2),
            // Never substitute device credentials for a temporary session grant.
            Some("--agent-mcp") => mcp = Some(Launch::TemporaryMcp),
            Some(PAIRED_ARG) => mcp = Some(Launch::Mcp),
            Some(s) if s.starts_with("--agent-mcp=") || s.starts_with("--agent-mcp-paired=") => {
                return Err(1);
            }
            Some("--measure") => options.measure = true,
            Some("--desktop-bench") => options.desktop = true,
            Some("--smoke") => options.smoke = true,
            // Other desktop code may use env::args. Fail before opening a
            // window if an argument cannot be represented there.
            None => return Err(2),
            _ => {}
        }
    }
    if let Some(mode) = mcp {
        return if count == 1 { Ok(mode) } else { Err(1) };
    }
    options.smoke |= options.measure || options.desktop;
    Ok(Launch::Client(options))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(args: &[&str]) -> Result<Launch, i32> {
        parse(args.iter().copied().map(OsString::from))
    }

    #[test]
    fn stdio_has_no_positional_arguments_or_gui_fallback() {
        for arg in ["--agent-mcp", PAIRED_ARG] {
            assert_eq!(
                launch(&[arg]),
                Ok(if arg == PAIRED_ARG {
                    Launch::Mcp
                } else {
                    Launch::TemporaryMcp
                })
            );
            assert_eq!(launch(&["--smoke", arg]), Err(1));
            assert_eq!(launch(&[arg, "note.json"]), Err(1));
            assert_eq!(launch(&[arg, arg]), Err(1));
            assert_eq!(launch(&[&format!("{arg}=value")]), Err(1));
        }
    }

    #[test]
    fn ordinary_launch_ignores_files_and_the_test_harness_is_independent() {
        let gui = Ok(Launch::Client(Options::default()));
        assert_eq!(launch(&[]), gui);
        assert_eq!(
            launch(&[r"\\example\share\личная библиотека.json", "--unknown"]),
            gui
        );
        for arg in ["--measure", "--desktop-bench", "--smoke"] {
            let Launch::Client(options) = launch(&[arg, "--library-check=exit"]).unwrap() else {
                panic!()
            };
            assert!(options.smoke);
            assert_eq!(options.measure, arg == "--measure");
            assert_eq!(options.desktop, arg == "--desktop-bench");
        }
    }

    #[cfg(windows)]
    #[test]
    fn malformed_utf16_fails_before_profile_access() {
        use std::os::windows::ffi::OsStringExt;
        assert_eq!(parse([OsString::from_wide(&[0xd800])]), Err(2));
    }
}
