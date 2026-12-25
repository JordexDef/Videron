//! The readers drain both pipes even when GPUI is stalled. Keep one bounded
//! tail under pressure and reserve room for its final flush and exit status.
use super::Event;
use async_channel::Sender;
use std::{
    collections::VecDeque,
    io::{self, Read},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

const MAX_BYTES: usize = 64 * 1024;
const MAX_CHUNKS: usize = 128;
const BACKLOG: usize = 16;
pub(super) const CAPACITY: usize = BACKLOG + 2 * (MAX_CHUNKS + 1) + 1;
const BATCH: Duration = Duration::from_millis(32);

#[derive(Default)]
struct Pending {
    chunks: VecDeque<(bool, String)>,
    bytes: usize,
    // Prefix of the first chunk already discarded. Compact in batches so a
    // stream of single-byte writes doesn't shift 64 KiB for every byte.
    skip: usize,
    truncated: bool,
}

impl Pending {
    fn push(&mut self, stderr: bool, text: &str) {
        if text.is_empty() {
            return;
        }
        let excess = self
            .bytes
            .saturating_add(text.len())
            .saturating_sub(MAX_BYTES);
        if excess > 0 {
            self.truncated = true;
        }
        let mut trim = excess;
        while trim != 0 && !self.chunks.is_empty() {
            let first = &mut self.chunks.front_mut().unwrap().1;
            let available = first.len() - self.skip;
            if trim < available {
                let at = first.ceil_char_boundary(self.skip + trim);
                if at < first.len() {
                    self.bytes -= at - self.skip;
                    self.skip = at;
                    if self.skip >= MAX_BYTES / 4 {
                        first.drain(..self.skip);
                        self.skip = 0;
                    }
                    trim = 0;
                    break;
                }
            }
            trim = trim.saturating_sub(available);
            self.bytes -= available;
            self.skip = 0;
            self.chunks.pop_front();
        }
        let text = &text[text.ceil_char_boundary(trim)..];
        if let Some((kind, chunk)) = self.chunks.back_mut()
            && *kind == stderr
        {
            chunk.push_str(text);
        } else {
            if self.chunks.len() == MAX_CHUNKS {
                self.bytes -= self.chunks.pop_front().unwrap().1.len() - self.skip;
                self.skip = 0;
                self.truncated = true;
            }
            self.chunks.push_back((stderr, text.to_owned()));
        }
        self.bytes += text.len();
    }

    fn send(mut self, events: &Sender<Event>) {
        if self.skip > 0 {
            self.chunks.front_mut().unwrap().1.drain(..self.skip);
        }
        if self.truncated {
            let _ = events.try_send(Event::Truncated);
        }
        for (stderr, text) in self.chunks {
            let _ = events.try_send(if stderr {
                Event::Stderr(text)
            } else {
                Event::Stdout(text)
            });
        }
    }
}

pub(super) struct Stream {
    pending: Arc<Mutex<Pending>>,
    wake: SyncSender<()>,
    receiver: Receiver<()>,
}

impl Stream {
    pub fn new() -> Self {
        let (wake, receiver) = sync_channel(1);
        Self {
            pending: Default::default(),
            wake,
            receiver,
        }
    }

    pub fn drain(&self, pipe: impl Read + Send + 'static, stderr: bool) -> io::Result<()> {
        let pending = self.pending.clone();
        let wake = self.wake.clone();
        thread::Builder::new()
            .name("python-pipe".into())
            .spawn(move || {
                decode(pipe, |text| {
                    let mut queue = pending.lock().unwrap();
                    let idle = queue.bytes == 0;
                    queue.push(stderr, text);
                    if idle {
                        let _ = wake.try_send(());
                    }
                });
            })?;
        Ok(())
    }

    pub fn collect<T>(self, events: &Sender<Event>, wait: impl FnOnce() -> T) -> T {
        let Self {
            pending,
            wake,
            receiver,
        } = self;
        let done = AtomicBool::new(false);
        thread::scope(|s| {
            let finished = &done;
            s.spawn(move || {
                // Send the first prompt immediately after idle. Only throttle a
                // sustained stream, and let process exit interrupt the cooldown.
                let mut next = Instant::now();
                while !finished.load(Ordering::Acquire) {
                    if pending.lock().unwrap().bytes == 0 {
                        if receiver.recv().is_err() {
                            break;
                        }
                        continue;
                    }
                    if let Some(left) = next.checked_duration_since(Instant::now())
                        && receiver.recv_timeout(left).is_ok()
                    {
                        continue;
                    }
                    if events.len() < BACKLOG {
                        let queue = std::mem::take(&mut *pending.lock().unwrap());
                        queue.send(events);
                    }
                    next = Instant::now() + BATCH;
                }
                // A background descendant may have inherited a pipe. Never
                // keep the next Run waiting indefinitely for its descriptor.
                let deadline = Instant::now() + Duration::from_millis(300);
                while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                    if receiver.recv_timeout(left).is_err() {
                        break;
                    }
                }
                let queue = std::mem::take(&mut *pending.lock().unwrap());
                queue.send(events);
            });
            let status = wait();
            done.store(true, Ordering::Release);
            let _ = wake.try_send(());
            drop(wake);
            status
        })
    }
}

