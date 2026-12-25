//! Optional real system renderer. No plugin download, user profile or network
//! service. A local listener also verifies that the page never starts a request.
#![cfg(all(feature = "desktop", any(target_os = "linux", target_os = "macos")))]

use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

struct Helper {
    handle: Child,
    events: mpsc::Receiver<Value>,
    _temp: tempfile::TempDir,
}

impl Helper {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        // A root-owned WSL build cache may be inaccessible to the unprivileged
        // test process. Permit testing an explicitly staged copy of the binary.
        let exe = std::env::var_os("VD_TEST_WEBKIT_BIN")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_videron-map").into());
        let mut handle = Command::new(exe)
            .arg(videron_map::extensions::webkit::ARG)
            .env("TMPDIR", dir.path())
            .env_remove("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = handle.stdout.take().unwrap();
        let (tx, events) = mpsc::sync_channel(8);
        thread::spawn(move || {
            for msg in BufReader::new(output).lines().map_while(Result::ok) {
                if tx.send(serde_json::from_str(&msg).unwrap()).is_err() {
                    break;
                }
            }
        });
        let helper = Self {
            handle,
            events,
            _temp: dir,
        };
        helper.expect("videron:host-ready");
        helper
    }
    fn send(&mut self, data: Value) {
        writeln!(self.handle.stdin.as_mut().unwrap(), "{data}").unwrap();
    }
    fn expect(&self, kind: &str) -> Value {
        let event = self.events.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(event["type"], kind);
        event
    }
}
impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.handle.kill();
        let _ = self.handle.wait();
    }
}

#[test]
#[ignore = "requires WebKit and a graphical session (Xvfb allowed); run as a regular user"]
fn webkit_container_closes_on_parent_loss_and_rejects_network_and_file_access() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut helper = Helper::open();
    let fixture=r#"<script>
    videron.start({async onData({notes}) {
      let parentVisible = false;
      try {parentVisible = !!parent.document;} catch {}
      if (parentVisible || window.RTCPeerConnection || window.webkitRTCPeerConnection || window.RTCIceGatherer)
        return videron.openNote("bad-context");
      for (const url of ["http://ENDPOINT/", "file:///unavailable-fixture.txt"]) {
        try {
          await fetch(url);
          return videron.openNote("unexpected-fetch");
        } catch {}
      }
      const image = new Image();
      image.src = "http://ENDPOINT/image";
      document.body.append(image);
      const note = await videron.notes.append(notes[0].title);
      videron.openNote(note.id);
    }});
    </script>"#.replace("ENDPOINT",&listener.local_addr().unwrap().to_string());
    helper.send(json!({"type":"videron:init","html":fixture,"theme":"dark"}));
    helper.expect("videron:ready");
    let title = "Проверка </script> 🔒";
    helper.send(json!({"type":"videron:data","notes":[{"title":title}]}));
    let req = helper.expect("videron:request");
    assert_eq!(req["method"], "notes.append");
    assert_eq!(req["params"]["text"], title);
    helper.send(
        json!({"type":"videron:response","requestId":req["requestId"],"result":{"id":"fixture"}}),
    );
    assert_eq!(helper.expect("videron:open-note")["id"], "fixture");
    drop(helper.handle.stdin.take());
    assert_eq!(
        helper.events.recv_timeout(Duration::from_secs(5)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
