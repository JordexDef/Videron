fn main() {
    println!("cargo:rustc-check-cfg=cfg(videron_touch_id)");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_FEATURE_SERVER").is_some() {
        opaque_client();
    }
    #[cfg(windows)]
    if std::env::var_os("CARGO_FEATURE_DESKTOP").is_some()
        && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
    {
        let resources = std::path::Path::new("assets/windows");
        let rc = resources.join("videron.rc");
        println!("cargo:rerun-if-changed={}", rc.display());
        println!(
            "cargo:rerun-if-changed={}",
            resources.join("videron.ico").display()
        );
        embed_resource::compile_for(
            rc,
            ["videron-map"],
            embed_resource::ParamsIncludeDirs([resources]),
        )
        .manifest_required()
        .expect("cannot embed the Videron application icon");
    }
    let source = match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => "src/device/native/macos.c",
        Ok("linux") => "src/device/native/linux.c",
        _ => return,
    };
    println!("cargo:rerun-if-changed={source}");
    cc::Build::new()
        .file(source)
        .compile("videron_native_credential");
    if std::env::var_os("CARGO_FEATURE_DESKTOP").is_some() {
        extension_host(source.ends_with("macos.c"));
    }
    if source.ends_with("macos.c") {
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
        println!("cargo:rustc-link-lib=framework=Security");
        touch_id();
        if std::env::var_os("CARGO_FEATURE_DESKTOP").is_some() {
            microphone_access();
            println!("cargo:rerun-if-changed=src/display/macos.m");
            cc::Build::new()
                .file("src/display/macos.m")
                .flag("-fobjc-arc")
                .compile("videron_display");
            println!("cargo:rerun-if-changed=src/native_clipboard/macos.m");
            cc::Build::new()
                .file("src/native_clipboard/macos.m")
                .flag("-fobjc-arc")
                .compile("videron_pasteboard");
            println!("cargo:rerun-if-changed=src/pen_input/macos.m");
            cc::Build::new()
                .file("src/pen_input/macos.m")
                .flag("-fobjc-arc")
                .flag("-fblocks")
                .compile("videron_contacts");
        }
    } else {
        println!("cargo:rustc-link-lib=dl");
    }
}

