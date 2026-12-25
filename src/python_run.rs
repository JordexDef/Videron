//! Explicit, single-run execution of a Python data note in the desktop app.
//! No script data is written to a file or passed as a command argument.
//! Like the Go client, the local interpreter has the user's permissions.
mod interpreter;
mod output;
mod tree;

use async_channel::{Receiver, Sender, TrySendError, bounded};
use std::{
    io::{self, Write},
    process::{Child, Command},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

pub const MAX_SOURCE: usize = 16 * 1024 * 1024;
const MAX_INPUT: usize = 64 * 1024;
const INPUT_QUEUE: usize = 16;
const CLOSED: &str = "Скрипт уже остановлен или не принимает ввод";
const BUSY: &str = "Уже запущен скрипт Python. Сначала остановите его.";
const SPAWN_ERROR: &str = "Не удалось запустить Python. Проверьте установку и права доступа.";
const THREAD_ERROR: &str = "Не удалось создать поток для Python";

#[derive(Debug)]
pub enum Event {
    Started,
    Stdout(String),
    Stderr(String),
    Truncated,
    Exit(i32),
    Stopped,
    Failed(String),
}

static ACTIVE: AtomicBool = AtomicBool::new(false);

// Smoke checks run in a fresh process. Track both the synchronous request
// and OS child creation, including the short-lived interpreter probe.
#[cfg(feature = "screenshots")]
static REQUESTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(feature = "screenshots")]
#[doc(hidden)]
pub fn check_process_counts() -> (usize, usize) {
    (
        REQUESTS.load(Ordering::SeqCst),
        tree::CHILDREN.load(Ordering::SeqCst),
    )
}

// Held from reservation through the final output flush. A dropped or failed
// launch must not leave the app permanently busy.
struct Slot;
impl Drop for Slot {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Release);
    }
}

#[derive(Default)]
struct Control {
    stopped: AtomicBool,
    running: AtomicBool,
    tree: Mutex<Option<tree::Tree>>,
}

impl Control {
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn close_tree(&self) {
        self.tree.lock().unwrap().take();
    }

    fn spawn(&self, cmd: &mut Command) -> io::Result<Child> {
        if self.stopped() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let (mut child, tree) = tree::spawn(cmd)?;
        let mut current = self.tree.lock().unwrap();
        if self.stopped() {
            drop(current);
            drop(tree);
            let _ = child.wait();
            return Err(io::ErrorKind::Interrupted.into());
        }
        *current = Some(tree);
        Ok(child)
    }
}

pub struct Run {
    control: Arc<Control>,
    input: Sender<String>,
    events: Receiver<Event>,
}

impl Run {
    pub fn events(&self) -> Receiver<Event> {
        self.events.clone()
    }

    pub fn input(&self, line: String) -> Result<(), &'static str> {
        if line.len() > MAX_INPUT {
            return Err("Строка для Python превышает 64 КиБ");
        }
        if !self.control.running.load(Ordering::Acquire) || self.control.stopped() {
            return Err(CLOSED);
        }
        self.input.try_send(line).map_err(|e| match e {
            TrySendError::Closed(_) => CLOSED,
            TrySendError::Full(_) => "Очередь ввода заполнена. Повторите отправку чуть позже.",
        })
    }

    pub fn stop(&self) {
        self.control.stopped.store(true, Ordering::Release);
        self.input.close();
        self.control.close_tree();
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn start(source: String) -> Result<Run, &'static str> {
    #[cfg(feature = "screenshots")]
    REQUESTS.fetch_add(1, Ordering::SeqCst);
    if source.len() > MAX_SOURCE {
        return Err("Размер скрипта превышает 16 МиБ");
    }
    ACTIVE
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| BUSY)?;
    let slot = Slot;
    let (events, rx) = bounded(output::CAPACITY);
    let (tx, input) = bounded(INPUT_QUEUE);
    let control = Arc::new(Control::default());
    let run = Run {
        control: control.clone(),
        input: tx,
        events: rx,
    };
    thread::Builder::new()
        .name("python-run".into())
        .spawn(move || {
            let result = execute(&control, source, input, &events);
            // The next run may start as soon as the UI sees the end event.
            drop(slot);
            let last = if control.stopped() {
                Event::Stopped
            } else {
                match result {
                    Ok(code) => Event::Exit(code),
                    Err(message) => Event::Failed(message.into()),
                }
            };
            let _ = events.try_send(last);
        })
        .map_err(|_| THREAD_ERROR)?;
    Ok(run)
}

fn execute(
    control: &Control,
    source: String,
    input: Receiver<String>,
    events: &Sender<Event>,
) -> Result<i32, &'static str> {
    let mut cmd = interpreter::command(control, source.len())?;
    let mut child = control.spawn(&mut cmd).map_err(|_| SPAWN_ERROR)?;
    let mut stdin = child.stdin.take().unwrap();
    let stream = output::Stream::new();
    let lines = input.clone();
    let pipes = stream
        .drain(child.stdout.take().unwrap(), false)
        .and_then(|_| stream.drain(child.stderr.take().unwrap(), true))
        .and_then(|_| {
            thread::Builder::new()
                .name("python-input".into())
                .spawn(move || {
                    if stdin.write_all(source.as_bytes()).is_err() {
                        lines.close();
                        return;
                    }
                    drop(source);
                    while let Ok(line) = lines.recv_blocking() {
                        if writeln!(stdin, "{line}").is_err() {
                            lines.close();
                            break;
                        }
                    }
                })
        });
    if pipes.is_err() || control.stopped() {
        control.close_tree();
        input.close();
        let _ = child.wait();
        return Err(THREAD_ERROR);
    }
    control.running.store(true, Ordering::Release);
    let _ = events.try_send(Event::Started);
    stream.collect(events, || {
        let status = child.wait();
        control.running.store(false, Ordering::Release);
        input.close();
        // This is required even for a normal exit, e.g. a script that starts
        // a child via Popen and never waits for it.
        control.close_tree();
        status
            .map(|s| s.code().unwrap_or(-1))
            .map_err(|_| "Не удалось получить код завершения Python")
    })
}

#[cfg(test)]
mod tests;
