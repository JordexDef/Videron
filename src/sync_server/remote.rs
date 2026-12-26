//! Project-scoped Videron Sync v1 operations. Paths are generated only from
//! validated identifiers. A delta never mutates the last acknowledged index.
use super::{
    Access, Error,
    address::Prefs,
    wire::{self, Channel},
};
use crate::legacy_history::{ENVELOPE_SIZE, valid_id};
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, Visitor},
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fmt,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use ureq::{RequestBuilder, typestate::WithoutBody};
use zeroize::Zeroizing;

pub(super) mod audit;
mod backups;
pub(super) mod batch;
pub(super) mod delta;
mod protection;
mod window;

const PAGE: usize = 2048;
const INDEX_BYTES: usize = 32 << 20; // also supports older, unpaged servers
pub(crate) const MAX_RECORDS: usize = 1_000_000;
type Files = BTreeMap<String, String>;

#[derive(Clone, Debug)]
pub struct Manifest {
    pub cursor: String,
    pub index_cursor: String,
    pub lineage: String,
    pub previous_lineage: String,
    pub project_name: Option<String>,
    pub main: String,
    pub files: Files,
    pub(super) batched: bool,
    pub(super) revision_delta: bool,
    pub(super) layout_delta: bool,
    pub(super) windows: bool,
    pub(super) window: String,
    // Salt cache identity with the credential fingerprint and project ID.
    // Never use a cursor from a different grant, origin or server.
    scope: [u8; 32],
}

/// Stops the current long poll or a dedicated backup request.
/// Allocate a fresh handle after stop(). The shutdown also reaches the TCP
/// socket underneath the WebSocket and both layers of TLS.
#[derive(Clone, Default)]
pub struct EventCancel(Arc<Mutex<EventState>>);

#[derive(Default)]
enum EventState {
    #[default]
    Idle,
    Waiting(ureq::Agent),
    Stopped,
}

impl EventCancel {
    pub fn stopped(&self) -> bool {
        matches!(*self.0.lock().unwrap(), EventState::Stopped)
    }

    pub fn stop(&self) {
        let before = std::mem::replace(&mut *self.0.lock().unwrap(), EventState::Stopped);
        if let EventState::Waiting(client) = before {
            client.shutdown();
        }
    }

    fn run<T>(
        &self,
        client: &ureq::Agent,
        wait: impl FnOnce() -> Result<T, Error>,
    ) -> Result<T, Error> {
        {
            let mut state = self.0.lock().unwrap();
            match *state {
                EventState::Stopped => return Err(Error::Cancelled),
                EventState::Waiting(_) => return Err(Error::Changed),
                EventState::Idle => *state = EventState::Waiting(client.clone()),
            }
        }
        let result = wait();
        // A shutdown may surface as an EOF, TLS error, or a concurrent
        // successful read. Never report a cancelled wait as an offline peer.
        let mut state = self.0.lock().unwrap();
        if matches!(*state, EventState::Stopped) {
            return Err(Error::Cancelled);
        }
        *state = EventState::Idle;
        result
    }
}

fn one<'a>(h: &'a ureq::http::HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = h.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

fn event_changed(bytes: &[u8], since: &str) -> Result<bool, Error> {
    #[derive(Deserialize)]
    struct Event {
        cursor: String,
    }
    let event: Event = serde_json::from_slice(bytes).map_err(|_| Error::Protocol)?;
    if event.cursor.trim().is_empty()
        || event.cursor.len() > 128
        || event.cursor.chars().any(char::is_control)
    {
        return Err(Error::Protocol);
    }
    Ok(event.cursor != since)
}

pub struct Remote {
    project: String,
    prefix: String,
    access: Access,
    channel: Channel,
    strict: bool,
    window: Mutex<String>,
    scope: [u8; 32],
}

