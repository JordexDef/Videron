use super::*;

const ABC: Pin = Pin(
    3,
    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
);
const RAW: Package = Package {
    path: "test.bin",
    url: "https://invalid.invalid/no",
    pin: ABC,
    prefix: "",
    entries: &[],
};
const ARCHIVE: Package = Package {
    path: "vosk/model",
    prefix: "test/",
    entries: &[("am/file", ABC), ("conf/cfg", ABC)],
    ..RAW
};

#[test]
fn alternate_is_data_only_and_network_only() {
    for (model, lang) in [(RUSSIAN, "ru"), (ENGLISH, "en-us")] {
        let (base, bytes) = model.alternate(NETWORK).unwrap();
        assert_eq!(
            base,
            format!(
                "{VOSK_MIRROR}/{lang}/{}",
                model.prefix.trim_end_matches('/')
            )
        );
        assert_eq!(model.entries.len(), 14);
        assert!(bytes > model.pin.0);
        for error in [INVALID, CANCELLED, CACHE, CHANGED] {
            assert_eq!(model.alternate(error), None);
        }
    }
    for package in [RAW, ARCHIVE] {
        assert_eq!(package.alternate(NETWORK), None);
    }
    if let Ok((runtime, _)) = runtime() {
        assert_eq!(runtime.alternate(NETWORK), None);
    }
}

#[test]
fn alternate_commits_the_whole_model_or_preserves_the_previous_directory() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let cancel = AtomicBool::new(false);
    let dest = root.join(ARCHIVE.path);
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("old"), b"keep").unwrap();
    for bad in [true, false] {
        let mut offsets = vec![];
        let result = ARCHIVE.install_files(root, &cancel, |_, pin, out, offset| {
            offsets.push(offset);
            let bytes = if bad && offset == 3 { b"abd" } else { b"abc" };
            pin.copy(&bytes[..], out, &cancel, |_| {}, NETWORK)
        });
        assert_eq!(offsets, [0, 3]);
        assert_eq!(fs::read_dir(dest.parent().unwrap()).unwrap().count(), 1);
        if bad {
            assert_eq!(result, Err(INVALID));
            assert_eq!(fs::read(dest.join("old")).unwrap(), b"keep");
        } else {
            result.unwrap();
            assert!(!dest.join("old").exists());
            assert!(ARCHIVE.verify(root, &cancel).is_ok());
        }
    }
}

fn cached(root: &Path) -> Plan {
    Plan {
        root: root.into(),
        bytes: 0,
        preview: false,
        items: vec![(RAW, false)],
        vosk: None,
        whisper: None,
    }
}

