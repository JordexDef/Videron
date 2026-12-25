//! The GNU bindings normally import the loader at process startup. Resolve
//! this single entry point on demand so the main app works without the DLL.
use super::Result;
use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library};
use std::{env, ffi::c_void, path::PathBuf};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::{HRESULT, HSTRING, Interface, PCWSTR};

pub(super) struct Loader(Library);

impl Loader {
    pub fn new() -> Result<Self> {
        let path = loader_path()?;
        // Never consult the current directory or the system DLL search path.
        Ok(Self(unsafe {
            Library::load_with_flags(path, LOAD_LIBRARY_SEARCH_SYSTEM32)?
        }))
    }

    pub fn create(
        &self,
        profile: &HSTRING,
        options: &ICoreWebView2EnvironmentOptions,
        handler: &ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
    ) -> Result<()> {
        // Microsoft's WebView2Loader.h ABI. The library stays loaded until
        // all WebView2 objects for this window have been released.
        type Create =
            unsafe extern "system" fn(PCWSTR, PCWSTR, *mut c_void, *mut c_void) -> HRESULT;
        unsafe {
            let create = self
                .0
                .get::<Create>(b"CreateCoreWebView2EnvironmentWithOptions\0")?;
            create(
                PCWSTR::null(),
                PCWSTR(profile.as_ptr()),
                options.as_raw(),
                handler.as_raw(),
            )
            .ok()?;
        }
        Ok(())
    }
}

fn loader_path() -> Result<PathBuf> {
    const FILE: &str = "WebView2Loader.dll";
    let exe = env::current_exe()?;
    let adjacent = exe.with_file_name(FILE);
    if adjacent.is_file() || env::var_os("CARGO_MANIFEST_DIR").is_none() {
        return Ok(adjacent);
    }
    // cargo run/test adds the *selected* native dependencies to PATH. Only
    // accept webview2-com-sys's own build output inside this target profile.
    let profile = exe
        .ancestors()
        .skip(1)
        .take(5)
        .find(|path| path.join("build").is_dir())
        .ok_or("missing cargo profile")?;
    let build = profile.join("build");
    let canonical = build.canonicalize()?;
    for path in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
        if path.starts_with(&build)
            && let Ok(dir) = path.canonicalize()
            && let Ok(relative) = dir.strip_prefix(&canonical)
            && let Some(dep) = relative.iter().next().and_then(|s| s.to_str())
            && (dep == "webview2-com-sys" || dep.starts_with("webview2-com-sys-"))
            && dir.join(FILE).is_file()
        {
            return Ok(dir.join(FILE));
        }
    }
    Err("WebView2Loader.dll missing".into())
}