impl Remote {
    pub fn new(dir: &Path, access: &Access, project: &str) -> Result<Self, Error> {
        if !project.is_empty() && !valid_id(project) {
            return Err(Error::Space);
        }
        let (_, strict) = Prefs::configured(dir, access.origin()).map_err(|_| Error::Settings)?;
        let channel = Channel::new(
            &access.endpoint,
            Some(access.pin.clone()),
            strict,
            Duration::from_secs(90),
        );
        let mut prefix = format!("{}/v1/", access.origin());
        if !project.is_empty() {
            prefix.push_str(&format!("projects/{project}/"));
        }
        let scope = Sha256::new()
            .chain_update(prefix.as_bytes())
            .chain_update(access.pin.as_bytes())
            .chain_update(access.token.as_bytes())
            .finalize()
            .into();
        Ok(Self {
            project: project.into(),
            prefix,
            access: access.clone(),
            channel,
            strict,
            window: Mutex::default(),
            scope,
        })
    }

    fn authorize<T>(&self, req: RequestBuilder<T>) -> Result<RequestBuilder<T>, Error> {
        let mut req = wire::authorize(req, &self.access.token)?.header("X-Videron-Window", "1");
        let version = self.window.lock().map_err(|_| Error::Local)?;
        if !version.is_empty() {
            req = req.header("X-Videron-Window-Version", version.as_str());
        }
        Ok(if self.project.is_empty() {
            req
        } else {
            req.header("X-Videron-Project", self.project.as_str())
        })
    }

    fn response(
        &self,
        mut res: ureq::http::Response<ureq::Body>,
        put: bool,
        limit: usize,
    ) -> Result<Zeroizing<Vec<u8>>, Error> {
        match res.status().as_u16() {
            204 if put => {}
            200 => {}
            401 | 403 => return Err(Error::Auth),
            404 => return Err(Error::Missing),
            410 => return Err(wire::gone(res.headers(), &self.project)),
            409 if put => return Err(Error::Space),
            409 | 412 => return Err(Error::Changed),
            429 => return Err(Error::Rate),
            500..=599 => return Err(Error::Offline),
            _ => return Err(Error::Protocol),
        }
        if !wire::project_matches(res.headers(), &self.project) {
            return Err(Error::Protocol);
        }
        let bytes = res
            .body_mut()
            .with_config()
            .limit(limit as u64)
            .read_to_vec()
            .map_err(|err| match err {
                ureq::Error::BodyExceedsLimit(_) => Error::Protocol,
                _ => Error::Offline,
            })?;
        Ok(Zeroizing::new(bytes))
    }

    fn get_response(
        &self,
        build: impl Fn() -> RequestBuilder<WithoutBody>,
    ) -> Result<ureq::http::Response<ureq::Body>, Error> {
        // A socket may close after ureq's idle probe but before the response.
        // Retry only a read that got disconnected before the response headers.
        // A PUT with an unknown outcome always requires a fresh index instead.
        let mut reply = self.authorize(build())?.call();
        if matches!(&reply, Err(ureq::Error::Io(e)) if disconnected(e.kind())) {
            reply = self
                .authorize(build())?
                .config()
                .max_idle_age(Duration::ZERO)
                .build()
                .call();
        }
        reply.map_err(|err| self.channel.failure(err))
    }

    fn get(
        &self,
        build: impl Fn() -> RequestBuilder<WithoutBody>,
        limit: usize,
    ) -> Result<Zeroizing<Vec<u8>>, Error> {
        self.response(self.get_response(build)?, false, limit)
    }

