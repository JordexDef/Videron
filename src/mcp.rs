//! Device pairing and short-lived note grants. The stdio helper never opens a library.
pub mod clients;
mod link;
mod protocol;

use crate::storage::Store;
use base64::prelude::*;
use protocol::{Call, Tool};
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc,
};
use std::time::Duration;
use zeroize::Zeroizing;

const ACP_PREFIX: &str = "acp-";
const ACP_ACCESS_ENV: &str = "VIDERON_AGENT_ACCESS";
const REVOKED: &str = "Access ended. Ask the user to share a note in Videron.";
const INVALID: &str = "Invalid continuation. Start again at offset 0 with the current scope.";
const STALE: &str = "Note unavailable or changed. Request it again in Videron.";
const INIT: &str = "Не удалось открыть доступ к заметке.";

fn home() -> Result<PathBuf, &'static str> {
    #[cfg(feature = "screenshots")]
    if let Some(dir) = std::env::var_os("VIDERON_LIBRARY_FIXTURE").map(PathBuf::from)
        && dir.is_absolute()
        && dir
            .file_name()
            .is_some_and(|s| s.to_string_lossy().starts_with("vd-library-test-"))
    {
        return Ok(dir.join("mcp"));
    }
    Ok(crate::idle::config_dir()?.join("mcp"))
}

pub fn stdio() -> Result<(), &'static str> {
    let dir = home()?;
    let id = std::env::var(clients::CLIENT_ENV).map_err(|_| REVOKED)?;
    let key = Zeroizing::new(std::env::var(clients::KEY_ENV).map_err(|_| REVOKED)?);
    // ACP adapters start a fresh helper on every run. Only advertise that
    // run's tools. A saved client may outlive many grants, so its list stays
    // stable. An environment variable never authorizes a request.
    let advertise_tasks = if id
        .strip_prefix(ACP_PREFIX)
        .is_some_and(|token| token.len() == 24)
    {
        std::env::var(ACP_ACCESS_ENV).as_deref() == Ok("tasks")
    } else {
        true
    };
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let mut line = Vec::new();
    const MAX: u64 = 384 * 1024;
    loop {
        line.clear();
        let size = input
            .by_ref()
            .take(MAX + 1)
            .read_until(b'\n', &mut line)
            .map_err(|_| REVOKED)?;
        if size == 0 {
            return Ok(());
        }
        if size as u64 > MAX {
            return Err(REVOKED);
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let reply = protocol::relay(&line, advertise_tasks, || {
            link::forward(&dir, &id, &key, &line)
        });
        if !reply.is_empty() {
            output
                .write_all(&reply)
                .and_then(|_| output.write_all(b"\n"))
                .and_then(|_| output.flush())
                .map_err(|_| REVOKED)?;
        }
    }
}

type Answer = Result<Value, &'static str>;
type Valid = Arc<dyn Fn() -> bool + Send + Sync>;
pub struct Query {
    call: Call,
    valid: Valid,
    deadline: std::time::Instant,
    reply: mpsc::SyncSender<Answer>,
}

impl Query {
    pub fn writes(&self) -> bool {
        self.call.edit.is_some()
    }
    // Called on the worker, again immediately before atomic replacement.
    pub fn check(&self) -> Result<(), &'static str> {
        if self.deadline > std::time::Instant::now() && (self.valid)() {
            Ok(())
        } else {
            Err(REVOKED)
        }
    }
    pub fn finish(self, result: Answer) {
        let _ = self.reply.send(result);
    }
    pub fn cancel(self) {
        self.finish(Err(STALE));
    }
}

pub struct Grant {
    live: Arc<AtomicBool>,
    _link: link::Link,
}

impl Drop for Grant {
    fn drop(&mut self) {
        self.live.store(false, Ordering::SeqCst);
    }
}

pub type Requests = async_channel::Receiver<Query>;

