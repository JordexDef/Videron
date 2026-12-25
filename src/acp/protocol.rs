//! Newline-delimited JSON-RPC 2.0 over an ACP adapter's stdio. The supervisor
//! never blocks on a pipe. Even an adapter that stops reading during a large
//! prompt must remain cancellable.
use super::*;
use serde_json::json;
#[cfg(test)]
mod tests;
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{ChildStdin, ChildStdout},
};

const FRAME: usize = 8 << 20;
const TRANSCRIPT: usize = 256 << 10;
const STARTUP: Duration = Duration::from_secs(90);
const APPROVAL: Duration = Duration::from_secs(300);
const TICK: Duration = Duration::from_millis(100);
type Result<T> = std::result::Result<T, String>;

pub(super) enum Event {
    Wake,
    Frame(Zeroizing<Vec<u8>>),
    Error(&'static str),
}

struct Outbound {
    bytes: Zeroizing<Vec<u8>>,
    cancellation: bool,
}

fn read_line(input: &mut impl BufRead) -> Event {
    let mut line = Zeroizing::new(Vec::new());
    match input.take((FRAME + 1) as u64).read_until(b'\n', &mut line) {
        Ok(0) | Err(_) => Event::Error(EXITED),
        Ok(n) if n > FRAME => Event::Error(PROTOCOL),
        _ => Event::Frame(line),
    }
}

fn read(stdout: ChildStdout, tx: mpsc::SyncSender<Event>) {
    let mut lines = BufReader::new(stdout);
    loop {
        let e = read_line(&mut lines);
        let done = matches!(e, Event::Error(_));
        if tx.send(e).is_err() || done {
            return;
        }
    }
}

fn write(
    mut stdin: ChildStdin,
    rx: mpsc::Receiver<Outbound>,
    tx: mpsc::SyncSender<Event>,
    control: Arc<Control>,
) {
    for msg in rx {
        if !msg.cancellation && !control.active() {
            continue;
        }
        if stdin.write_all(&msg.bytes).is_err() || stdin.flush().is_err() {
            let _ = tx.send(Event::Error(EXITED));
            break;
        }
    }
}

pub(super) fn exchange(
    control: &Arc<Control>,
    child: &mut Child,
    cwd: &Path,
    config: Config,
    server: Value,
    secret: Zeroizing<String>,
    tx: mpsc::SyncSender<Event>,
    rx: mpsc::Receiver<Event>,
) -> Result<()> {
    if !control.active() {
        return Err(REVOKED.into());
    }
    let stdout = child.stdout.take().ok_or(START)?;
    let stdin = child.stdin.take().ok_or(START)?;
    let sender = tx.clone();
    thread::Builder::new()
        .name("acp-stdout".into())
        .spawn(move || read(stdout, sender))
        .map_err(|_| START)?;
    let (out, requests) = mpsc::sync_channel(4);
    let writer = control.clone();
    thread::Builder::new()
        .name("acp-stdin".into())
        .spawn(move || write(stdin, requests, tx, writer))
        .map_err(|_| START)?;
    let mut rpc = Connection {
        control,
        child,
        rx,
        out,
        redactor: Redactor::new(secret),
        session: String::new(),
        permission: None,
        startup: Some(Instant::now() + STARTUP),
        next_exit_check: Instant::now() + TICK,
        exited: false,
    };
    let result = rpc.converse(cwd, config, server);
    if let Some((id, _)) = rpc.permission.take() {
        let _ = rpc.decision(id, None);
    }
    if !control.active() && !rpc.session.is_empty() {
        let _ = rpc.send(
            json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":rpc.session}}),
            true,
        );
    }
    let tail = rpc.redactor.end();
    if !tail.is_empty() {
        control.change(|s| append(&mut s.text, &tail));
    }
    result
}

struct Connection<'a> {
    control: &'a Control,
    child: &'a mut Child,
    rx: mpsc::Receiver<Event>,
    out: mpsc::SyncSender<Outbound>,
    redactor: Redactor,
    session: String,
    permission: Option<(Value, Instant)>,
    startup: Option<Instant>,
    next_exit_check: Instant,
    exited: bool,
}