    /// Wait for a hint against the *event* cursor of the last applied
    /// manifest. Only the next successful index refresh advances that cursor.
    /// A normal 25 s heartbeat returns false. Callers must back off after a
    /// premature heartbeat or when events are unavailable (Error::Missing).
    pub fn wait_change(&self, since: &str, cancel: &EventCancel) -> Result<bool, Error> {
        if cancel.stopped() {
            return Err(Error::Cancelled);
        }
        if since.len() > 128 || since.chars().any(char::is_control) {
            return Err(Error::Protocol);
        }
        // A separate pool scopes shutdown to this wait. DNS and a TCP
        // connect cannot be interrupted by shutdown, so bound both as well.
        let channel = Channel::new(
            &self.access.endpoint,
            Some(self.access.pin.clone()),
            self.strict,
            Duration::from_secs(35),
        );
        cancel.run(&channel.client, || {
            let req = channel
                .client
                .get(format!("{}events", self.prefix))
                .query("since", since)
                .config()
                .timeout_resolve(Some(Duration::from_secs(3)))
                .timeout_connect(Some(Duration::from_secs(4)))
                .build();
            let reply = self
                .authorize(req)?
                .call()
                .map_err(|err| channel.failure(err))?;
            if matches!(reply.status().as_u16(), 405 | 501) {
                return Err(Error::Missing);
            }
            event_changed(&self.response(reply, false, 4096)?, since)
        })
    }

    fn index_request(&self, snapshot: &str, offset: usize) -> RequestBuilder<WithoutBody> {
        let mut req = self
            .channel
            .client
            .get(format!("{}index?limit={PAGE}", self.prefix))
            .header("X-Videron-Catalog-Version", "2")
            .config()
            .timeout_global(Some(Duration::from_secs(15)))
            .build();
        if !snapshot.is_empty() {
            req = req
                .query("snapshot", snapshot)
                .query("offset", offset.to_string());
        }
        req
    }

    fn page(&self, since: &str, snapshot: &str, offset: usize) -> Result<Page, Error> {
        let reply = self.get_response(|| {
            let req = self.index_request(snapshot, offset);
            if since.is_empty() {
                req
            } else {
                req.query("since", since)
            }
        })?;
        let supports = |name| one(reply.headers(), name) == Some("1");
        let batched = supports("X-Videron-Batch");
        let revision_delta = supports("X-Videron-Delta");
        let layout_delta = batched && supports("X-Videron-Layout");
        let windows = supports("X-Videron-Window");
        let bytes = self.response(reply, false, INDEX_BYTES)?;
        let mut page = Page::parse(&bytes, since, self.project.is_empty())?;
        page.batched = batched;
        page.revision_delta = revision_delta;
        page.layout_delta = layout_delta;
        page.windows = windows;
        if !page.window.is_empty() && (!windows || !valid_id(&page.window)) {
            return Err(Error::Protocol);
        }
        Ok(page)
    }

    fn snapshot(&self, since: &str) -> Result<Page, Error> {
        let mut first = self.page(since, "", 0)?;
        if first.offset != 0 {
            return Err(Error::Protocol);
        }
        while first.files.len() < first.page_total {
            let part = self.page(&first.base, &first.index_cursor, first.files.len())?;
            first.extend(part)?;
        }
        Ok(first)
    }

    fn refresh(&self, since: Option<&Manifest>) -> Result<Option<Manifest>, Error> {
        let cached = since.filter(|m| m.scope == self.scope && !m.index_cursor.is_empty());
        let index = cached.map_or("", |m| m.index_cursor.as_str());
        // A restart between pages invalidates the epoch. Discard the incomplete
        // map and retry once without a cursor, never mixing snapshots.
        let page = match self.snapshot(index) {
            Err(Error::Changed) => self.snapshot("")?,
            result => result?,
        };
        page.merge(self.scope, cached)
    }

    pub fn manifest(&self, since: Option<&Manifest>) -> Result<Manifest, Error> {
        match self.refresh(since)? {
            Some(m) => Ok(m),
            None => since.cloned().ok_or(Error::Protocol),
        }
    }

    /// Avoid re-cloning an entire file index on an idle poll.
    pub fn manifest_if_changed(&self, since: &Manifest) -> Result<Option<Manifest>, Error> {
        self.refresh(Some(since))
    }