pub fn start(
    dir: &Path,
    id: &str,
    epoch: Arc<AtomicU64>,
    ticket: u64,
    write: bool,
) -> Result<(Grant, Requests, Reader), &'static str> {
    let key = clients::key(dir, id)?;
    // A second window can forget this registration. Revalidate it on
    // demand, including after a long export, without an idle polling loop.
    let registry = dir.to_owned();
    let client = id.to_owned();
    let expected = key.clone();
    let paired = move || {
        use subtle::ConstantTimeEq;
        clients::key(&registry, &client)
            .is_ok_and(|current| bool::from(current.as_bytes().ct_eq(expected.as_bytes())))
    };
    let (grant, rx, reader, _) = open(dir, id, &key, epoch, ticket, write, paired)?;
    Ok((grant, rx, reader))
}

/// One ACP run receives a fresh stdio endpoint. Only the public, signed
/// discovery record is published. Never serialize this value into a profile.
pub struct LocalServer {
    pub server: Value,
    pub secret: String,
    pub live: Valid,
}

pub fn temporary(
    dir: &Path,
    epoch: Arc<AtomicU64>,
    ticket: u64,
    write: bool,
) -> Result<(Grant, Requests, Reader, LocalServer), &'static str> {
    if epoch.load(Ordering::SeqCst) != ticket {
        return Err(REVOKED);
    }
    let command = std::env::current_exe().map_err(|_| INIT)?;
    let command = command.to_str().ok_or(INIT)?;
    let (_profile, _root, dir) = clients::directories(dir)?;
    // The prefix also keeps the ID outside the namespace of stored clients.
    let id = format!("{ACP_PREFIX}{}", clients::token::<18>()?);
    let mut secret = Zeroizing::new(clients::token::<32>()?);
    let (grant, rx, reader, live) = open(&dir, &id, &secret, epoch, ticket, write, || true)?;
    let server = json!({
        "name":"videron",
        "command":command,
        "args":[clients::PAIRED_ARG],
        "env":[
            {"name":clients::CLIENT_ENV,"value":id},
            {"name":clients::KEY_ENV,"value":secret.as_str()},
            {"name":ACP_ACCESS_ENV,"value":if write {"tasks"}else{"read"}}
        ]
    });
    let local = LocalServer {
        server,
        secret: std::mem::take(&mut *secret),
        live,
    };
    Ok((grant, rx, reader, local))
}

fn open(
    dir: &Path,
    id: &str,
    key: &str,
    epoch: Arc<AtomicU64>,
    ticket: u64,
    write: bool,
    recheck: impl Fn() -> bool + Send + Sync + 'static,
) -> Result<(Grant, Requests, Reader, Valid), &'static str> {
    let (tx, rx) = async_channel::bounded(8);
    let mut nonce = [0u8; 48];
    getrandom::fill(&mut nonce).map_err(|_| INIT)?;
    let reader = Reader {
        scope: BASE64_URL_SAFE_NO_PAD.encode(&nonce[..24]),
        listing: BASE64_URL_SAFE_NO_PAD.encode(&nonce[24..]),
        write,
        ..Default::default()
    };
    let live = Arc::new(AtomicBool::new(true));
    let active = live.clone();
    let valid = move || active.load(Ordering::SeqCst) && epoch.load(Ordering::SeqCst) == ticket;
    if !valid() {
        return Err(INIT);
    }
    // Reading the device registry can race a Windows lock or a UI revocation.
    let current: Valid = Arc::new(move || valid() && recheck() && valid());
    let alive = current.clone();
    let server = link::listen(dir, id, key, move |bytes| {
        if !current() {
            return Err(REVOKED);
        }
        let reply = protocol::rpc(bytes, write, |call| {
            let (send, recv) = mpsc::sync_channel(1);
            tx.try_send(Query {
                call,
                reply: send,
                valid: current.clone(),
                deadline: std::time::Instant::now() + Duration::from_secs(30),
            })
            .map_err(|_| "Videron is busy. Try again.")?;
            recv.recv_timeout(Duration::from_secs(30))
                .map_err(|_| REVOKED)?
        });
        if !current() {
            return Err(REVOKED);
        }
        Ok(reply)
    })?;
    let grant = Grant {
        live,
        _link: server,
    };
    if !alive() {
        return Err(REVOKED);
    }
    Ok((grant, rx, reader, alive))
}

