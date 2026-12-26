use super::*;
use crate::sync_server::address::endpoints;

fn path(n: usize) -> String {
    format!(".videron-sync/{}/objects/{n:064x}.json", "a".repeat(64))
}

#[test]
fn rejects_partial_reordered_corrupt_or_overlong_responses() {
    let (a, b) = (path(1), path(2));
    let digest = |data: &[u8]| {
        Sha256::digest(data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    let (da, db) = (digest(b"A"), digest(b"BC"));
    let records = [(&a, &da), (&b, &db)];
    let valid = b"\0\0\0\x01A\0\0\0\x02BC";
    assert_eq!(unpack(valid, &records).unwrap(), [b"A".as_slice(), b"BC"]);
    for end in 0..valid.len() {
        assert!(unpack(&valid[..end], &records).is_err());
    }
    for bad in [
        b"\0\0\0\x01A\0\0\0\x02BC!".as_slice(),
        b"\0\0\0\x01A\0\0\0\x02BD",
        b"\0\0\0\x02BC\0\0\0\x01A",
        b"\xff\xff\xff\xffA",
        b"\0\0\0\0",
    ] {
        assert!(unpack(bad, &records).is_err());
    }
}

#[test]
fn upload_framing_has_a_hard_limit_and_one_lineage() {
    let a = path(1);
    let b = path(2).replace(&"a".repeat(64), &"b".repeat(64));
    assert_eq!(
        lineage([a.as_str(), b.as_str()].into_iter()),
        Err(Error::Protocol)
    );
    assert_eq!(lineage([""].into_iter()), Err(Error::Protocol));
    let encoded = pack(&[
        ("a", Zeroizing::new(vec![1, 0])),
        ("b", Zeroizing::new(vec![2])),
    ])
    .unwrap();
    assert_eq!(
        encoded.as_slice(),
        b"\0\0\0\x01a\0\0\0\x02\x01\0\0\0\0\x01b\0\0\0\x01\x02"
    );
    let full = [("a", Zeroizing::new(vec![1; BYTES - 8]))];
    assert_eq!(pack(&full), Err(Error::Local));
}

#[test]
fn splitting_and_fallback_are_bounded_and_never_repeat_ambiguous_writes() {
    let paths = (0..RECORDS).collect::<Vec<_>>();
    for step in [Step::Split, Step::Singles] {
        let mut done = Vec::new();
        transfer(&paths, &mut |part| {
            if part.len() > 1 {
                return Ok(if step == Step::Split {
                    Step::Split
                } else {
                    Step::Singles
                });
            }
            done.push(part[0]);
            Ok(Step::Done)
        })
        .unwrap();
        assert_eq!(done, paths);
    }
    let mut requests = 0;
    assert_eq!(
        transfer(&paths, &mut |_| {
            requests += 1;
            Err(Error::Offline)
        }),
        Err(Error::Offline)
    );
    assert_eq!(requests, 1);
    assert_eq!(
        transfer(&[0; RECORDS + 1], &mut |_| panic!()),
        Err(Error::Protocol)
    );
}

#[test]
fn project_scoped_reply_required_and_only_unsupported_routes_fall_back() {
    let tmp = tempfile::tempdir().unwrap();
    let access = Access {
        endpoint: endpoints("https://127.0.0.1:443").unwrap().remove(0),
        pin: "c".repeat(64),
        token: Default::default(),
        device: String::new(),
        paired: false,
    };
    let project = "a".repeat(64);
    let remote = Remote::new(tmp.path(), &access, &project).unwrap();
    let response = |status, p: &str, version: &str| {
        let reply = ureq::http::Response::builder()
            .status(status)
            .header("X-Videron-Project", p)
            .header("X-Videron-Batch", version)
            .body(ureq::Body::builder().data(vec![1; RECORDS]))
            .unwrap();
        remote.batch_response(reply, true, |data| {
            assert_eq!(data.len(), RECORDS);
            Ok(())
        })
    };
    assert_eq!(response(200u16, &project, "1"), Ok(Step::Done));
    assert_eq!(response(200, "", "1"), Err(Error::Protocol));
    assert_eq!(response(200, &project, "2"), Err(Error::Protocol));
    for status in [404, 405, 501] {
        assert_eq!(response(status, "", ""), Ok(Step::Singles));
    }
    assert_eq!(response(413, &project, ""), Ok(Step::Split));
    assert_eq!(response(401, &project, ""), Err(Error::Auth));
    assert_eq!(response(412, &project, ""), Err(Error::Changed));
    assert_eq!(response(500, &project, ""), Err(Error::Offline));
}

#[test]
#[ignore = "requires a fresh disposable tools/server-test.ps1 -Tunnel fixture with batch support"]
fn go_batch_roundtrip() {
    use crate::{storage::Store, sync_server::login};
    use std::env;
    let tmp = tempfile::tempdir().unwrap();
    let password = Zeroizing::new(env::var("VIDERON_SERVER_PASSWORD").unwrap());
    for name in ["VIDERON_SERVER_URL", "VIDERON_SERVER_TUNNEL_URL"] {
        let origin = env::var(name).unwrap();
        assert!(origin.starts_with("https://127.0.0.1:"));
        let conn = login(tmp.path(), &origin, &password, false, None).unwrap();
        let tunneled = name == "VIDERON_SERVER_TUNNEL_URL";
        assert_eq!(conn.access.tunnel(), tunneled);
        let project = conn
            .projects
            .iter()
            .find(|p| p.id.is_empty() != tunneled)
            .unwrap();
        let remote = Remote::new(tmp.path(), &conn.access, &project.id).unwrap();
        let empty = remote.manifest(None).unwrap();
        assert!(empty.main.is_empty() && empty.batched);
        let source = tempfile::tempdir().unwrap();
        let store = Store::create_workspace(&source.path().join("Videron.space"), "Fixture", None)
            .unwrap()
            .store;
        let mut store = store;
        for i in 0..4 {
            store = store
                .create_note(&format!("N{i}"), "test", None, i as f32, 0.)
                .unwrap()
                .store;
        }
        let files = store.server_files().unwrap();
        remote
            .upload_main(files.lineage(), &files.main().unwrap())
            .unwrap();
        let paths = files.list().unwrap();
        for kind in ["/objects/", "/revisions/"] {
            let group = paths
                .iter()
                .filter(|p| p.contains(kind))
                .map(|p| (p.as_str(), files.read(p).unwrap()))
                .collect::<Vec<_>>();
            assert!(group.len() > 1);
            for expected in [true, false] {
                assert_eq!(
                    remote.upload_group(&group, || Ok(())).unwrap(),
                    vec![expected; group.len()]
                );
            }
        }
        let full = remote.manifest(Some(&empty)).unwrap();
        let records = full.files.iter().collect::<Vec<_>>();
        let mut total = 0;
        remote
            .download_group(
                &records,
                || Ok(()),
                |path, data| {
                    assert_eq!(data, files.read(path).unwrap().as_slice());
                    total += 1;
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(total, paths.len());
    }
}