    /// The empty path denotes the bootstrap document. Verify bytes before
    /// exposing them to a staging directory or the active working copy.
    pub fn download(&self, path: &str, expected: &str) -> Result<Zeroizing<Vec<u8>>, Error> {
        if !valid_id(expected) {
            return Err(Error::Protocol);
        }
        if !path.is_empty() {
            record_lineage(path)?;
        }
        let raw = self.get(
            || {
                if path.is_empty() {
                    self.channel.client.get(format!("{}main", self.prefix))
                } else {
                    self.channel
                        .client
                        .get(format!("{}file", self.prefix))
                        .query("path", path)
                }
            },
            ENVELOPE_SIZE,
        )?;
        if !digest_matches(&raw, expected) {
            return Err(Error::Corrupt);
        }
        Ok(raw)
    }

    /// The encrypted bootstrap does not expose a lineage. Supply the verified
    /// lineage separately and never PUT without the create-only precondition.
    pub fn upload_main(&self, lineage: &str, data: &[u8]) -> Result<(), Error> {
        self.put("", lineage, data)
    }
    pub fn upload(&self, path: &str, data: &[u8]) -> Result<(), Error> {
        self.put(path, record_lineage(path)?, data)
    }
    fn put(&self, path: &str, lineage: &str, data: &[u8]) -> Result<(), Error> {
        if !valid_id(lineage) || data.is_empty() || data.len() > ENVELOPE_SIZE {
            return Err(Error::Local);
        }
        let req = if path.is_empty() {
            self.channel.client.put(format!("{}main", self.prefix))
        } else {
            self.channel
                .client
                .put(format!("{}file", self.prefix))
                .query("path", path)
        };
        let response = self
            .authorize(req)?
            .header("If-None-Match", "*")
            .header("X-Videron-Lineage", lineage)
            .content_type("application/octet-stream")
            .send(data);
        self.response(
            response.map_err(|err| self.channel.failure(err))?,
            true,
            8192,
        )?;
        Ok(())
    }
}

fn disconnected(kind: std::io::ErrorKind) -> bool {
    use std::io::ErrorKind::*;
    matches!(
        kind,
        UnexpectedEof | ConnectionReset | BrokenPipe | ConnectionAborted | NotConnected
    )
}

pub(super) fn digest_matches(data: &[u8], expected: &str) -> bool {
    valid_id(expected)
        && Sha256::digest(data)
            .iter()
            .zip(expected.as_bytes().chunks_exact(2))
            .all(|(&b, hex)| {
                const DIGITS: &[u8] = b"0123456789abcdef";
                hex == [DIGITS[usize::from(b >> 4)], DIGITS[usize::from(b & 15)]]
            })
}

fn record_lineage(path: &str) -> Result<&str, Error> {
    let mut parts = path.split('/');
    match (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) {
        (Some(".videron-sync"), Some(lineage), Some("objects" | "revisions"), Some(name), None)
            if valid_id(lineage) && name.strip_suffix(".json").is_some_and(valid_id) =>
        {
            Ok(lineage)
        }
        _ => Err(Error::Protocol),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    #[serde(skip)]
    batched: bool,
    #[serde(skip)]
    revision_delta: bool,
    #[serde(skip)]
    layout_delta: bool,
    #[serde(skip)]
    windows: bool,
    #[serde(default)]
    window: String,
    #[serde(default)]
    removed: Vec<String>,
    cursor: String,
    #[serde(default)]
    index_cursor: String,
    #[serde(default)]
    base: String,
    #[serde(default)]
    summary: bool,
    #[serde(default)]
    page_total: usize,
    #[serde(default)]
    offset: usize,
    main: String,
    lineage: String,
    #[serde(default)]
    previous_lineage: String,
    project_name: Option<String>,
    #[serde(deserialize_with = "unique_files")]
    files: Files,
}

fn unique_files<'de, D: Deserializer<'de>>(d: D) -> Result<Files, D::Error> {
    struct FileMap;
    impl<'de> Visitor<'de> for FileMap {
        type Value = Files;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a map of unique immutable records")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Files, A::Error> {
            let mut files = Files::new();
            while let Some((path, digest)) = map.next_entry::<String, String>()? {
                if files.len() >= MAX_RECORDS
                    || !valid_id(&digest)
                    || files.insert(path, digest).is_some()
                {
                    return Err(de::Error::custom("invalid file map"));
                }
            }
            Ok(files)
        }
    }
    d.deserialize_map(FileMap)
}