// Only an unfinished Markdown page chain is retained, never the entire workspace.
// Keep a byte cursor as well as the public JS-compatible UTF-16 offset.
#[derive(Default)]
pub struct Reader {
    scope: String,
    listing: String,
    write: bool,
    text: Zeroizing<String>,
    byte: usize,
    offset: usize,
    task_offset: usize,
}

pub enum Response {
    Reply(Answer),
    Publish(crate::storage::TaskPlan),
}

impl Reader {
    pub fn prepare(
        &mut self,
        query: &Query,
        store: &Store,
        root: &str,
        layout: Option<crate::save_layout::Layout>,
    ) -> Response {
        if query.writes() {
            let Some(layout) = layout else {
                return Response::Reply(Err(INVALID));
            };
            match self.plan(query, store, root, layout) {
                Ok(Some(plan)) => return Response::Publish(plan),
                Err(e) => return Response::Reply(Err(e)),
                Ok(None) => {} // Already applied. Return current tasks without another save.
            }
        }
        Response::Reply(self.answer(query, store, root))
    }

    fn plan(
        &self,
        query: &Query,
        store: &Store,
        root: &str,
        layout: crate::save_layout::Layout,
    ) -> Result<Option<crate::storage::TaskPlan>, &'static str> {
        let edit = query.call.edit.as_ref().ok_or(INVALID)?;
        if !self.write || query.call.scope.as_deref() != Some(&self.scope) {
            return Err(
                "Read the current idea with read_idea first. Task access and its fresh scope are required.",
            );
        }
        query.check()?;
        store.plan_agent_tasks(layout, root, edit)
    }
    pub fn answer(&mut self, query: &Query, store: &Store, root: &str) -> Answer {
        let Call {
            tool,
            offset,
            scope,
            edit,
        } = &query.call;
        if edit.is_some() && (!self.write || scope.as_deref() != Some(&self.scope)) {
            return Err(INVALID);
        }
        if scope
            .as_ref()
            .is_some_and(|s| s != &self.scope && (*tool != Tool::Tasks || s != &self.listing))
            || (*offset != 0 && scope.is_none())
        {
            return Err(INVALID);
        }
        if !store.mcp_allowed(root) {
            return Err(STALE);
        }
        let mut page = match tool {
            Tool::Idea => {
                if *offset == 0 {
                    self.text = Zeroizing::new(store.mcp_idea(root).map_err(|_| STALE)?);
                    self.byte = 0;
                    self.offset = 0;
                }
                self.page(*offset)?
            }
            Tool::Tasks => {
                if *offset != 0 && *offset != self.task_offset {
                    return Err(INVALID);
                }
                let tasks = store.mcp_tasks(root).map_err(|_| STALE)?;
                let end = (*offset + 6).min(tasks.len());
                let slice = tasks.get(*offset..end).ok_or(INVALID)?;
                let next = (end < tasks.len()).then_some(end);
                self.task_offset = next.unwrap_or(0);
                json!({"tasks":slice,"total":tasks.len(),"nextOffset":next})
            }
        };
        // Listing tasks is never sufficient to acquire write authority.
        page["scope"] = json!(if *tool == Tool::Idea {
            &self.scope
        } else {
            &self.listing
        });
        page["access"] = json!(if self.write { "tasks" } else { "read" });
        Ok(page)
    }

    fn page(&mut self, offset: usize) -> Answer {
        if offset != self.offset {
            return Err(INVALID);
        }
        let start = self.byte;
        let mut units = 0;
        for c in self.text[start..].chars() {
            if units + c.len_utf16() > 30_000 {
                break;
            }
            units += c.len_utf16();
            self.byte += c.len_utf8();
        }
        let next = (self.byte < self.text.len()).then_some(offset + units);
        let page = json!({"text":&self.text[start..self.byte],"nextOffset":next});
        self.offset = next.unwrap_or(0);
        if next.is_none() {
            self.text = Zeroizing::default();
            self.byte = 0;
        }
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ephemeral_id(local: &LocalServer) -> &str {
        let server = &local.server;
        assert_eq!(server["name"], "videron");
        assert_eq!(server["command"], json!(std::env::current_exe().unwrap()));
        assert_eq!(server["args"], json!([clients::PAIRED_ARG]));
        let env = server["env"].as_array().unwrap();
        assert_eq!(env.len(), 3);
        assert_eq!(env[2]["name"], ACP_ACCESS_ENV);
        assert_eq!(env[0]["name"], clients::CLIENT_ENV);
        assert_eq!(env[1]["name"], clients::KEY_ENV);
        assert!(env[1]["value"] == local.secret);
        assert!(local.secret.len() >= 32);
        env[0]["value"].as_str().unwrap()
    }

    #[test]
    fn temporary_mcp_never_registers_a_client_or_reuses_a_credential() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("mcp");
        let epoch = Arc::new(AtomicU64::new(42));
        assert!(temporary(&dir, epoch.clone(), 41, false).is_err());
        assert!(!dir.exists());
        let (grant, rx, reader, local) = temporary(&dir, epoch.clone(), 42, false).unwrap();
        assert!((local.live)());
        let id = ephemeral_id(&local);
        assert_eq!(local.server["env"][2]["value"], "read");
        let locator = dir.join("active.json");
        assert!(
            !std::fs::read_to_string(&locator)
                .unwrap()
                .contains(local.secret.as_str())
        );
        assert!(!dir.join("clients.key").exists());
        let denied=br#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"update_task","arguments":{"scope":"test","key":"demo","status":"done"}}}"#;
        let reply = link::forward(&dir, id, &local.secret, denied).unwrap();
        let reply: Value = serde_json::from_slice(&reply).unwrap();
        assert_eq!(reply["result"]["isError"], true);
        assert!(rx.try_recv().is_err());
        drop(grant);
        assert!(!(local.live)());
        assert!(!locator.exists());
        let (_next, _, other, fresh) = temporary(&dir, epoch.clone(), 42, true).unwrap();
        assert!(local.secret != fresh.secret && reader.scope != other.scope);
        assert_ne!(id, ephemeral_id(&fresh));
        assert_eq!(fresh.server["env"][2]["value"], "tasks");
        assert!(link::forward(&dir, id, &local.secret, denied).is_err());
        assert!(!dir.join("clients.key").exists());
        epoch.store(43, Ordering::SeqCst);
        assert!(!(fresh.live)());
        assert!(link::forward(&dir, ephemeral_id(&fresh), &fresh.secret, denied).is_err());
    }

    #[test]
    fn temporary_mcp_and_paired_grants_cannot_displace_each_other() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("mcp");
        let id = clients::register(&dir, "Saved agent").unwrap().id;
        let registry = dir.join("clients.key");
        let saved = std::fs::read(&registry).unwrap();
        let key = clients::key(&dir, &id).unwrap();
        let epoch = Arc::new(AtomicU64::new(1));
        let (paired, _, _) = start(&dir, &id, epoch.clone(), 1, true).unwrap();
        let locator = dir.join("active.json");
        let prior = std::fs::read(&locator).unwrap();
        assert!(temporary(&dir, epoch.clone(), 1, false).is_err());
        assert_eq!(std::fs::read(&locator).unwrap(), prior);
        drop(paired);
        let (grant, _, _, local) = temporary(&dir, epoch.clone(), 1, true).unwrap();
        let current = std::fs::read(&locator).unwrap();
        assert!(start(&dir, &id, epoch.clone(), 1, true).is_err());
        assert!(temporary(&dir, epoch.clone(), 1, false).is_err());
        assert_eq!(std::fs::read(&locator).unwrap(), current);
        assert!(link::forward(&dir, &id, &key, b"{}").is_err());
        assert!(link::forward(&dir, ephemeral_id(&local), &key, b"{}").is_err());
        drop(grant);
        assert_eq!(std::fs::read(&registry).unwrap(), saved);
        assert_eq!(clients::list(&dir).unwrap().len(), 1);
        assert!(start(&dir, &id, epoch, 1, false).is_ok());
    }

    #[test]
    fn an_inflight_write_cannot_publish_after_lock_revoke_forget_or_timeout() {
        use crate::{save_layout::Layout, storage::Store};
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("library.json");
        std::fs::write(&file,br#"{"version":3,"active":"personal","spaces":{"personal":{"name":"Personal","areas":[],"notes":[{"id":"idea","title":"Plan","links":[],"plain":"Keep"}]}}}"#).unwrap();
        let original = std::fs::read(&file).unwrap();
        let opened = Store::open(&file, None).unwrap();
        for reason in [
            "lock",
            "revoke",
            "forget",
            "timeout",
            "acp-lock",
            "acp-revoke",
        ] {
            let path = tmp.path().join(reason);
            let clock = Arc::new(AtomicU64::new(7));
            let (grant, rx, reader, id, key) = if reason.starts_with("acp-") {
                let (grant, rx, reader, server) = temporary(&path, clock.clone(), 7, true).unwrap();
                (
                    grant,
                    rx,
                    reader,
                    ephemeral_id(&server).to_owned(),
                    Zeroizing::new(server.secret),
                )
            } else {
                let id = clients::register(&path, "Test").unwrap().id;
                let key = clients::key(&path, &id).unwrap();
                let (grant, rx, reader) = start(&path, &id, clock.clone(), 7, true).unwrap();
                (grant, rx, reader, id, key)
            };
            let request = json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"create_tasks","arguments":{"scope":reader.scope,"tasks":[{"key":"build","title":"A new task"}]}}});
            let peer = std::thread::spawn({
                let path = path.clone();
                let id = id.clone();
                move || link::forward(&path, &id, &key, &serde_json::to_vec(&request).unwrap())
            });
            let limit = std::time::Instant::now() + Duration::from_secs(5);
            let mut query = loop {
                if let Ok(q) = rx.try_recv() {
                    break q;
                }
                assert!(!peer.is_finished() && std::time::Instant::now() < limit);
                std::thread::sleep(Duration::from_millis(5));
            };
            let plan = reader
                .plan(
                    &query,
                    &opened.store,
                    "idea",
                    Layout::capture(&opened.file.maps),
                )
                .unwrap()
                .unwrap();
            match reason {
                "lock" | "acp-lock" => clock.store(8, Ordering::SeqCst),
                "revoke" | "acp-revoke" => drop(grant),
                "forget" => clients::forget(&path, &id).unwrap(),
                _ => query.deadline = std::time::Instant::now(),
            }
            assert!(plan.commit(&|| query.check()).is_err());
            assert_eq!(std::fs::read(&file).unwrap(), original);
            query.cancel();
            if let Ok(reply) = peer.join().unwrap() {
                let reply: Value = serde_json::from_slice(&reply).unwrap();
                assert_eq!(reply["result"]["isError"], true);
            }
        }
    }

    #[test]
    fn continuation_uses_utf16_without_splitting_a_scalar() {
        let mut reader = Reader {
            text: Zeroizing::new(format!("{}🌍я", "a".repeat(29_999))),
            ..Default::default()
        };
        let first = reader.page(0).unwrap();
        assert_eq!(first["nextOffset"], 29_999);
        assert!(reader.page(30_000).is_err());
        let next = reader.page(29_999).unwrap();
        assert_eq!(next["text"], "🌍я");
        assert!(next["nextOffset"].is_null());
        assert!(reader.text.is_empty());
        assert!(reader.page(29_999).is_err());
    }
}