impl Connection<'_> {
    fn converse(&mut self, cwd: &Path, config: Config, server: Value) -> Result<()> {
        self.control.change(|s| s.status = Status::Connecting);
        let init=self.call(1,"initialize",json!({
            "protocolVersion":1,"clientCapabilities":{},"clientInfo":{"name":"videron","version":"1"}
        }))?;
        if init["protocolVersion"].as_u64() != Some(1) {
            return Err(PROTOCOL.into());
        }
        let caps = &init["agentCapabilities"];
        let resume = caps["sessionCapabilities"]["resume"].is_object();
        let load = caps["loadSession"] == true;
        let mut params = json!({"cwd":cwd,"mcpServers":[server]});
        let method = if let Some(id) = &config.resume {
            params["sessionId"] = id.as_str().into();
            if resume {
                "session/resume"
            } else if load {
                "session/load"
            } else {
                return Err("VD_AGENT_RESUME_UNAVAILABLE".into());
            }
        } else {
            "session/new"
        };
        let result = self.call(2, method, params)?;
        let session = config
            .resume
            .as_deref()
            .or_else(|| result["sessionId"].as_str())
            .ok_or(PROTOCOL)?;
        if !self.redactor.safe_id(session, 512) {
            return Err(PROTOCOL.into());
        }
        self.startup = None;
        self.session = session.to_owned();
        self.control.change(|s| {
            s.session_id = Some(session.to_owned());
            s.resumable = config.cwd.is_some() && (resume || load);
            s.status = Status::Waiting;
        });
        let result = self.call(
            3,
            "session/prompt",
            json!({
                "sessionId":session,"prompt":[{"type":"text","text":config.prompt}]
            }),
        )?;
        match result["stopReason"].as_str().ok_or(PROTOCOL)? {
            "end_turn" => Ok(()),
            "cancelled" => Err(REVOKED.into()),
            reason => Err(format!(
                "VD_AGENT_STOP_REASON|{}",
                self.redactor.clean(reason, 160)
            )),
        }
    }

    fn send(&self, value: Value, cancellation: bool) -> Result<()> {
        if !cancellation && !self.control.active() {
            return Err(REVOKED.into());
        }
        let mut bytes = Zeroizing::new(serde_json::to_vec(&value).map_err(|_| PROTOCOL)?);
        bytes.push(b'\n');
        self.out
            .try_send(Outbound {
                bytes,
                cancellation,
            })
            .map_err(|_| EXITED.into())
    }

    fn check(&mut self) -> Result<()> {
        if !self.control.active() {
            return Err(REVOKED.into());
        }
        let now = Instant::now();
        if self.startup.is_some_and(|deadline| now >= deadline) {
            return Err(TIMEOUT.into());
        }
        if now >= self.next_exit_check {
            self.next_exit_check = now + TICK;
            // A tool may inherit stdout. Allow the reader to drain the last
            // frames, then finish even when no end-of-file is forthcoming.
            if self.exited {
                return Err(EXITED.into());
            }
            self.exited = self.child.try_wait().map_err(|_| EXITED)?.is_some();
        }
        if let Some((_, deadline)) = &self.permission {
            let answer = {
                let mut current = self.control.current.lock().unwrap();
                if now >= *deadline {
                    current.state.permission = None;
                    current.reply = None;
                    current.state.status = Status::Working;
                    self.control.notify();
                    Some(None)
                } else {
                    current.reply.take()
                }
            };
            if let Some(answer) = answer {
                let (id, _) = self.permission.take().unwrap();
                self.decision(id, answer.as_deref())?;
            }
        }
        Ok(())
    }

    fn call(&mut self, id: u64, method: &str, params: Value) -> Result<Value> {
        self.send(
            json!({"jsonrpc":"2.0","method":method,"id":id,"params":params}),
            false,
        )?;
        loop {
            self.check()?;
            let frame = match self.rx.recv_timeout(TICK) {
                Ok(Event::Frame(line)) => line,
                Ok(Event::Error(e)) => return Err(e.into()),
                Ok(Event::Wake) | Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(EXITED.into()),
            };
            if frame.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            let mut msg: Value = serde_json::from_slice(&frame).map_err(|_| PROTOCOL)?;
            if !msg.is_object() || msg.get("jsonrpc").is_some_and(|v| v != "2.0") {
                return Err(PROTOCOL.into());
            }
            if let Some(method) = msg["method"].as_str() {
                if let Some(request) = msg.get("id") {
                    if !request.is_number() && !request.is_string() {
                        return Err(PROTOCOL.into());
                    }
                    if method == "session/request_permission" {
                        self.request(request, &msg["params"])?;
                    } else {
                        self.send(json!({"jsonrpc":"2.0","id":request,"error":{"code":-32601,"message":"Client method unavailable"}}),false)?;
                    }
                } else if method == "session/update" {
                    self.update(&msg["params"]);
                }
                continue;
            }
            if msg["id"].as_u64() != Some(id) {
                continue;
            }
            if !msg["error"].is_null() {
                let error = msg["error"]["message"].as_str().unwrap_or_default();
                return Err(format!("VD_AGENT_RPC|{}", self.redactor.clean(error, 600)));
            }
            if !msg["result"].is_object() {
                return Err(PROTOCOL.into());
            }
            return Ok(msg["result"].take());
        }
    }
    fn update(&mut self, params: &Value) {
        if self.session.is_empty() || params["sessionId"] != self.session {
            return;
        }
        let u = &params["update"];
        match u["sessionUpdate"].as_str() {
            Some("agent_message_chunk") if u["content"]["type"] == "text" => {
                let Some(text) = u["content"]["text"].as_str() else {
                    return;
                };
                if self.control.current.lock().unwrap().state.text.len() >= TRANSCRIPT {
                    return;
                }
                let visible = self.redactor.chunk(text);
                if visible.is_empty() {
                    return;
                }
                self.control.change(|s| {
                    append(&mut s.text, &visible);
                    if s.status == Status::Waiting {
                        s.status = Status::Working;
                    }
                });
            }
            Some("tool_call" | "tool_call_update") => {
                let Some(title) = u["title"].as_str().filter(|s| !s.is_empty()) else {
                    return;
                };
                let title = self.redactor.clean(title, 220);
                self.control.change(|s| {
                    s.activity = title;
                    if s.status == Status::Waiting {
                        s.status = Status::Working;
                    }
                });
            }
            _ => {} // Thoughts, files, terminals and other private data stay out of the UI.
        }
    }

    fn request(&mut self, request: &Value, params: &Value) -> Result<()> {
        if self.permission.is_none()
            && !self.session.is_empty()
            && params["sessionId"] == self.session
            && let Some(permission) = self.redactor.permission(params)
        {
            self.permission = Some((request.clone(), permission.expires));
            self.control.change(|s| {
                s.permission = Some(permission);
                s.status = Status::Permission;
            });
            Ok(())
        } else {
            self.decision(request.clone(), None)
        }
    }

    fn decision(&self, request: Value, option: Option<&str>) -> Result<()> {
        let outcome = match option {
            Some(id) => json!({"outcome":"selected","optionId":id}),
            None => json!({"outcome":"cancelled"}),
        };
        self.send(
            json!({"jsonrpc":"2.0","id":request,"result":{"outcome":outcome}}),
            option.is_none(),
        )
    }
}

