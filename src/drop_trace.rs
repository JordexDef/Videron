//! Optional checkpoints for the synchronous desktop drop benchmark.
//! Keep them thread local. Normal operations do not read a clock or allocate.
use std::{cell::RefCell, time::Instant};

#[derive(Default)]
struct Trace {
    last: Option<Instant>,
    samples: Vec<(&'static str, f64)>,
}

thread_local! {
    static TRACE: RefCell<Trace> = const { RefCell::new(Trace { last: None, samples: Vec::new() }) };
}

pub fn begin() {
    TRACE.with_borrow_mut(|t| {
        t.samples.clear();
        t.samples.reserve(16);
        t.last = Some(Instant::now());
    });
}

pub fn mark(label: &'static str) {
    TRACE.with_borrow_mut(|t| {
        if let Some(last) = t.last {
            let now = Instant::now();
            t.samples.push((label, (now - last).as_secs_f64() * 1000.));
            t.last = Some(now);
        }
    });
}

pub fn end() -> Vec<(&'static str, f64)> {
    TRACE.with_borrow_mut(|t| {
        t.last = None;
        std::mem::take(&mut t.samples)
    })
}