impl Page {
    fn parse(bytes: &[u8], since: &str, default_project: bool) -> Result<Self, Error> {
        let p: Self = serde_json::from_slice(bytes).map_err(|_| Error::Protocol)?;
        p.validate(since, default_project, p.files.len())?;
        Ok(p)
    }

    fn validate(&self, since: &str, default_project: bool, entries: usize) -> Result<(), Error> {
        let p = self;
        if (!p.removed.is_empty()
            && (p.base.is_empty() || p.window.is_empty() || p.removed.len() > 1024))
            || p.summary
            || p.cursor.is_empty()
            || p.cursor.len() > 128
            || p.index_cursor.len() > 128
            || (!p.base.is_empty() && (p.base != since || p.index_cursor.is_empty()))
            || (p.page_total == 0 && p.offset != 0)
            || (p.page_total != 0
                && (p.index_cursor.is_empty()
                    || p.page_total > MAX_RECORDS
                    || p.offset >= p.page_total
                    || entries == 0
                    || entries > PAGE.min(p.page_total - p.offset)))
            || (!p.previous_lineage.is_empty()
                && (!valid_id(&p.previous_lineage)
                    || p.lineage.is_empty()
                    || p.lineage == p.previous_lineage))
        {
            return Err(Error::Protocol);
        }
        if let Some(name) = &p.project_name
            && (name.is_empty() && !default_project
                || name.trim() != name
                || name.chars().count() > 80
                || name.chars().any(char::is_control))
        {
            return Err(Error::Protocol);
        }
        if p.lineage.is_empty() && p.main.is_empty() && entries == 0 {
            return Ok(());
        }
        if !valid_id(&p.lineage)
            || !valid_id(&p.main)
            || p.files
                .keys()
                .any(|path| record_lineage(path) != Ok(p.lineage.as_str()))
        {
            return Err(Error::Protocol);
        }
        Ok(())
    }

    fn extend(&mut self, part: Self) -> Result<(), Error> {
        // Keep the first event cursor. Concurrent pushes are appended beyond the
        // frozen index and should wake the next poll even if they land mid-page.
        if self.window != part.window
            || !part.removed.is_empty()
            || self.windows != part.windows
            || self.index_cursor != part.index_cursor
            || self.lineage != part.lineage
            || self.main != part.main
            || part.page_total == 0
        {
            return Err(Error::Changed);
        }
        if self.base != part.base
            || self.files.len() != part.offset
            || self.page_total != part.page_total
        {
            return Err(Error::Protocol);
        }
        self.batched &= part.batched;
        self.revision_delta &= part.revision_delta;
        self.layout_delta &= part.layout_delta;
        for (path, digest) in part.files {
            if self.files.insert(path, digest).is_some() {
                return Err(Error::Protocol);
            }
        }
        Ok(())
    }

