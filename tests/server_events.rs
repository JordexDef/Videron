#![cfg(feature = "server")]
//! Run against a fresh tools/server-test.ps1 fixture. No timers exchange files:
//! after an upload the second client only proceeds on a real /v1/events response.
use serde_json::json;
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use tempfile::tempdir;
use videron_map::{
    save_layout::Layout,
    storage::{OpenFile, SharedUpdate, Store},
    sync_server::{
        self, Access, Error,
        project::{Cache, Cancel, EventCancel, Link, Project, Stats},
    },
};

fn listener(control: &Path, mode: &str) {
    fs::write(control, mode).unwrap();
    for _ in 0..250 {
        if fs::read_to_string(control.with_extension("state"))
            .ok()
            .as_deref()
            == Some(mode)
        {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("listener failed to enter {mode}");
}

struct Client {
    project: Arc<Project>,
    file: OpenFile,
    link: Link,
    cache: Cache,
}

struct Wait {
    cancel: EventCancel,
    thread: thread::JoinHandle<(Instant, Result<bool, Error>)>,
}

impl Wait {
    fn assert_pending(&self) {
        thread::sleep(Duration::from_millis(120));
        assert!(!self.thread.is_finished(), "spurious notification");
    }

    fn expect(self, result: Result<bool, Error>) -> Instant {
        let (at, received) = self.thread.join().unwrap();
        assert_eq!(received, result);
        at
    }
}

impl Client {
    fn open(project: Project, link: Link, password: Option<&str>) -> Self {
        let file = Store::open(link.path(), password).unwrap();
        let mut client = Self {
            project: Arc::new(project),
            file,
            link,
            cache: Cache::default(),
        };
        client.exchange().unwrap();
        client.apply();
        client
    }

    fn edit(&mut self, id: &str, text: &str) {
        let body = [json!({"type":"paragraph","runs":[{"text":text}]})];
        self.file.store.edit_note(id, text, &body).unwrap();
        self.file
            .store
            .save(&Layout::capture(&self.file.file.maps))
            .unwrap();
    }

    fn wait(&self) -> Wait {
        let project = self.project.clone();
        let since = self.cache.cursor(&self.link).unwrap().to_owned();
        assert!(!since.is_empty());
        let cancel = EventCancel::default();
        let stop = cancel.clone();
        let thread = thread::spawn(move || {
            let result = project.wait_change(&since, &stop);
            (Instant::now(), result)
        });
        Wait { cancel, thread }
    }

    fn exchange(&mut self) -> Result<Stats, Error> {
        self.project
            .exchange(&self.link, &self.file.store, &mut self.cache)
    }

    fn apply(&mut self) {
        for _ in 0..12 {
            let layout = Layout::capture(&self.file.file.maps);
            match self.file.store.sync_folder(&layout, None).unwrap() {
                SharedUpdate::Applied(f) => self.file = *f,
                SharedUpdate::Current => return,
                SharedUpdate::Conflict(_) => panic!("independent edits conflicted"),
            }
        }
        panic!("no convergence")
    }

    fn receive(&mut self, wait: Wait, sent: Instant, label: &str) {
        let ack = Instant::now();
        let at = wait.expect(Ok(true));
        let notified = at.duration_since(sent);
        assert!(at >= sent, "event preceded upload");
        assert!(
            at.saturating_duration_since(ack) < Duration::from_secs(3),
            "event did not wake promptly after upload"
        );
        let got = Instant::now();
        let stats = self.exchange().unwrap();
        let exchange = got.elapsed();
        assert!(stats.downloaded > 0);
        let apply = Instant::now();
        self.apply();
        println!(
            "{label}: notification={notified:?} exchange={exchange:?} apply={:?} total={:?} {stats:?}",
            apply.elapsed(),
            sent.elapsed()
        );
    }
}

struct Pair {
    a: Client,
    b: Client,
    one: String,
    two: String,
    password: Option<&'static str>,
}

impl Pair {
    fn new(a: (&Path, &Access), b: (&Path, &Access), id: &str, n: usize) -> Self {
        let password = (!id.is_empty()).then_some("events-local-test");
        let project = |(dir, access)| Project::new(dir, access, id, Cancel::default());
        let left = project(a);
        let right = project(b);
        // Keep the history source alive under its own profile. The large
        // synthetic library is generated in one write before publication.
        let mut source = if let Some(pass) = password {
            let folder = a.0.join("protected");
            fs::create_dir(&folder).unwrap();
            Store::create_workspace(&folder.join("Videron.space"), "Studio", Some(pass)).unwrap()
        } else {
            let path = a.0.join("library.json");
            Store::create_personal(&path).unwrap();
            let mut doc: serde_json::Value =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let rows = doc["spaces"]["personal"]["notes"].as_array_mut().unwrap();
            for i in 2..n {
                rows.push(json!({"id": format!("n-{i}"), "title":format!("Note {i}"),"bodyVersion":1,"body":[{"type":"paragraph","runs":[{"text":"x".repeat(1024)}]}],"tags":[],"links":[],"x":i*96,"y":50}));
            }
            fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
            Store::open(&path, None).unwrap()
        };
        let mut add = |title: &str, x: f32| {
            source = source
                .store
                .create_note(title, "test", None, x, 0.)
                .unwrap();
            source.file.maps[0]
                .scene
                .nodes
                .iter()
                .find(|node| node.title == title)
                .unwrap()
                .id
                .clone()
        };
        let one = add("Первый", 0.);
        let two = add("Второй", 96.);
        let start = Instant::now();
        let (la, _) = left
            .publish(&source.store, &Layout::capture(&source.file.maps))
            .unwrap();
        let publish = start.elapsed();
        let start = Instant::now();
        let lb = right.open().unwrap().unwrap();
        println!(
            "notes={n} encrypted={} publish={publish:?} download={:?}",
            password.is_some(),
            start.elapsed()
        );
        let a = Client::open(left, la, password);
        let b = Client::open(right, lb, password);
        assert_ne!(a.link.path(), b.link.path());
        assert_eq!(b.file.store.current_space().notes, n);
        Self {
            a,
            b,
            one,
            two,
            password,
        }
    }

    fn live(&mut self, text: &str) {
        let wait = self.b.wait();
        wait.assert_pending();
        self.a.edit(&self.one, text);
        let sent = Instant::now();
        assert!(self.a.exchange().unwrap().uploaded > 0);
        let ack = Instant::now();
        self.b.receive(wait, sent, text);
        assert_eq!(self.b.file.store.public_title(&self.one), Some(text));
        println!("{text}: sender_ack={:?}", ack.duration_since(sent));
    }

    // Real /events requests from independently enrolled devices. A sleeping
    // listener must neither report a change nor update its working copy on a
    // heartbeat. After two renewals each client must see the same next edit.
    fn idle_and_notify(&mut self, peers: &mut [Client]) {
        let clients: Vec<_> = std::iter::once(&mut self.b).chain(peers).collect();
        let stamps: Vec<_> = clients
            .iter()
            .map(|c| {
                (
                    c.file.store.folder_stamp().unwrap(),
                    c.cache.cursor(&c.link).unwrap().to_owned(),
                )
            })
            .collect();
        let start = Instant::now();
        for cycle in 1..=2 {
            let since = Instant::now();
            let pending: Vec<_> = clients.iter().map(|c| c.wait()).collect();
            for (i, watch) in pending.into_iter().enumerate() {
                let elapsed = watch.expect(Ok(false)).duration_since(since);
                assert!(elapsed >= Duration::from_secs(24));
                let client = &clients[i];
                assert_eq!(client.file.store.folder_stamp().unwrap(), stamps[i].0);
                assert_eq!(
                    client.cache.cursor(&client.link),
                    Some(stamps[i].1.as_str())
                );
                assert!(client.cache.confirmed(&client.file.store));
                println!("listener={} heartbeat={cycle} elapsed={elapsed:?}", i + 1);
            }
        }
        let idle = start.elapsed();
        let pending: Vec<_> = clients.iter().map(|c| c.wait()).collect();
        for watch in &pending {
            watch.assert_pending();
        }
        let text = "after two idle renewals";
        self.a.edit(&self.one, text);
        let sent = Instant::now();
        let stats = self.a.exchange().unwrap();
        assert!(stats.uploaded > 0);
        let ack = Instant::now();
        let mut latest = sent;
        // Collect the event time before timing any downloads or local work.
        for (i, watch) in pending.into_iter().enumerate() {
            let at = watch.expect(Ok(true));
            assert!(at >= sent && at.saturating_duration_since(ack) < Duration::from_secs(3));
            latest = latest.max(at);
            println!(
                "listener={} notification={:?}",
                i + 1,
                at.duration_since(sent)
            );
        }
        println!(
            "idle={idle:?} listeners={} last_notice={:?} {stats:?}",
            clients.len(),
            latest.duration_since(sent)
        );
        for client in clients {
            let stats = client.exchange().unwrap();
            assert!(stats.downloaded > 0 && stats.uploaded == 0);
            client.apply();
            assert_eq!(client.file.store.public_title(&self.one), Some(text));
        }
    }

    fn offline(&mut self, control: &Path) {
        let waiting = self.b.wait();
        waiting.assert_pending();
        listener(control, "off");
        waiting.expect(Err(Error::Offline));
        self.a.edit(&self.one, "offline-A");
        self.b.edit(&self.two, "offline-B");
        for client in [&mut self.a, &mut self.b] {
            assert!(matches!(client.exchange(), Err(Error::Offline)));
            assert!(!client.cache.confirmed(&client.file.store));
            assert!(client.cache.cursor(&client.link).is_none());
        }
        listener(control, "on");
        let start = Instant::now();
        self.a.exchange().unwrap();
        self.b.exchange().unwrap();
        self.b.apply();
        self.b.exchange().unwrap();
        self.a.exchange().unwrap();
        self.a.apply();
        println!("offline reconvergence={:?}", start.elapsed());
        for client in [&self.a, &self.b] {
            assert_eq!(client.file.store.public_title(&self.one), Some("offline-A"));
            assert_eq!(client.file.store.public_title(&self.two), Some("offline-B"));
        }
        self.live("after reconnect");
    }

    fn switch_to(&mut self, next: &mut Self) {
        assert!(self.b.cache.cursor(&next.b.link).is_none());
        let old = self.b.wait();
        old.assert_pending();
        let switching = Instant::now();
        old.cancel.stop();
        assert!(old.cancel.stopped());
        old.expect(Err(Error::Cancelled));
        assert!(
            switching.elapsed() < Duration::from_secs(3),
            "cancel blocked on server timeout"
        );
        println!("cancel on switch={:?}", switching.elapsed());

        // An update to the old project must neither wake the new watcher
        // nor enter the active map. Returning must catch the missed event.
        let new = next.b.wait();
        new.assert_pending();
        self.a.edit(&self.one, "while away");
        self.a.exchange().unwrap();
        new.assert_pending();
        next.a.edit(&next.one, "new project");
        let sent = Instant::now();
        next.a.exchange().unwrap();
        next.b.receive(new, sent, "switched");
        assert_eq!(
            next.b.file.store.public_title(&next.one),
            Some("new project")
        );
        assert_eq!(next.b.file.store.public_title(&self.one), None);
        assert_ne!(
            self.b.file.store.public_title(&self.one),
            Some("while away")
        );
        let start = Instant::now();
        let pending = self.b.wait();
        self.b.receive(pending, start, "catch-up");
        assert_eq!(
            self.b.file.store.public_title(&self.one),
            Some("while away")
        );
        assert_eq!(self.b.file.store.public_title(&next.one), None);
    }

    fn extend_history(&mut self, revisions: usize) {
        for i in 1..=revisions {
            self.a.edit(&self.one, &format!("History {i}"));
        }
        let sent = self.a.exchange().unwrap();
        let got = self.b.exchange().unwrap();
        self.b.apply();
        let count = self
            .b
            .file
            .store
            .server_files()
            .unwrap()
            .list()
            .unwrap()
            .iter()
            .filter(|p| p.contains("/revisions/"))
            .count();
        assert!(count >= revisions);
        assert_eq!(
            self.b.file.store.public_title(&self.one).unwrap(),
            format!("History {revisions}")
        );
        println!("seeded {revisions} edits ({count} revisions) {sent:?} {got:?}");
    }

    fn reopen(&mut self) {
        let start = Instant::now();
        let link = self.b.project.open().unwrap().unwrap();
        let lookup = start.elapsed();
        assert_eq!(link, self.b.link);
        let file = Store::open(link.path(), self.password).unwrap();
        let opened = start.elapsed();
        self.b.file = file;
        self.b.cache = Cache::default();
        let stats = self.b.exchange().unwrap();
        self.b.apply();
        let total = start.elapsed();
        assert_eq!(stats.sent + stats.received, 0);
        assert_eq!(
            self.b.file.store.public_title(&self.one),
            self.a.file.store.public_title(&self.one)
        );
        println!(
            "switch encrypted={}: lookup={lookup:?} open={:?} first_sync={:?} total={total:?}",
            self.password.is_some(),
            opened - lookup,
            total - opened
        );
    }
}

#[test]
#[ignore = "requires a fresh loopback server from tools/server-test.ps1"]
fn notifications_two_clients() {
    let control = PathBuf::from(env::var_os("VIDERON_SERVER_CONTROL").unwrap());
    assert_eq!(control.file_name().unwrap(), "command");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/server-test");
    assert_eq!(
        control
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .canonicalize()
            .unwrap(),
        fixtures.canonicalize().unwrap()
    );
    let url = env::var("VIDERON_SERVER_URL").unwrap();
    let socket = url
        .strip_prefix("https://")
        .unwrap()
        .parse::<std::net::SocketAddr>()
        .unwrap();
    assert!(socket.ip().is_loopback() && socket.port() != 0);
    let password = zeroize::Zeroizing::new(env::var("VIDERON_SERVER_PASSWORD").unwrap());
    let first = tempdir().unwrap();
    let second = tempdir().unwrap();
    let login = |dir: &Path| {
        let conn = sync_server::login(dir, &url, &password, false, None).unwrap();
        assert_eq!(conn.tls.pin, env::var("VIDERON_SERVER_PIN").unwrap());
        assert_eq!(conn.projects.len(), 2);
        assert!(conn.projects[0].id.is_empty());
        assert!(!conn.projects[1].id.is_empty());
        conn
    };
    let ca = login(first.path());
    let cb = login(second.path());
    let a = (first.path(), &ca.access);
    let b = (second.path(), &cb.access);
    let n: usize = env::var("VD_PROJECT_SIZE").map_or(8, |n| n.parse().unwrap());
    assert!((2..=10_000).contains(&n));
    let mut plain = Pair::new(a, b, &ca.projects[0].id, n);
    let mut sealed = Pair::new(a, b, &ca.projects[1].id, 2);
    if let Ok(count) = env::var("VD_EVENT_LISTENERS") {
        let n = count.parse::<usize>().unwrap();
        assert!((2..=4).contains(&n));
        let dirs: Vec<_> = (1..n).map(|_| tempdir().unwrap()).collect();
        let mut ids = std::collections::HashSet::new();
        ids.insert(ca.access.device_id().to_owned());
        ids.insert(cb.access.device_id().to_owned());
        let mut peers = Vec::new();
        for dir in &dirs {
            let conn = login(dir.path());
            ids.insert(conn.access.device_id().to_owned());
            let project = Project::new(
                dir.path(),
                &conn.access,
                sealed.b.link.id(),
                Cancel::default(),
            );
            let link = project.open().unwrap().unwrap();
            peers.push(Client::open(project, link, sealed.password));
        }
        assert!(!ids.contains("") && ids.len() == n + 1);
        let devices = ca.access.list_devices(first.path()).unwrap();
        assert!(ids.iter().all(|id| devices.iter().any(|d| d.id == *id)));
        sealed.idle_and_notify(&mut peers);
    }
    if env::var("VD_EVENT_HEARTBEAT").as_deref() == Ok("1") {
        let start = Instant::now();
        plain.b.wait().expect(Ok(false));
        println!("idle heartbeat={:?}", start.elapsed());
        assert!(start.elapsed() >= Duration::from_secs(24));
    }
    for pair in [&mut plain, &mut sealed] {
        println!("live encrypted={}", pair.password.is_some());
        pair.live("first event");
        pair.offline(&control);
    }
    plain.switch_to(&mut sealed);
    let history = env::var("VD_EVENT_HISTORY").map_or(0, |n| n.parse::<usize>().unwrap());
    assert!(history <= 1000);
    if history > 0 {
        sealed.extend_history(history);
    }
    for _ in 0..if history > 0 { 3 } else { 1 } {
        plain.reopen();
        sealed.reopen();
    }
}