fn extension_host(apple: bool) {
    let source = if apple {
        "src/extensions/native/macos.m"
    } else {
        "src/extensions/native/linux.c"
    };
    println!("cargo:rerun-if-changed={source}");
    println!("cargo:rerun-if-changed=src/extensions/native/host.h");
    let mut build = cc::Build::new();
    if apple {
        build.flag("-fobjc-arc").flag("-fblocks");
        println!("cargo:rustc-link-lib=framework=WebKit");
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
    build.file(source).compile("videron_extension_host");
}

// Compile the original Secure Enclave adapter into the application. No helper
// executable, runtime compilation or adjacent executable search is involved.
fn touch_id() {
    use std::{path::PathBuf, process::Command};
    const SOURCE: &str = "src/device/native/touch_id.swift";
    println!("cargo:rerun-if-changed={SOURCE}");
    for name in ["DEVELOPER_DIR", "SDKROOT", "MACOSX_DEPLOYMENT_TARGET"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        _ => return,
    };
    let locate = |args: &[&str]| {
        let out = Command::new("xcrun")
            .args(["--sdk", "macosx"])
            .args(args)
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
    };
    let (Some(sdk), Some(compiler)) = (locate(&["--show-sdk-path"]), locate(&["--find", "swiftc"]))
    else {
        println!("cargo:warning=Apple Swift toolchain unavailable. Touch ID disabled.");
        return;
    };
    let deployment = std::env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "11.0".into());
    let object = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("touch_id.o");
    let status = Command::new(&compiler)
        .args([
            "-parse-as-library",
            "-emit-object",
            "-O",
            "-module-name",
            "VideronTouchID",
            "-sdk",
        ])
        .arg(&sdk)
        .arg("-target")
        .arg(format!("{arch}-apple-macos{deployment}"))
        .arg(SOURCE)
        .arg("-o")
        .arg(&object)
        .status()
        .expect("run Apple Swift compiler");
    assert!(status.success(), "compile Touch ID adapter");
    cc::Build::new().object(object).compile("videron_touch_id");
    // swiftc emits Mach-O linker directives for Swift and system frameworks.
    // Supply both SDK stubs and the active toolchain's compatibility libraries.
    for path in [
        sdk.join("usr/lib/swift"),
        compiler.parent().unwrap().join("../lib/swift/macosx"),
    ] {
        println!("cargo:rustc-link-search=native={}", path.display());
    }
    for framework in ["LocalAuthentication", "Foundation", "CryptoKit"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
    println!("cargo:rustc-link-lib=dylib=swiftCore");
    // Rust invokes the system linker, not the Swift driver. SDK stubs above
    // are link-time inputs. Resolve @rpath Swift libraries from macOS itself.
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rustc-cfg=videron_touch_id");
}

fn microphone_access() {
    println!("cargo:rerun-if-changed=src/voice/access.m");
    cc::Build::new()
        .file("src/voice/access.m")
        .flag("-fobjc-arc")
        .flag("-fblocks")
        .compile("videron_microphone");
    println!("cargo:rustc-link-lib=framework=Foundation");
    println!("cargo:rustc-link-lib=framework=AVFoundation");

    // cargo run starts a standalone Mach-O. Packaged apps must also include
    // the same purpose string in their bundle's Contents/Info.plist.
    let plist = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("Info.plist");
    std::fs::write(
        &plist,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Videron</string>
    <key>CFBundleIdentifier</key><string>app.videron.map</string>
    <key>NSMicrophoneUsageDescription</key>
    <string>Videron uses the microphone when you start a microphone test or dictate a note.</string>
</dict>
</plist>"#,
    )
    .expect("write microphone usage description");
    // A comma in the checkout or target directory is a separator to -Wl.
    // Forward the complete file name as a single ld argument.
    println!("cargo:rustc-link-arg-bin=videron-map=-Wl,-sectcreate,__TEXT,__info_plist");
    println!("cargo:rustc-link-arg-bin=videron-map=-Xlinker");
    println!("cargo:rustc-link-arg-bin=videron-map={}", plist.display());
}

// Preserve compatibility with Videron Sync v1's password registration records.
// This is a static archive, never a helper executable in the user's profile.
fn opaque_client() {
    println!("cargo:rerun-if-changed=tools/opaque");
    println!("cargo:rerun-if-env-changed=GO");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let windows_msvc = std::env::var("TARGET").unwrap().ends_with("windows-msvc");
    let name = if windows_msvc {
        "videron_opaque.lib"
    } else {
        "libvideron_opaque.a"
    };
    let mut go = std::process::Command::new(std::env::var_os("GO").unwrap_or_else(|| "go".into()));
    // cgo otherwise follows the host, including when Go runs under Rosetta.
    // Keep host tools (e.g. shader compilers) independent of the target C compiler.
    let os = match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => "darwin",
        Ok("linux") => "linux",
        Ok("windows") => "windows",
        _ => panic!("unsupported target OS for Videron Sync"),
    };
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "amd64",
        Ok("x86") => "386",
        Ok("arm") => "arm",
        _ => panic!("unsupported architecture for Videron Sync"),
    };
    go.env("GOOS", os).env("GOARCH", arch);
    let target = std::env::var("TARGET").unwrap();
    if target != std::env::var("HOST").unwrap() {
        // MSVC builds may need a separate GNU-compatible toolchain for cgo.
        for key in ["CC", "AR"] {
            for name in [
                format!("VD_CGO_{key}"),
                format!("{key}_{target}"),
                format!("{key}_{}", target.replace('-', "_")),
                format!("TARGET_{key}"),
            ] {
                println!("cargo:rerun-if-env-changed={name}");
                if let Some(tool) = std::env::var_os(name) {
                    go.env(key, tool);
                    break;
                }
            }
        }
    }
    let status = go
        .current_dir("tools/opaque")
        .env("CGO_ENABLED", "1")
        .args([
            "build",
            "-mod=readonly",
            "-buildvcs=false",
            "-trimpath",
            "-buildmode=c-archive",
            "-o",
        ])
        .arg(out.join(name))
        .arg(".")
        .status()
        .expect("install Go and a C compiler to build the Videron Sync v1 login adapter");
    assert!(
        status.success(),
        "Videron Sync v1 login adapter failed to build"
    );
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=videron_opaque");
}