    fn merge(
        mut self,
        scope: [u8; 32],
        cached: Option<&Manifest>,
    ) -> Result<Option<Manifest>, Error> {
        if !self.base.is_empty() {
            let old = cached.ok_or(Error::Protocol)?;
            if old.scope != scope
                || old.index_cursor != self.base
                || old.lineage != self.lineage && !old.lineage.is_empty()
            {
                return Err(Error::Protocol);
            }
            if self.files.is_empty()
                && self.index_cursor == old.index_cursor
                && self.cursor == old.cursor
                && self.main == old.main
                && self.lineage == old.lineage
                && self.previous_lineage == old.previous_lineage
                && self.project_name == old.project_name
                && self.batched == old.batched
                && self.windows == old.windows
                && self.window == old.window
                && self.removed.is_empty()
                && self.revision_delta == old.revision_delta
                && self.layout_delta == old.layout_delta
            {
                return Ok(None);
            }
            let mut files = old.files.clone();
            for name in self.removed {
                if files.remove(&name).is_none() {
                    return Err(Error::Changed);
                }
            }
            for (path, digest) in self.files {
                if files.len() >= MAX_RECORDS || files.insert(path, digest).is_some() {
                    return Err(Error::Protocol);
                }
            }
            self.files = files;
        }
        Ok(Some(Manifest {
            scope,
            cursor: self.cursor,
            index_cursor: self.index_cursor,
            main: self.main,
            lineage: self.lineage,
            previous_lineage: self.previous_lineage,
            files: self.files,
            batched: self.batched,
            revision_delta: self.revision_delta,
            layout_delta: self.layout_delta,
            window: self.window,
            windows: self.windows,
            project_name: self.project_name,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn event_hint_requires_one_bounded_cursor() {
        assert_eq!(event_changed(br#"{"cursor":"old"}"#, "old"), Ok(false));
        assert_eq!(event_changed(br#"{"cursor":"new"}"#, "old"), Ok(true));
        for invalid in [
            "{}",
            r#"{"cursor":""}"#,
            r#"{"cursor":"x","cursor":"y"}"#,
            r#"{"cursor":"\n"}"#,
            r#"{"cursor":7}"#,
            &json!({"cursor":"a".repeat(129)}).to_string(),
        ] {
            assert_eq!(
                event_changed(invalid.as_bytes(), "old"),
                Err(Error::Protocol)
            );
        }
    }

    #[test]
    fn stopping_wait_wins_even_with_completed_response() {
        let cancel = EventCancel::default();
        let other = cancel.clone();
        let client = ureq::Agent::new_with_defaults();
        let result = cancel.run(&client, || {
            assert_eq!(
                other.run::<bool>(&client, || panic!("duplicate request")),
                Err(Error::Changed)
            );
            other.stop();
            Ok(true)
        });
        assert_eq!(result, Err(Error::Cancelled));
        assert!(cancel.stopped());
        cancel.stop();
        assert_eq!(
            cancel.run::<bool>(&client, || panic!("already stopped")),
            Err(Error::Cancelled)
        );
    }

    #[test]
    #[ignore = "requires tools/server-test.ps1 -Tunnel"]
    fn go_event_wait() {
        use crate::sync_server::login;
        use std::{env, thread, time::Instant};

        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let password = Zeroizing::new(env::var("VIDERON_SERVER_PASSWORD").unwrap());
        for route in ["VIDERON_SERVER_URL", "VIDERON_SERVER_TUNNEL_URL"] {
            let origin = env::var(route).unwrap();
            assert!(origin.starts_with("https://127.0.0.1:"));
            let conn = login(dir, &origin, &password, false, None).unwrap();
            assert_eq!(conn.access.tunnel(), route == "VIDERON_SERVER_TUNNEL_URL");
            for project in &conn.projects {
                let remote = Remote::new(dir, &conn.access, &project.id).unwrap();
                let cursor = remote.manifest(None).unwrap().cursor;
                let cancel = EventCancel::default();
                assert_eq!(remote.wait_change("obsolete", &cancel), Ok(true));
                thread::scope(|s| {
                    let waiter = s.spawn(|| remote.wait_change(&cursor, &cancel));
                    thread::sleep(Duration::from_millis(150));
                    assert!(!waiter.is_finished());
                    let start = Instant::now();
                    cancel.stop();
                    assert_eq!(waiter.join().unwrap(), Err(Error::Cancelled));
                    assert!(start.elapsed() < Duration::from_secs(2));
                });
                assert_eq!(remote.wait_change(&cursor, &cancel), Err(Error::Cancelled));
                assert_eq!(remote.manifest(None).unwrap().cursor, cursor);
            }
        }
    }

    fn path(n: usize) -> String {
        format!(".videron-sync/{}/objects/{n:064x}.json", "a".repeat(64))
    }
    fn page(start: usize, count: usize, base: &str, offset: usize, total: usize) -> Page {
        let files = (start..start + count)
            .map(|n| (path(n), "e".repeat(64)))
            .collect::<Files>();
        let raw = json!({
            "lineage":"a".repeat(64),"main":"f".repeat(64),"cursor":"first-event",
            "indexCursor":"epoch.3","files":files,"base":base,"offset":offset,"pageTotal":total
        });
        Page::parse(&serde_json::to_vec(&raw).unwrap(), base, false).unwrap()
    }
    #[test]
    fn rejects_invalid_ids_paths_digests_and_ambiguous_files() {
        let id = "a".repeat(64);
        let path = path(1);
        assert_eq!(record_lineage(&path), Ok(id.as_str()));
        for invalid in [
            path.replace("/objects/", "/../"),
            path.replace('/', "\\"),
            format!("/{path}"),
            format!("{path}?a=2"),
            path.replace("0000", "0%2f"),
        ] {
            assert_eq!(record_lineage(&invalid), Err(Error::Protocol));
        }
        let raw = format!(
            r#"{{"lineage":"{id}","main":"{id}","cursor":"ok","files":{{"{path}":"{id}"}}}}"#
        );
        assert!(Page::parse(raw.as_bytes(), "", true).is_ok());
        for malformed in [
            raw.replace(&path, &format!(r#"{path}":"{id}","{path}"#)),
            raw.replace(&path, &path.replace(&id, &"b".repeat(64))),
            raw.replace(&path, &format!("../{path}")),
        ] {
            assert!(matches!(
                Page::parse(malformed.as_bytes(), "", true),
                Err(Error::Protocol)
            ));
        }
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(digest_matches(b"abc", expected));
        assert!(!digest_matches(b"abcd", expected));
        assert!(!digest_matches(b"abc", &expected[..62]));
    }

    #[test]
    fn paged_snapshot_preserves_first_event_and_rejects_conflicting_parts() {
        let mut first = page(0, 2, "", 0, 3);
        let mut last = page(2, 1, "", 2, 3);
        last.cursor = "new-event".into();
        first.extend(last).unwrap();
        assert_eq!(first.cursor, "first-event");
        assert_eq!(first.files.len(), 3);
        let mut restarted = page(2, 1, "", 2, 3);
        restarted.index_cursor = "next.3".into();
        assert_eq!(page(0, 2, "", 0, 3).extend(restarted), Err(Error::Changed));
        for part in [
            page(1, 1, "", 2, 3),
            page(2, 1, "", 1, 3),
            page(2, 1, "", 2, 4),
            page(2, 1, "other", 2, 3),
        ] {
            assert_eq!(page(0, 2, "", 0, 3).extend(part), Err(Error::Protocol));
        }
    }

    #[test]
    fn incremental_cache_requires_same_grant_project_and_epoch() {
        let key = [1; 32];
        let cached = page(0, 3, "", 0, 0).merge(key, None).unwrap().unwrap();
        let delta = || page(3, 0, "epoch.3", 0, 0);
        assert!(delta().merge(key, Some(&cached)).unwrap().is_none());
        assert_eq!(
            delta().merge([2; 32], Some(&cached)).unwrap_err(),
            Error::Protocol
        );
        assert_eq!(
            page(3, 0, "other.3", 0, 0)
                .merge(key, Some(&cached))
                .unwrap_err(),
            Error::Protocol
        );
        let mut changed = page(2, 1, "epoch.3", 0, 0);
        changed.files.insert(path(2), "a".repeat(64));
        assert_eq!(
            changed.merge(key, Some(&cached)).unwrap_err(),
            Error::Protocol
        );
        let mut fresh = page(3, 1, "epoch.3", 0, 0);
        fresh.index_cursor = "epoch.4".into();
        let new = fresh.merge(key, Some(&cached)).unwrap().unwrap();
        assert_eq!(new.files.len(), 4);
        assert_eq!(cached.files.len(), 3);
        assert_eq!(cached.files[&path(2)], "e".repeat(64));
        let mut full = page(4, 1, "", 0, 0);
        full.index_cursor = "next.1".into();
        assert_eq!(
            full.merge(key, Some(&cached)).unwrap().unwrap().files.len(),
            1
        );
    }
}