// Read bounded pieces, even for an infinite line. Save up to three bytes of an
// incomplete final scalar for the next OS read. Invalid data is replaced.
fn decode(mut pipe: impl Read, mut push: impl FnMut(&str)) {
    let mut buffer = [0; 16 * 1024];
    let mut carry = 0;
    loop {
        let end = match pipe.read(&mut buffer[carry..]) {
            Ok(0) => break,
            Ok(n) => carry + n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        let mut last = end - 1;
        while last > 0 && end - last < 4 && buffer[last] & 0xc0 == 0x80 {
            last -= 1;
        }
        let cut = if str::from_utf8(&buffer[last..end]).is_err_and(|e| e.error_len().is_none()) {
            last
        } else {
            end
        };
        if cut > 0 {
            push(&String::from_utf8_lossy(&buffer[..cut]));
        }
        carry = end - cut;
        buffer.copy_within(cut..end, 0);
    }
    if carry != 0 {
        push("�");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_split_unicode_and_replaces_bad_bytes() {
        let mut output = String::new();
        let s = "雪🌙небо";
        struct Split<'a>(&'a [u8]);
        impl Read for Split<'_> {
            fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
                self.0.read(&mut b[..1])
            }
        }
        decode(Split(s.as_bytes()), |text| output.push_str(text));
        assert_eq!(output, s);
        decode(&[0xff, 0xf0, 0x9f][..], |text| output.push_str(text));
        assert_eq!(output, format!("{s}��"));
    }

    #[test]
    fn small_writes_keep_exact_suffix_across_compactions() {
        let mut queue = Pending::default();
        for _ in 0..MAX_BYTES {
            queue.push(false, "🌙");
            queue.push(false, "я");
        }
        queue.push(false, "!");
        let expected = "🌙я".repeat(MAX_BYTES) + "!";
        let start = expected.ceil_char_boundary(expected.len() - MAX_BYTES);
        assert_eq!(queue.bytes, expected.len() - start);
        let (tx, rx) = async_channel::bounded(CAPACITY);
        queue.send(&tx);
        assert!(matches!(rx.try_recv(), Ok(Event::Truncated)));
        assert!(matches!(rx.try_recv(), Ok(Event::Stdout(s)) if s == expected[start..]));
    }

    #[test]
    fn pending_budget_retains_a_valid_tail_and_one_warning() {
        let mut queue = Pending::default();
        queue.push(true, &"🌙".repeat(MAX_BYTES));
        queue.push(true, "末");
        for _ in 0..MAX_CHUNKS {
            queue.push(false, "ю");
            queue.push(true, "字");
        }
        queue.push(false, "final");
        assert!(queue.chunks.len() <= MAX_CHUNKS);
        assert!(queue.bytes <= MAX_BYTES);
        let (tx, rx) = async_channel::bounded(CAPACITY);
        queue.send(&tx);
        assert!(matches!(rx.try_recv(), Ok(Event::Truncated)));
        let mut output = String::new();
        while let Ok(e) = rx.try_recv() {
            match e {
                Event::Stdout(s) | Event::Stderr(s) => output.push_str(&s),
                _ => panic!("unexpected marker"),
            }
        }
        assert!(output.ends_with("final") && !output.contains("�"));
    }
}
