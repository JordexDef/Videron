use super::*;
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

fn entry(version: &str) -> Entry {
    Entry {
        tag_name: format!("rust-v{version}"),
        draft: false,
        assets: vec![
            Asset {
                name: manifest_name(),
            },
            Asset {
                name: format!("Videron-Setup-{ARCH}.exe"),
            },
        ],
    }
}

#[test]
fn discovery_uses_only_complete_releases_in_the_same_channel() {
    let v = |s| Version::parse(s).unwrap();
    let mut draft = entry("1.0.0");
    draft.draft = true;
    let mut incomplete = entry("0.3.0");
    incomplete.assets.remove(0);
    let list = [
        draft,
        incomplete,
        entry("0.1.0-preview.9"),
        entry("0.1.0-preview.10"),
        entry("0.1.0-rc.2"),
        entry("0.1.0-preview.1+dev"),
        entry("0.0.9"),
    ];
    assert_eq!(
        newest(&list, &v("0.1.0-preview.3")),
        Some(v("0.1.0-preview.10"))
    );
    assert_eq!(newest(&list, &v("0.1.0-preview.10")), None);
    assert_eq!(newest(&list, &v("0.0.9")), None);
    assert_eq!(
        newest(&[entry("0.1.0")], &v("0.1.0-preview.3")),
        Some(v("0.1.0"))
    );
    assert_eq!(newest(&[entry("0.1.0")], &v("0.1.0")), None);
}

#[test]
fn signature_binds_version_target_size_and_contents() {
    let keys = Ed25519KeyPair::generate().unwrap();
    let public = keys.public_key().as_ref().try_into().unwrap();
    let version = Version::parse("1.2.3").unwrap();
    let digest = "bc".repeat(32);
    let message = format!("Videron/windows/1\n1.2.3\n{ARCH}\n42\n{digest}\n");
    let sig = keys
        .sign(message.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let original = serde_json::json!({"version":"1.2.3","arch":ARCH,"size":42,"sha256":digest,"signature":sig});
    let parse = |data: &serde_json::Value| {
        signed_release(&serde_json::to_vec(data).unwrap(), &version, &public)
    };
    assert_eq!(parse(&original).unwrap().size, 42);
    for (field, val) in [
        ("version", serde_json::json!("2.0.0")),
        ("arch", serde_json::json!("other")),
        ("size", serde_json::json!(43)),
        ("sha256", serde_json::json!("00".repeat(32))),
        ("signature", serde_json::json!("00".repeat(64))),
        ("signature", serde_json::json!("🔥".repeat(32))),
        ("url", serde_json::json!("file:///bad.exe")),
    ] {
        let mut data = original.clone();
        data[field] = val;
        assert_eq!(parse(&data).unwrap_err(), Error::Invalid);
    }
    assert!(
        signed_release(
            original.to_string().as_bytes(),
            &version,
            &decode(KEY.trim()).unwrap()
        )
        .is_err()
    );
}

#[test]
fn incomplete_replaced_or_oversized_downloads_cannot_reach_setup() {
    let temp = tempfile::tempdir().unwrap();
    let r = Release {
        version: "1.2.3".into(),
        size: 3,
        hash: Sha256::digest(b"abc").into(),
    };
    for input in ["ab", "bad", "abcd"] {
        assert_eq!(
            stage(input.as_bytes(), &r, temp.path()).unwrap_err(),
            Error::Invalid
        );
        assert!(fs::read_dir(temp.path()).unwrap().next().is_none());
    }
    let valid = stage(&b"abc"[..], &r, temp.path()).unwrap();
    assert!(fs::write(&valid.path, b"bad").is_err());
    drop(valid);
    assert!(fs::read_dir(temp.path()).unwrap().next().is_none());
}

#[test]
#[ignore = "verify signed assets from the published Windows release without executing them"]
fn published_release() {
    let version = Version::parse(VERSION).unwrap();
    let release = download_manifest(&version).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let prepared = download(&release, temp.path()).unwrap();
    assert_eq!(fs::metadata(&prepared.path).unwrap().len(), release.size);
    check().unwrap();
}

#[test]
#[ignore = "validate local release with the public key in this binary"]
fn local_signed_package() {
    let dir = PathBuf::from("output").join(format!("windows-{ARCH}"));
    let data = fs::read(dir.join(manifest_name())).unwrap();
    let release = signed_release(
        &data,
        &Version::parse(VERSION).unwrap(),
        &decode(KEY.trim()).unwrap(),
    )
    .unwrap();
    let file = File::open(dir.join(format!("Videron-Setup-{ARCH}.exe"))).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let _locked = stage(file, &release, temp.path()).unwrap();
}
