//! Injected only into a disposable gpui_renderer_d3d11 build.
use std::cell::Cell;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Default)]
pub struct Sample {
    pub locks: Duration,
    pub allocate: Duration,
    pub create: Duration,
    pub view: Duration,
    pub upload: Duration,
    pub submits: usize,
    pub uploads: usize,
    pub dedicated: usize,
    pub bytes: usize,
    pub cycles: u64,
}

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static SAMPLE: Cell<Sample> = Cell::default();
}

pub fn take() -> Sample {
    SAMPLE.take()
}

// Keep raw cycles. Changes in clock speed make conversion to CPU time unreliable.
fn cycles() -> u64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut std::ffi::c_void;
        fn QueryThreadCycleTime(thread: *mut std::ffi::c_void, count: *mut u64) -> i32;
    }
    let mut value = 0;
    // The pseudo-handle is local to this call and the output is a valid u64.
    assert_ne!(unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut value) }, 0);
    value
}

// Scope the counters to new dense link images. Glyphs and note icons use
// the same atlas in this thread, but are outside the measured call.
pub fn submit<T>(f: impl FnOnce() -> T) -> T {
    ACTIVE.set(true);
    let start = cycles();
    let value = f();
    let count = cycles() - start;
    ACTIVE.set(false);
    let mut s = SAMPLE.get();
    s.cycles += count;
    s.submits += 1;
    SAMPLE.set(s);
    value
}

pub(crate) fn timed<T>(f: impl FnOnce() -> T, add: impl FnOnce(&mut Sample, Duration)) -> T {
    if !ACTIVE.get() {
        return f();
    }
    let start = Instant::now();
    let value = f();
    let elapsed = start.elapsed();
    // Read after f() to retain the nested CreateTexture2D and SRV timings.
    let mut sample = SAMPLE.get();
    add(&mut sample, elapsed);
    SAMPLE.set(sample);
    value
}
