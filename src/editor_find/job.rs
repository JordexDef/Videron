//! Foreground ownership and deadline for both kinds of local search.
//! A single regex call may run longer than the cooperative checks.
use super::Editor;
use gpui::{prelude::*, *};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub const LARGE: usize = 250_000;
pub const TIMEOUT: Duration = Duration::from_secs(2);
pub const TOO_SLOW: &str = "Поиск занял слишком много времени. Уточните запрос";
const DEBOUNCE: Duration = Duration::from_millis(45);

// Legacy length is the number of UTF-16 code units, without field separators.
pub fn large<'a>(text: impl Iterator<Item = &'a str> + Clone) -> bool {
    let bytes = text.clone().map(str::len).sum::<usize>();
    bytes > 3 * LARGE || (bytes > LARGE && text.flat_map(str::encode_utf16).nth(LARGE).is_some())
}

pub type Token = Arc<AtomicBool>;
type Publish<T> = fn(&mut Editor, &Token, Result<T, &'static str>, &mut Context<Editor>);

pub struct Running<A> {
    cancel: Token,
    epoch: u64,
    _task: Task<()>,
    _timer: Task<()>,
    pub advance: Option<A>,
}

impl<A> Drop for Running<A> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl<A> Running<A> {
    pub fn spawn<T: Send + 'static>(
        typing: bool,
        cx: &mut Context<Editor>,
        scan: impl FnOnce(&AtomicBool, Instant) -> Result<T, &'static str> + Send + 'static,
        publish: Publish<T>,
    ) -> Self {
        let epoch = crate::session::epoch(cx);
        let cancel = Arc::new(AtomicBool::new(false));
        let delay = if typing { DEBOUNCE } else { Duration::ZERO };
        let deadline = Instant::now() + delay + TIMEOUT;
        let timeout = cx.background_executor().timer(delay + TIMEOUT);
        let current = cancel.clone();
        let timer = cx.spawn(async move |editor, cx| {
            timeout.await;
            let _ = editor.update(cx, |ed, cx| publish(ed, &current, Err(TOO_SLOW), cx));
        });
        let current = cancel.clone();
        let task = cx.spawn(async move |editor, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            if current.load(Ordering::Relaxed) {
                return;
            }
            let token = current.clone();
            let response = cx
                .background_spawn(async move { scan(&token, deadline) })
                .await;
            let _ = editor.update(cx, |ed, cx| publish(ed, &current, response, cx));
        });
        Self {
            cancel,
            epoch,
            _task: task,
            _timer: timer,
            advance: None,
        }
    }

    // Each refresh gets its own identity, even after A -> B -> A.
    // Only the first of a reply and timeout can consume that identity.
    pub fn claim(slot: &mut Option<Self>, token: &Token, cx: &App) -> Option<Self> {
        slot.take_if(|job| Arc::ptr_eq(&job.cancel, token))
            .filter(|job| crate::session::valid(job.epoch, cx))
    }
}
