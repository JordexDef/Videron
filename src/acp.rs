//! One short-lived ACP adapter for one explicit note grant. All I/O runs off
//! the UI thread. The window owns the only Run handle and watches snapshots.
mod launch;
mod protocol;
#[cfg(test)]
mod tests;
#[path = "python_run/tree.rs"]
mod tree;

use serde_json::Value;
use std::{
    path::PathBuf,
    process::Child,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const CONFIG: &str = "VD_AGENT_CONFIG";
const FOLDER: &str = "VD_AGENT_FOLDER";
const START: &str = "VD_AGENT_START";
const REVOKED: &str = "VD_AGENT_REVOKED";
const PROTOCOL: &str = "VD_AGENT_PROTOCOL";
const EXITED: &str = "VD_AGENT_EXITED";
const TIMEOUT: &str = "VD_AGENT_TIMEOUT";

#[derive(Clone)]
pub struct Config {
    pub command: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub prompt: String,
    pub resume: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum Status {
    #[default]
    Starting,
    Connecting,
    Waiting,
    Working,
    Permission,
    Completed,
    Failed,
    Stopped,
}
impl Status {
    pub fn finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Stopped)
    }
}

#[derive(Clone, Default)]
pub struct State {
    pub status: Status,
    pub text: String,
    pub activity: String,
    pub error: Option<String>,
    pub session_id: Option<String>,
    pub resumable: bool,
    pub permission: Option<Permission>,
}
#[derive(Clone)]
pub struct Permission {
    pub id: String,
    pub title: String,
    pub options: Vec<Choice>,
    expires: Instant,
}
#[derive(Clone)]
pub struct Choice {
    pub id: String,
    pub name: String,
    pub kind: String,
}

type Live = Arc<dyn Fn() -> bool + Send + Sync>;

#[derive(Default)]
struct Current {
    state: State,
    // Outer None means "no reply yet". Inner None means an explicit denial.
    reply: Option<Option<String>>,
}
struct Control {
    live: Live,
    cancelled: AtomicBool,
    current: Mutex<Current>,
    events: async_channel::Sender<()>,
}
impl Control {
    fn active(&self) -> bool {
        !self.cancelled.load(Ordering::Acquire) && (self.live)()
    }
    fn notify(&self) {
        let _ = self.events.try_send(());
    }
    fn change(&self, apply: impl FnOnce(&mut State)) {
        apply(&mut self.current.lock().unwrap().state);
        self.notify();
    }
}

pub struct Run {
    control: Arc<Control>,
    wake: mpsc::SyncSender<protocol::Event>,
}
/// Read-only, incremental view of the append-only text for one adapter.
/// Remember the process, not its session ID: a new process may resume an
/// earlier session. A weak handle never keeps the grant or process alive.
#[derive(Default)]
pub struct LiveState {
    source: Weak<Control>,
    state: State,
}

impl std::ops::Deref for LiveState {
    type Target = State;
    fn deref(&self) -> &State {
        &self.state
    }
}

impl LiveState {
    /// Returns the number of transcript bytes appended since the previous
    /// update. The caller can skip arbitrary notifications between updates.
    pub fn refresh(&mut self, run: &Run) -> usize {
        if self.source.as_ptr() != Arc::as_ptr(&run.control) {
            self.source = Arc::downgrade(&run.control);
            self.state.text.clear();
        }
        let current = run.control.current.lock().unwrap();
        let State {
            status,
            text,
            activity,
            error,
            session_id,
            resumable,
            permission,
        } = &current.state;
        let delta = &text[self.state.text.len()..];
        self.state.text.push_str(delta);
        self.state.status = *status;
        self.state.activity.clone_from(activity);
        self.state.error.clone_from(error);
        self.state.session_id.clone_from(session_id);
        self.state.resumable = *resumable;
        self.state.permission.clone_from(permission);
        delta.len()
    }

    /// Hide a request immediately after answering it or stopping the run.
    pub fn dismiss_request(&mut self) {
        self.state.permission = None;
        self.state.activity.clear();
    }
}

impl Run {
    pub fn snapshot(&self) -> State {
        self.control.current.lock().unwrap().state.clone()
    }
    pub fn stop(&self) {
        self.control.cancelled.store(true, Ordering::Release);
        let _ = self.wake.try_send(protocol::Event::Wake);
    }
    pub fn answer(&self, id: &str, option: Option<&str>) -> bool {
        let mut current = self.control.current.lock().unwrap();
        let Some(permission) = &current.state.permission else {
            return false;
        };
        if permission.id != id
            || Instant::now() >= permission.expires
            || !self.control.active()
            || option.is_some_and(|id| !permission.options.iter().any(|o| o.id == id))
        {
            return false;
        }
        current.reply = Some(option.map(str::to_owned));
        current.state.permission = None;
        current.state.status = Status::Working;
        drop(current);
        self.control.notify();
        let _ = self.wake.try_send(protocol::Event::Wake);
        true
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Called on a background executor. The live callback checks the same window,
/// grant and lock epoch as the local MCP listener. A dropped or revoked run
/// can never be resumed by a delayed permission click.
pub fn start(
    config: Config,
    server: Value,
    secret: String,
    live: Live,
) -> Result<(Run, async_channel::Receiver<()>), &'static str> {
    let secret = Zeroizing::new(secret);
    if secret.is_empty() || !live() {
        return Err(REVOKED);
    }
    if !server.is_object()
        || config
            .resume
            .as_ref()
            .is_some_and(|s| s.contains(secret.as_str()))
    {
        return Err(CONFIG);
    }
    let mut launch = launch::Launch::prepare(&config)?;
    let (events, rx) = async_channel::bounded(1);
    let control = Arc::new(Control {
        live,
        cancelled: AtomicBool::new(false),
        current: Mutex::default(),
        events,
    });
    let (wake, incoming) = mpsc::sync_channel(4);
    let run = Run {
        control: control.clone(),
        wake: wake.clone(),
    };
    if !control.active() {
        return Err(REVOKED);
    }
    thread::Builder::new()
        .name("acp-run".into())
        .spawn(move || {
            let result = if !control.active() {
                Err(REVOKED.into())
            } else if let Ok((mut child, tree)) = tree::spawn(&mut launch.command) {
                let result = protocol::exchange(
                    &control,
                    &mut child,
                    &launch.directory,
                    config,
                    server,
                    secret,
                    wake,
                    incoming,
                );
                reap(child, tree);
                result
            } else {
                Err(START.into())
            };
            drop(launch);
            let active = control.active();
            control.change(|state| {
                state.permission = None;
                state.activity.clear();
                state.status = match result {
                    _ if !active => Status::Stopped,
                    Ok(()) => Status::Completed,
                    Err(reason) if reason == REVOKED => Status::Stopped,
                    Err(reason) => {
                        state.error = Some(reason);
                        Status::Failed
                    }
                };
            });
            control.events.close();
        })
        .map_err(|_| START)?;
    Ok((run, rx))
}

// Give a cooperative process a short window to save its session or receive
// session/cancel. The process tree is released even after a normal exit, so
// a surviving tool that inherited a pipe cannot hold this run open.
fn reap(mut child: Child, tree: tree::Tree) {
    let deadline = Instant::now() + Duration::from_millis(350);
    while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    drop(tree);
    let _ = child.wait();
}
