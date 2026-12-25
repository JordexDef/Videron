use super::Result;
use std::sync::OnceLock;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{Error, w},
};

pub(super) struct Frame(pub HWND);
const RESIZE: u32 = WM_APP + 1;
const MOVE: u32 = WM_APP + 2;
const FOCUS: u32 = WM_APP + 3;
const TIMEOUT: usize = 1;

impl Frame {
    pub fn new() -> Result<Self> {
        static REGISTERED: OnceLock<bool> = OnceLock::new();
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None)?.0);
            let name = w!("Videron.Extension");
            if !REGISTERED.get_or_init(|| {
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(window_proc),
                    lpszClassName: name,
                    hInstance: instance,
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    ..Default::default()
                }) != 0
            }) {
                return Err("cannot register extension window".into());
            }
            let window = Self(CreateWindowExW(
                Default::default(),
                name,
                w!("Videron"),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                900,
                680,
                None,
                None,
                Some(instance),
                None,
            )?);
            window.arm_timeout(30_000)?;
            Ok(window)
        }
    }

    pub fn arm_timeout(&self, ms: u32) -> Result<()> {
        if unsafe { SetTimer(Some(self.0), TIMEOUT, ms, None) } == 0 {
            return Err(Error::from_thread().into());
        }
        Ok(())
    }

    pub fn show(&self, controller: &ICoreWebView2Controller) -> Result<()> {
        self.resize(controller)?;
        unsafe {
            KillTimer(Some(self.0), TIMEOUT)?;
            controller.SetIsVisible(true)?;
            #[cfg(not(test))]
            if !(cfg!(feature = "screenshots") && std::env::args_os().any(|a| a == "--smoke")) {
                let _ = ShowWindow(self.0, SW_SHOW);
            }
        }
        Ok(())
    }

    fn resize(&self, controller: &ICoreWebView2Controller) -> Result<()> {
        unsafe {
            let mut bounds = RECT::default();
            GetClientRect(self.0, &mut bounds)?;
            controller.SetBounds(bounds)?;
        }
        Ok(())
    }

    pub fn pump(&self, controller: &ICoreWebView2Controller) -> Result<bool> {
        let mut msg = MSG::default();
        unsafe {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                -1 => return Err(Error::from_thread().into()),
                0 if msg.wParam.0 != 0 => return Err("webview stopped".into()),
                0 => return Ok(false),
                _ => {}
            }
            match (msg.hwnd == self.0, msg.message) {
                (true, RESIZE) => self.resize(controller)?,
                (true, MOVE) => controller.NotifyParentWindowPositionChanged()?,
                (true, FOCUS) => {
                    controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)?
                }
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        Ok(true)
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Defer controller calls to the message pump. No borrowed Rust state is
    // stored on the native window or reentered from a COM callback.
    unsafe {
        match message {
            WM_CLOSE => PostQuitMessage(0),
            WM_TIMER if w.0 == TIMEOUT => PostQuitMessage(1),
            WM_SIZE | WM_MOVE | WM_SETFOCUS => {
                let action = match message {
                    WM_SIZE => RESIZE,
                    WM_MOVE => MOVE,
                    _ => FOCUS,
                };
                let _ = PostMessageW(Some(hwnd), action, WPARAM(0), LPARAM(0));
            }
            _ => return DefWindowProcW(hwnd, message, w, l),
        }
    }
    LRESULT(0)
}
