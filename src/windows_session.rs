//! A dedicated, hidden HWND receives session and power notifications. Only a
//! nonblocking signal crosses into the app. No GPUI window is subclassed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) enum Event {
    Lock,
    Unlock,
    Suspend,
    Resume,
}

#[cfg(windows)]
pub(crate) use native::{Listener, listen};

#[cfg(not(windows))]
pub(crate) struct Listener;

#[cfg(not(windows))]
pub(crate) fn listen(_: impl Fn(Event) + Send + 'static) -> Result<Listener, &'static str> {
    // Other platforms still use the application's inactivity timer.
    Ok(Listener)
}

#[cfg(windows)]
mod native {
    use super::Event;
    use std::{
        cell::{Cell, OnceCell},
        ptr::{null, null_mut},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        thread::{self, JoinHandle},
    };
    use windows_sys::{
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            System::Power::{
                HPOWERNOTIFY, RegisterSuspendResumeNotification,
                UnregisterSuspendResumeNotification,
            },
            System::RemoteDesktop::{
                NOTIFY_FOR_THIS_SESSION, ProcessIdToSessionId, WTSRegisterSessionNotification,
                WTSUnRegisterSessionNotification,
            },
            UI::{
                Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
                WindowsAndMessaging::{
                    CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DestroyWindow, DispatchMessageW,
                    GetMessageW, HWND_MESSAGE, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMECRITICAL,
                    PBT_APMRESUMESUSPEND, PBT_APMSUSPEND, PostMessageW, WM_CLOSE, WM_NULL,
                    WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                    WS_POPUP, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK,
                    WTS_SESSION_LOGOFF, WTS_SESSION_UNLOCK,
                },
            },
        },
        w,
    };

    const UNAVAILABLE: &str = "Не удалось подключиться к уведомлениям о блокировке Windows";
    const SUBCLASS: usize = 1;

    // Exactly one window per dedicated thread. Signal before returning to Windows:
    // the machine can suspend before the next iteration of the message pump.
    thread_local! {
        static SIGNAL: OnceCell<Box<dyn Fn(Event)>> = const { OnceCell::new() };
        static AUTOMATIC_RESUME: Cell<bool> = const { Cell::new(false) };
    }

    fn signal(event: Event) {
        SIGNAL.with(|slot| {
            if let Some(notify) = slot.get() {
                notify(event);
            }
        });
    }

    unsafe extern "system" fn receive(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
        _: usize,
        session: usize,
    ) -> LRESULT {
        if msg == WM_WTSSESSION_CHANGE {
            if lp as u32 == session as u32 {
                match wp as u32 {
                    WTS_SESSION_LOCK
                    | WTS_SESSION_LOGOFF
                    | WTS_CONSOLE_DISCONNECT
                    | WTS_REMOTE_DISCONNECT => signal(Event::Lock),
                    WTS_SESSION_UNLOCK => signal(Event::Unlock),
                    _ => {}
                }
            }
            return 0;
        }
        if msg == WM_POWERBROADCAST {
            match wp as u32 {
                PBT_APMSUSPEND => {
                    AUTOMATIC_RESUME.set(false);
                    signal(Event::Suspend);
                }
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMECRITICAL => {
                    AUTOMATIC_RESUME.set(true);
                    signal(Event::Resume);
                }
                // A user returning can generate a second notification for the
                // same wake. Accept a lone foreground resume as a fallback.
                PBT_APMRESUMESUSPEND => {
                    if !AUTOMATIC_RESUME.take() {
                        signal(Event::Resume);
                    }
                }
                _ => return unsafe { DefSubclassProc(hwnd, msg, wp, lp) },
            }
            return 1;
        }
        // Only the owning thread removes the subclass and destroys this HWND.
        if msg == WM_CLOSE {
            return 0;
        }
        unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
    }

    struct Window {
        hwnd: HWND,
        power: HPOWERNOTIFY,
    }

    impl Window {
        fn register(session: u32) -> Result<Self, &'static str> {
            // Message-only windows do not get broadcasts automatically. If
            // explicit subscription fails, keep WTS and receive broadcasts on
            // an invisible top-level window instead.
            let mut window = Self::create(session, HWND_MESSAGE)?;
            window.power = unsafe {
                RegisterSuspendResumeNotification(window.hwnd, DEVICE_NOTIFY_WINDOW_HANDLE)
            };
            if window.power == 0 {
                drop(window);
                return Self::create(session, null_mut());
            }
            Ok(window)
        }

        fn create(session: u32, parent: HWND) -> Result<Self, &'static str> {
            // SAFETY: STATIC is an OS window class. This window, subclass
            // and its registrations all belong to the current worker thread.
            unsafe {
                let hwnd = CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    w!("Static"),
                    w!("Videron session notifications"),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    parent,
                    null_mut(),
                    null_mut(),
                    null(),
                );
                if hwnd.is_null() {
                    return Err(UNAVAILABLE);
                }
                if SetWindowSubclass(hwnd, Some(receive), SUBCLASS, session as usize) == 0 {
                    DestroyWindow(hwnd);
                    return Err(UNAVAILABLE);
                }
                if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) == 0 {
                    RemoveWindowSubclass(hwnd, Some(receive), SUBCLASS);
                    DestroyWindow(hwnd);
                    return Err(UNAVAILABLE);
                }
                Ok(Self { hwnd, power: 0 })
            }
        }

        fn pump(&self, stop: &AtomicBool) {
            let mut msg = MSG::default();
            while !stop.load(Ordering::Acquire) {
                let result = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
                if result < 0 || stop.load(Ordering::Acquire) {
                    break;
                }
                // This worker has its own shutdown signal. A posted WM_QUIT
                // must not silently disable monitoring for the application.
                if result > 0 {
                    unsafe { DispatchMessageW(&msg) };
                }
            }
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                if self.power != 0 {
                    UnregisterSuspendResumeNotification(self.power);
                }
                WTSUnRegisterSessionNotification(self.hwnd);
                RemoveWindowSubclass(self.hwnd, Some(receive), SUBCLASS);
                DestroyWindow(self.hwnd);
            }
        }
    }

    pub(crate) struct Listener {
        // This is a Win32 identifier for cross-thread PostMessageW only.
        // Ownership and all window operations stay with the worker.
        handle: usize,
        session: u32,
        stop: Arc<AtomicBool>,
        worker: Option<JoinHandle<()>>,
    }

    impl Listener {
        /// Exercise the actual HWND and message queue in the hidden smoke
        /// test. This does not request a real Windows desktop lock.
        pub(crate) fn simulate_lock(&self) -> bool {
            self.simulate(Event::Lock)
        }

        pub(crate) fn simulate(&self, event: Event) -> bool {
            if !std::env::args_os().any(|arg| arg == "--smoke") {
                return false;
            }
            self.post(event)
        }

        fn post(&self, event: Event) -> bool {
            let (msg, wp, lp) = match event {
                Event::Lock => (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK, self.session),
                Event::Unlock => (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK, self.session),
                Event::Suspend => (WM_POWERBROADCAST, PBT_APMSUSPEND, 0),
                Event::Resume => (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC, 0),
            };
            unsafe { PostMessageW(self.handle as HWND, msg, wp as usize, lp as isize) != 0 }
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            unsafe { PostMessageW(self.handle as HWND, WM_NULL, 0, 0) };
            if let Some(worker) = self.worker.take()
                && worker.thread().id() != thread::current().id()
            {
                let _ = worker.join();
            }
        }
    }

    pub(crate) fn listen(
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Result<Listener, &'static str> {
        let mut session = 0;
        if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0 {
            return Err(UNAVAILABLE);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let (ready, registered) = mpsc::sync_channel(0);
        let worker = thread::Builder::new()
            .name("videron-session".into())
            .spawn(move || {
                SIGNAL.with(|slot| {
                    let _ = slot.set(Box::new(on_event));
                });
                let Ok(window) = Window::register(session) else {
                    return;
                };
                if ready.send(window.hwnd as usize).is_ok() {
                    window.pump(&stopping);
                }
            })
            .map_err(|_| UNAVAILABLE)?;
        // Do not wait indefinitely for Terminal Services during OS startup.
        // A worker finishing after the deadline must retire its own window.
        let handle = registered
            .recv_timeout(std::time::Duration::from_secs(3))
            .map_err(|_| UNAVAILABLE)?;
        Ok(Listener {
            handle,
            session,
            stop,
            worker: Some(worker),
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::{sync::mpsc::TryRecvError, time::Duration};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, IsWindowVisible, PBT_APMPOWERSTATUSCHANGE, SendMessageW, WTS_REMOTE_CONNECT,
        };

        #[test]
        fn current_session_only_and_clean_shutdown() {
            let (events, rx) = mpsc::channel();
            let listener = listen(move |event| {
                let _ = events.send(event);
            })
            .unwrap();
            let hwnd = listener.handle as HWND;
            let session = listener.session;
            let send = |change: u32, id: u32| unsafe {
                SendMessageW(hwnd, WM_WTSSESSION_CHANGE, change as usize, id as isize);
            };
            assert_ne!(unsafe { IsWindow(hwnd) }, 0);
            assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
            send(WTS_SESSION_UNLOCK, session.wrapping_add(1));
            send(WTS_SESSION_LOCK, session.wrapping_add(1));
            send(WTS_REMOTE_CONNECT, session);
            assert_eq!(rx.try_recv(), Err(TryRecvError::Empty));
            for event in [Event::Lock, Event::Unlock] {
                assert!(listener.post(event));
                assert_eq!(rx.recv_timeout(Duration::from_secs(3)), Ok(event));
            }
            for code in [
                WTS_SESSION_LOCK,
                WTS_CONSOLE_DISCONNECT,
                WTS_REMOTE_DISCONNECT,
                WTS_SESSION_LOGOFF,
            ] {
                send(code, session);
                assert_eq!(rx.try_recv(), Ok(Event::Lock));
            }
            send(WTS_SESSION_UNLOCK, session);
            assert_eq!(rx.try_recv(), Ok(Event::Unlock));
            assert_eq!(rx.try_recv(), Err(TryRecvError::Empty));

            let (done, ended) = mpsc::channel();
            thread::spawn(move || {
                drop(listener);
                done.send(()).unwrap();
            });
            ended.recv_timeout(Duration::from_secs(3)).unwrap();
            assert_eq!(rx.try_recv(), Err(TryRecvError::Disconnected));
            assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        }

        #[test]
        fn power_messages_signal_before_return_and_pair_wake_notifications() {
            let (events, rx) = mpsc::channel();
            let listener = listen(move |event| {
                let _ = events.send(event);
            })
            .unwrap();
            // Target this isolated listener, never HWND_BROADCAST.
            let send = |code: u32| unsafe {
                SendMessageW(listener.handle as HWND, WM_POWERBROADCAST, code as usize, 0)
            };
            send(PBT_APMPOWERSTATUSCHANGE);
            assert_eq!(rx.try_recv(), Err(TryRecvError::Empty));
            for _ in 0..2 {
                assert_eq!(send(PBT_APMSUSPEND), 1);
                assert_eq!(rx.try_recv(), Ok(Event::Suspend));
                assert_eq!(send(PBT_APMRESUMEAUTOMATIC), 1);
                assert_eq!(rx.try_recv(), Ok(Event::Resume));
                assert_eq!(send(PBT_APMRESUMESUSPEND), 1);
                assert_eq!(rx.try_recv(), Err(TryRecvError::Empty));
            }
            // A listener installed late may have missed suspend. A wake alone
            // still has to make it to the application.
            for code in [
                PBT_APMRESUMESUSPEND,
                PBT_APMRESUMECRITICAL,
                PBT_APMRESUMEAUTOMATIC,
            ] {
                assert_eq!(send(code), 1);
                assert_eq!(rx.try_recv(), Ok(Event::Resume));
            }
            for event in [Event::Suspend, Event::Resume] {
                assert!(listener.post(event));
                assert_eq!(rx.recv_timeout(Duration::from_secs(3)), Ok(event));
            }
            assert_eq!(rx.try_recv(), Err(TryRecvError::Empty));
        }
    }
}
