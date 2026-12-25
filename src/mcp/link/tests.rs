use super::*;
use std::sync::mpsc::sync_channel;
use tempfile::tempdir;
const CLIENT: &str = "test-client";
const KEY: &str = "123456789abcdef0123456789abcdef0";
const RPC: &[u8] = br#"{"jsonrpc":"2.0","id":1,"method":"tools/call"}"#;

#[test]
fn signed_route_works_across_profile_paths_and_disappears_on_drop() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    let canonical = dir.canonicalize().unwrap();
    let path = dir.join("active.json");
    let link = listen(&canonical, CLIENT, KEY, |request| Ok(request.to_vec())).unwrap();
    let (r, addr) = Route::resolve(dir, CLIENT, KEY).unwrap();
    let file = std::fs::read_to_string(&path).unwrap();
    assert!(addr.ip().is_loopback());
    assert!(!file.contains(KEY));
    assert!(!file.contains(&*r.bearer(KEY)));
    assert_eq!(forward(dir, CLIENT, KEY, RPC).unwrap(), RPC);
    assert_eq!(forward(dir, "other", KEY, RPC), Err(UNPAIRED));
    assert_eq!(forward(dir, CLIENT, &"a".repeat(32), RPC), Err(UNPAIRED));
    assert!(listen(dir, CLIENT, KEY, |_| Ok(vec![1])).is_err());
    assert_eq!(forward(&canonical, CLIENT, KEY, RPC).unwrap(), RPC);
    drop(link);
    assert!(!path.exists());
    assert_eq!(forward(dir, CLIENT, KEY, RPC), Err(UNPAIRED));
    let _next = listen(dir, CLIENT, KEY, |_| Ok(vec![2])).unwrap();
    let (next, _) = Route::resolve(&canonical, CLIENT, KEY).unwrap();
    assert_ne!(r.pin, next.pin);
    assert_ne!(*r.bearer(KEY), *next.bearer(KEY));
}

#[test]
fn dropping_grant_closes_waiting_call_and_allows_immediate_reshare() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().to_owned();
    let (ready, begun) = sync_channel(1);
    let (resume, wait) = sync_channel(1);
    let wait = Mutex::new(wait);
    let first = listen(&path, CLIENT, KEY, move |_| {
        ready.send(()).unwrap();
        wait.lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(8))
            .unwrap();
        Ok(b"old note".to_vec())
    })
    .unwrap();
    let caller = thread::spawn(move || forward(&path, CLIENT, KEY, RPC));
    begun.recv_timeout(Duration::from_secs(8)).unwrap();
    drop(first);
    let _next = listen(tmp.path(), CLIENT, KEY, |_| Ok(b"new note".to_vec())).unwrap();
    assert!(caller.join().unwrap().is_err());
    assert_eq!(forward(tmp.path(), CLIENT, KEY, RPC).unwrap(), b"new note");
    resume.send(()).unwrap();
}

#[test]
fn changed_locator_wrong_certificate_and_invalid_sizes_fail_closed() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    let path = dir.join("active.json");
    let _link = listen(dir, CLIENT, KEY, |_| Ok(vec![0; (4 << 20) + 1])).unwrap();
    assert!(forward(dir, CLIENT, KEY, &vec![0; http::REQUEST_LIMIT + 1]).is_err());
    assert!(forward(dir, CLIENT, KEY, RPC).is_err());
    let (mut r, addr) = Route::resolve(dir, CLIENT, KEY).unwrap();
    r.pin = "0".repeat(64);
    std::fs::write(&path, serde_json::to_vec(&r).unwrap()).unwrap();
    assert_eq!(forward(dir, CLIENT, KEY, RPC), Err(UNPAIRED));
    let wrong = Route::new(CLIENT, KEY, addr, r.pin).unwrap();
    std::fs::write(&path, serde_json::to_vec(&wrong).unwrap()).unwrap();
    assert_eq!(forward(dir, CLIENT, KEY, RPC), Err(ENDED));
}

#[test]
fn only_single_bounded_json_post_with_matching_host_and_token_is_accepted() {
    let request = "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:1024\r\nAuthorization: Bearer token\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}";
    let parse = |text: &str| http::receive(&mut text.as_bytes(), "127.0.0.1:1024", "token");
    assert_eq!(&**parse(request).unwrap(), b"{}");
    for (from, to) in [
        ("POST", "GET"),
        ("/mcp", "/mcp/"),
        ("token", "other"),
        ("127.0.0.1", "localhost"),
        ("Host:", "Origin: null\r\nHost:"),
        ("Host:", "Host: bad\r\nHost:"),
        ("Length: 2", "Length: 2\r\nContent-Length: 2"),
        ("Length: 2", "Length: 500000"),
        ("Length: 2", "Length: 2\r\nTransfer-Encoding: chunked"),
        ("{}", "{"),
    ] {
        assert!(parse(&request.replace(from, to)).is_err(), "{to}");
    }
}