fn short(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut s = text[..text.floor_char_boundary(max.saturating_sub('…'.len_utf8()))].to_owned();
    if max >= '…'.len_utf8() {
        s.push('…');
    }
    s
}
fn append(target: &mut String, text: &str) {
    let room = TRANSCRIPT - target.len();
    if text.len() <= room {
        target.push_str(text);
    } else {
        target.push_str(&short(text, room));
    }
}

// Do not show a partial secret before the next streamed chunk arrives.
struct Redactor {
    token: Zeroizing<String>,
    pending: Zeroizing<String>,
}
impl Redactor {
    fn new(token: Zeroizing<String>) -> Self {
        Self {
            token,
            pending: Zeroizing::default(),
        }
    }
    fn safe_id(&self, id: &str, max: usize) -> bool {
        !id.is_empty()
            && id.len() <= max
            && !id.chars().any(char::is_control)
            && !id.contains(self.token.as_str())
    }
    fn clean(&self, text: &str, max: usize) -> String {
        short(&text.replace(self.token.as_str(), "[redacted]"), max)
    }
    fn chunk(&mut self, text: &str) -> String {
        let mut clean = if self.pending.is_empty() {
            text.replace(self.token.as_str(), "[redacted]")
        } else {
            self.pending.push_str(text);
            self.pending.replace(self.token.as_str(), "[redacted]")
        };
        let pending = (1..self.token.len().min(clean.len() + 1))
            .rev()
            .find(|&n| clean.as_bytes().ends_with(&self.token.as_bytes()[..n]))
            .unwrap_or(0);
        // A single large update should not retain a frame-sized allocation
        // during the rest of the session. Only a token prefix can remain.
        if self.pending.capacity() > 1024 {
            self.pending = Zeroizing::default();
        } else {
            self.pending.clear();
        }
        self.pending.push_str(&clean[clean.len() - pending..]);
        clean.truncate(clean.len() - pending);
        clean
    }
    fn end(&self) -> &str {
        if self.pending.len() >= 8 {
            "[redacted]"
        } else {
            self.pending.as_str()
        }
    }
    fn permission(&self, params: &Value) -> Option<Permission> {
        let choices = params["options"].as_array()?;
        if !(1..=16).contains(&choices.len()) {
            return None;
        }
        let mut options = Vec::new();
        let mut ids = std::collections::HashSet::new();
        for choice in choices {
            let id = choice["optionId"].as_str()?;
            if !ids.insert(id) || !self.safe_id(id, 128) {
                return None;
            }
            let Some(kind @ ("allow_once" | "reject_once")) = choice["kind"].as_str() else {
                continue;
            };
            options.push(Choice {
                id: id.to_owned(),
                name: self.clean(choice["name"].as_str().unwrap_or_default(), 140),
                kind: kind.to_owned(),
            });
        }
        if options.is_empty() {
            return None;
        }
        let title = self.clean(
            params["toolCall"]["title"].as_str().unwrap_or_default(),
            400,
        );
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).ok()?;
        Some(Permission {
            expires: Instant::now() + APPROVAL,
            id: format!("{:032x}", u128::from_le_bytes(nonce)),
            title,
            options,
        })
    }
}
