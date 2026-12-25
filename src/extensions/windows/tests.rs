use super::Host;
use serde_json::{Value, json};
use std::{io::ErrorKind, net::TcpListener, sync::mpsc, time::Duration};

fn open_fixture() -> (Host, mpsc::Receiver<String>) {
    let (tx, rx) = mpsc::channel();
    let host = Host::open(include_str!("../host.html").into(), move |s| {
        let _ = tx.send(s);
    })
    .unwrap();
    (host, rx)
}

#[test]
fn extension_requires_bundled_wrapper() {
    fn assert_send<T: Send>() {}
    assert_send::<Host>();
    assert!(Host::open("<script>bad()</script>".into(), |_| {}).is_err());
}

#[test]
#[ignore = "requires the installed WebView2 runtime and an interactive Windows session"]
fn extension_sandbox_smoke() {
    let (host, rx) = open_fixture();
    let next = |expected| -> Value {
        let s = rx.recv_timeout(Duration::from_secs(40)).unwrap();
        let event: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(event["type"], expected, "{s}");
        event
    };
    next("videron:host-ready");
    // Nothing should reach even a local listener. The fixture never contacts
    // another machine and does not read from any real library.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let fixture = r#"<script>
      // Direct frame messages must never reach the native bridge.
      window.chrome?.webview?.postMessage({type:'videron:spoof'});
      let blocked = false;
      try { void parent.document; } catch { blocked = true; }
      videron.start({async onData({notes}) {
        if (!blocked || window.go || window.wails || !notes[0] || window.open('about:blank'))
          return videron.openNote('unexpected-access');
        if (window.RTCPeerConnection || window.webkitRTCPeerConnection || window.RTCIceGatherer)
          return videron.openNote('unexpected-webrtc');
        try {
          await fetch('http://FIXTURE_ENDPOINT/');
          return videron.openNote('unexpected-fetch');
        } catch { }
        const value = await videron.notes.append(notes[0].title);
        videron.openNote(value.id);
      }});
    </script>"#
        .replace(
            "FIXTURE_ENDPOINT",
            &listener.local_addr().unwrap().to_string(),
        );
    host.send(&json!({"type":"videron:init", "theme":"dark", "html":fixture}).to_string())
        .unwrap();
    next("videron:ready");
    host.send(
        &json!({"type":"videron:data", "notes":[{"title":"Тест <script>"}], "areas":[]})
            .to_string(),
    )
    .unwrap();
    let request = next("videron:request");
    assert_eq!(request["method"], "notes.append");
    assert_eq!(request["params"]["text"], "Тест <script>");
    host.send(&json!({"type":"videron:response", "requestId":request["requestId"], "result":{"id":"fixture"}}).to_string()).unwrap();
    assert_eq!(next("videron:open-note")["id"], "fixture");
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    assert!(host.send("{\0}").is_err());
    drop(host);
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(30)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

#[test]
#[ignore = "requires the installed WebView2 runtime and an interactive Windows session"]
fn extension_sandbox_shutdown() {
    let (host, rx) = open_fixture();
    let next = || {
        let event = rx.recv_timeout(Duration::from_secs(40)).unwrap();
        serde_json::from_str::<Value>(&event).unwrap()
    };
    assert_eq!(next()["type"], "videron:host-ready");
    // WM_CLOSE in the window procedure asks the message pump to quit.
    host.worker
        .lock()
        .unwrap()
        .wake(windows::Win32::UI::WindowsAndMessaging::WM_QUIT)
        .unwrap();
    assert_eq!(next()["type"], "videron:back");
    assert!(host.send("{}").is_err());
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(30)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

#[test]
#[ignore = "requires the installed WebView2 runtime and an interactive Windows session"]
fn extension_sandbox_rejects_oversize_web_messages() {
    let (host, rx) = open_fixture();
    let next = || {
        let event = rx.recv_timeout(Duration::from_secs(40)).unwrap();
        serde_json::from_str::<Value>(&event).unwrap()
    };
    assert_eq!(next()["type"], "videron:host-ready");
    let fixture = "<script>videron.openNote('x'.repeat(2*1024*1024))</script>";
    host.send(&json!({"type":"videron:init","html":fixture}).to_string())
        .unwrap();
    assert_eq!(next()["type"], "videron:error");
    assert!(host.send("{}").is_err());
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(30)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

#[test]
#[ignore = "requires WebView2 and an interactive Windows session"]
fn extension_sandbox_go_examples() {
    for (source, language, method) in [
        (
            include_str!("../../../docs/examples/daily-note.ru.json"),
            "ru",
            "notes.create",
        ),
        (
            include_str!("../../../docs/examples/daily-note.json"),
            "en",
            "notes.create",
        ),
        (
            include_str!("../../../docs/examples/meeting-follow-up.ru.json"),
            "ru",
            "notes.append",
        ),
        (
            include_str!("../../../docs/examples/meeting-follow-up.json"),
            "en",
            "notes.append",
        ),
    ] {
        let view =
            crate::extensions::Manifest::parse(&serde_json::from_str(source).unwrap()).unwrap();
        let (host, rx) = open_fixture();
        let next = |name: &str| {
            let raw = rx.recv_timeout(Duration::from_secs(8)).unwrap();
            let message: Value = serde_json::from_str(&raw).unwrap();
            assert_eq!(message["type"], name, "{}", view.id);
            message
        };
        next("videron:host-ready");
        let mut html = view.html.clone();
        let meeting = method == "notes.append";
        if meeting {
            // Drive the fixture's submit button only after the SDK's onCommand.
            html.push_str(
                r#"<script>addEventListener('message',e=>{
              if(e.data.type==='videron:command' && !document.getElementById('entry').hidden) {
                document.getElementById('action').value='fixture-step';
                document.getElementById('add').click();
              }
            });</script>"#,
            );
        }
        let deliver = |m: Value| host.send(&m.to_string()).unwrap();
        deliver(json!({"type":"videron:init","html":html,"theme":"light"}));
        next("videron:ready");
        deliver(json!({"type":"videron:theme","theme":"dark"}));
        deliver(
            json!({"type":"videron:data","apiVersion":1,"language":language,"notes":[],"areas":[]}),
        );
        deliver(
            json!({"type":"videron:command","id":view.commands[0].id,"noteId":meeting.then_some("fixture")}),
        );
        let req = next("videron:request");
        assert_eq!(req["method"], method);
        assert!(
            req["params"]["text"]
                .as_str()
                .unwrap()
                .ends_with(if meeting { "fixture-step" } else { "#daily" })
        );
        deliver(
            json!({"type":"videron:response","requestId":req["requestId"],"result":{"id":"fixture"}}),
        );
        if !meeting {
            assert_eq!(next("videron:open-note")["id"], "fixture");
        }
        drop(host);
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(30)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }
}
