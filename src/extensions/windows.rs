//! One isolated STA and WebView2 environment per active extension. The only
//! shared state is a bounded reply queue and the worker's message queue ID.
use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::{
    Win32::{
        Foundation::{LPARAM, WPARAM},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            Threading::GetCurrentThreadId,
        },
        UI::WindowsAndMessaging::*,
    },
    core::{HSTRING, Interface, PWSTR},
};

mod browser;
mod frame;
#[cfg(not(target_env = "msvc"))]
mod loader;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
enum Worker {
    #[default]
    Starting,
    Running(u32),
    Stopped,
}

impl Worker {
    fn wake(&self, message: u32) -> std::result::Result<(), &'static str> {
        match self {
            Self::Starting => Ok(()),
            Self::Stopped => Err("extension closed"),
            // The thread clears its ID under this same lock before exiting.
            Self::Running(id) => unsafe {
                PostThreadMessageW(*id, message, WPARAM(0), LPARAM(0))
                    .map_err(|_| "extension unavailable")
            },
        }
    }
}

pub struct Host {
    worker: Arc<Mutex<Worker>>,
    replies: mpsc::SyncSender<String>,
}

impl Host {
    /// Only the trusted host document runs at the top level. The extension's
    /// markup must arrive separately in a videron:init message.
    pub fn open(
        html: String,
        on_event: impl Fn(String) + Send + 'static,
    ) -> std::result::Result<Self, &'static str> {
        if html != include_str!("host.html") {
            return Err("untrusted extension host");
        }
        let (replies, pending) = mpsc::sync_channel(32);
        let host = Self {
            worker: Arc::default(),
            replies,
        };
        let worker = host.worker.clone();
        thread::Builder::new()
            .name("videron-extension".into())
            .spawn(move || {
                let profile = tempfile::Builder::new()
                    .prefix("videron-webview-")
                    .tempdir();
                let result = match &profile {
                    Ok(dir) => run(&html, dir.path(), &worker, pending, &on_event),
                    Err(_) => Err("temporary profile unavailable".into()),
                };
                let previous = std::mem::replace(&mut *worker.lock().unwrap(), Worker::Stopped);
                if !matches!(previous, Worker::Stopped) {
                    #[cfg(test)]
                    if let Err(err) = &result {
                        eprintln!("WebView2 host failed: {err:?}");
                    }
                    on_event(if result.is_ok() {
                        r#"{"type":"videron:back"}"#.into()
                    } else {
                        r#"{"type":"videron:error"}"#.into()
                    });
                }
                // Edge may briefly retain the profile's handles after Close.
                if let Ok(dir) = profile {
                    for wait in [100, 200, 400, 800, 1600, 2000] {
                        thread::sleep(Duration::from_millis(wait));
                        if std::fs::remove_dir_all(dir.path()).is_ok() {
                            break;
                        }
                    }
                }
            })
            .map_err(|_| "cannot start extension")?;
        Ok(host)
    }

    pub fn send(&self, json: &str) -> std::result::Result<(), &'static str> {
        self.send_owned(json.to_owned())
    }
    pub fn send_owned(&self, json: String) -> std::result::Result<(), &'static str> {
        if json.contains('\0') {
            return Err("invalid web message");
        }
        let worker = self.worker.lock().unwrap();
        self.replies
            .try_send(json)
            .map_err(|_| "extension unavailable")?;
        worker.wake(WM_NULL)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let mut worker = self.worker.lock().unwrap();
        let _ = worker.wake(WM_QUIT);
        *worker = Worker::Stopped;
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

struct Browser<'a> {
    controller: ICoreWebView2Controller,
    environment: &'a ICoreWebView2Environment10,
    frame: &'a frame::Frame,
}
impl Drop for Browser<'_> {
    fn drop(&mut self) {
        // The last controller closes asynchronously. Pump this STA until
        // WebView2 has released the profile, with a bounded fallback for
        // crashed renderers and machines shutting down.
        let (tx, rx) = mpsc::channel();
        let handler =
            webview2_com::BrowserProcessExitedEventHandler::create(Box::new(move |_, _| {
                let _ = tx.send(());
                Ok(())
            }));
        unsafe {
            let _ = ShowWindow(self.frame.0, SW_HIDE);
            let mut token = 0;
            let registered = self
                .environment
                .add_BrowserProcessExited(&handler, &mut token);
            let _ = self.controller.Close();
            if registered.is_ok() {
                if self.frame.arm_timeout(5_000).is_ok() {
                    let _ = webview2_com::wait_with_pump(rx);
                }
                let _ = self.environment.remove_BrowserProcessExited(token);
            }
        }
    }
}

fn run(
    html: &str,
    profile: &std::path::Path,
    worker: &Mutex<Worker>,
    pending: mpsc::Receiver<String>,
    on_event: &impl Fn(String),
) -> Result<()> {
    // All COM objects and Win32 window handles below live on this STA only.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let _com = Apartment;
    let frame = frame::Frame::new()?;
    {
        let mut state = worker.lock().unwrap();
        if matches!(*state, Worker::Stopped) {
            return Ok(());
        }
        *state = Worker::Running(unsafe { GetCurrentThreadId() });
    }

    #[cfg(not(target_env = "msvc"))]
    let loader = loader::Loader::new()?;
    let environment = browser::environment(
        profile,
        #[cfg(not(target_env = "msvc"))]
        &loader,
    )?;
    let browser = Browser {
        controller: browser::controller(&environment, frame.0)?,
        environment: &environment,
        frame: &frame,
    };
    let controller = &browser.controller;
    let web = unsafe { controller.CoreWebView2()? };
    let (events, incoming) = mpsc::sync_channel(32);
    browser::configure(&web, &environment, events)?;
    unsafe {
        controller
            .cast::<ICoreWebView2Controller4>()?
            .SetAllowExternalDrop(false)?;
        web.NavigateToString(&HSTRING::from(html))?;
    }
    if matches!(*worker.lock().unwrap(), Worker::Stopped) {
        return Ok(());
    }
    frame.show(controller)?;

    loop {
        if matches!(*worker.lock().unwrap(), Worker::Stopped) {
            return Ok(());
        }
        for event in incoming.try_iter() {
            on_event(event);
        }
        for json in pending.try_iter() {
            unsafe {
                let mut source = PWSTR::null();
                web.Source(&mut source)?;
                if webview2_com::take_pwstr(source) != "about:blank" {
                    return Err("unexpected WebView2 origin".into());
                }
                web.PostWebMessageAsJson(&HSTRING::from(json))?;
            }
        }
        if !frame.pump(controller)? {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests;
