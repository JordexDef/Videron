//! Compiled only in a temporary copy of gpui_renderer_d3d11 0.3.0.
//! Watch the very next Present on this UI thread. The test owns a single window.
use std::cell::RefCell;
use windows::Win32::Graphics::Dxgi::{DXGI_FRAME_STATISTICS, IDXGISwapChain1};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryPerformanceCounter(out: *mut i64) -> i32;
    fn QueryPerformanceFrequency(out: *mut i64) -> i32;
}
pub fn now() -> i64 {
    let mut ticks = 0;
    assert_ne!(unsafe { QueryPerformanceCounter(&mut ticks) }, 0);
    ticks
}
pub fn frequency() -> i64 {
    let mut freq = 0;
    assert_ne!(unsafe { QueryPerformanceFrequency(&mut freq) }, 0);
    assert!(freq > 0);
    freq
}
pub struct Sample {
    pub id: u32,
    pub before: i64,
    pub after: i64,
    pub status: i32,
    pub count: u32,
    pub refresh: u32,
    pub sync_refresh: u32,
    pub sync: i64,
    pub observed: i64,
    pub error: i32,
}
struct State {
    chain: Option<IDXGISwapChain1>,
    sample: Sample,
}
thread_local! {
    static WATCH: RefCell<Option<State>> = const { RefCell::new(None) };
}
pub fn arm() {
    WATCH.with(|slot| {
        assert!(slot.borrow().is_none());
        *slot.borrow_mut() = Some(State {
            chain: None,
            sample: Sample {
                id: 0,
                before: 0,
                after: 0,
                status: 0,
                count: 0,
                refresh: 0,
                sync_refresh: 0,
                sync: 0,
                observed: 0,
                error: 0,
            },
        });
    });
}

pub(crate) fn sent(chain: &IDXGISwapChain1, before: i64, status: i32) {
    let after = now();
    WATCH.with(|slot| {
        let mut state = slot.borrow_mut();
        let Some(state) = state.as_mut() else { return };
        if state.chain.is_some() {
            return;
        }
        let s = &mut state.sample;
        s.before = before;
        s.after = after;
        s.status = status;
        match unsafe { chain.GetLastPresentCount() } {
            Ok(id) => s.id = id,
            Err(e) => s.error = e.code().0,
        }
        state.chain = Some(chain.clone());
    });
}

// One outstanding input. Do not equate consecutive Present calls with visible
// frames. Keep the actual count on timeout, discontinuity or skipped frame.
pub fn poll(expired: bool) -> Option<Sample> {
    WATCH.with(|slot| {
        let mut watch = slot.borrow_mut();
        let state = watch.as_mut().unwrap();
        let s = &mut state.sample;
        if let Some(chain) = &state.chain {
            let mut stats = DXGI_FRAME_STATISTICS::default();
            match unsafe { chain.GetFrameStatistics(&mut stats) } {
                Ok(_) => {
                    s.count = stats.PresentCount;
                    s.refresh = stats.PresentRefreshCount;
                    s.sync_refresh = stats.SyncRefreshCount;
                    s.sync = stats.SyncQPCTime;
                    s.observed = now();
                    s.error = 0;
                }
                Err(e) => s.error = e.code().0,
            }
        }
        if expired || s.status != 0 || (s.id > 0 && s.count >= s.id && s.error == 0) {
            return watch.take().map(|s| s.sample);
        }
        None
    })
}