fn zipdata(entries: &[(&str, &[u8])]) -> File {
    let mut zip = zip::ZipWriter::new(tempfile::tempfile().unwrap());
    for &(name, data) in entries {
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file(name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap()
}

#[test]
fn live_plan_is_read_only_and_language_specific() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("not-created");
    assert!(matches!(
        prepare(
            &root,
            Language::Ru,
            Mode::Live,
            false,
            &AtomicBool::new(true)
        ),
        Err(CANCELLED)
    ));
    let Ok((lib, name)) = runtime() else {
        assert_eq!(
            plan(&root, Language::Ru, Mode::Live, false).unwrap_err(),
            UNSUPPORTED
        );
        return;
    };
    for (lang, model) in [(Language::Ru, RUSSIAN), (Language::En, ENGLISH)] {
        let Prepared::Download(plan) =
            prepare(&root, lang, Mode::Live, false, &AtomicBool::new(false)).unwrap()
        else {
            panic!("empty directory cannot be ready");
        };
        assert_eq!(plan.bytes, lib.pin.0 + model.pin.0);
        assert!(plan.preview && plan.whisper.is_none());
        assert_eq!(
            plan.vosk.unwrap(),
            (root.join(lib.path).join(name), root.join(model.path))
        );
    }
    assert_eq!(
        plan(Path::new("relative"), Language::En, Mode::Live, false).unwrap_err(),
        CACHE
    );
    assert!(!root.exists());
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn automatic_language_uses_whisper_and_preview_is_opt_in() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for (language, mode) in [(Language::Auto, Mode::Live), (Language::En, Mode::Fast)] {
        let fast = plan(root, language, mode, language == Language::Auto).unwrap();
        assert_eq!(fast.bytes, 64_561_397);
        assert!(!fast.preview && fast.vosk.is_none());
        assert_eq!(fast.whisper.unwrap().1, root.join(BASE.path));
    }
    let accurate = plan(root, Language::Ru, Mode::Accurate, true).unwrap();
    assert!(accurate.preview && accurate.vosk.is_some());
    assert_eq!(
        accurate.bytes,
        64_561_397 - BASE.pin.0 + 190_085_487 + 60_234_346
    );
    let automatic = plan(root, Language::Auto, Mode::Accurate, true).unwrap();
    assert_eq!(automatic.bytes, 64_561_397 + 190_085_487);
    assert!(!automatic.preview);
    assert_eq!(accurate.whisper.unwrap().1, root.join(SMALL.path));
}

#[test]
fn bounded_copy_checks_size_digest_and_cancellation() {
    let cancel = AtomicBool::new(false);
    let mut out = Vec::new();
    let mut progress = Vec::new();
    ABC.copy(
        &b"abc"[..],
        &mut out,
        &cancel,
        |n| progress.push(n),
        NETWORK,
    )
    .unwrap();
    assert_eq!(out, b"abc");
    assert_eq!(progress, [3]);
    for data in [&b"ab"[..], b"bad", b"abcd"] {
        out.clear();
        assert_eq!(
            ABC.copy(data, &mut out, &cancel, |_| {}, NETWORK),
            Err(INVALID)
        );
        assert!(out.len() <= 3);
    }
    assert_eq!(
        ABC.copy(
            &b"abc"[..],
            io::sink(),
            &cancel,
            |_| cancel.store(true, Ordering::Release),
            NETWORK
        ),
        Err(CANCELLED)
    );
}

#[test]
fn offline_install_rechecks_files_without_expanding_the_download() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join(RAW.path);
    fs::write(&file, b"abc").unwrap();
    let plan = cached(temp.path());
    let cancel = AtomicBool::new(false);
    let engine = install(
        plan.clone(),
        &cancel,
        |_| panic!("unexpected alternate"),
        |_, _| panic!("unexpected download"),
    )
    .unwrap();
    #[cfg(windows)]
    assert!(fs::write(&file, b"bad").is_err());
    drop(engine);
    fs::write(&file, b"bad").unwrap();
    assert!(matches!(
        install(
            plan.clone(),
            &cancel,
            |_| panic!("unexpected alternate"),
            |_, _| {}
        ),
        Err(CHANGED)
    ));
    fs::remove_file(file).unwrap();
    assert!(matches!(
        install(
            plan.clone(),
            &cancel,
            |_| panic!("unexpected alternate"),
            |_, _| {}
        ),
        Err(CHANGED)
    ));
    cancel.store(true, Ordering::Release);
    assert!(matches!(
        install(plan, &cancel, |_| panic!("unexpected alternate"), |_, _| {}),
        Err(CANCELLED)
    ));
}

#[test]
fn archive_only_publishes_manifest_entries_and_preserves_old_copy_on_failure() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let dest = root.join(ARCHIVE.path);
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("old"), b"keep").unwrap();
    let cancel = AtomicBool::new(false);
    let mut corrupt = zipdata(&[("test/am/file", b"abc"), ("test/conf/cfg", b"bad")]);
    assert_eq!(
        ARCHIVE.publish_archive(&dest, &mut corrupt, &cancel),
        Err(INVALID)
    );
    let mut missing = zipdata(&[("test/am/file", b"abc")]);
    assert_eq!(
        ARCHIVE.publish_archive(&dest, &mut missing, &cancel),
        Err(INVALID)
    );
    let mut valid = zipdata(&[
        ("test/am/file", b"abc"),
        ("test/conf/cfg", b"abc"),
        ("test/../extra", b"ignored"),
        ("test/plugin.dll", b"ignored"),
    ]);
    assert_eq!(
        ARCHIVE.publish_archive(&dest, &mut valid, &AtomicBool::new(true)),
        Err(CANCELLED)
    );
    assert_eq!(fs::read(dest.join("old")).unwrap(), b"keep");
    ARCHIVE.publish_archive(&dest, &mut valid, &cancel).unwrap();
    assert!(!dest.join("old").exists());
    assert!(!dest.join("plugin.dll").exists());
    assert_eq!(fs::read_dir(root.join("vosk")).unwrap().count(), 1);
    ARCHIVE.verify(root, &cancel).unwrap();
    fs::write(dest.join("unverified.dll"), b"abc").unwrap();
    assert!(ARCHIVE.verify(root, &cancel).is_err());
    ARCHIVE.publish_archive(&dest, &mut valid, &cancel).unwrap();
    fs::write(dest.join("conf/cfg"), b"bad").unwrap();
    assert!(ARCHIVE.verify(root, &cancel).is_err());
    ARCHIVE.publish_archive(&dest, &mut valid, &cancel).unwrap();
    ARCHIVE.verify(root, &cancel).unwrap();
}

#[cfg(unix)]
#[test]
fn cached_links_do_not_count_as_verified_inputs() {
    let temp = tempfile::tempdir().unwrap();
    let real = temp.path().join("real");
    fs::write(&real, b"abc").unwrap();
    std::os::unix::fs::symlink(&real, temp.path().join(RAW.path)).unwrap();
    assert!(RAW.verify(temp.path(), &AtomicBool::new(false)).is_err());
}
