use super::Result;
use base64::prelude::*;
use std::{path::Path, sync::mpsc};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{Foundation::HWND, UI::WindowsAndMessaging::PostQuitMessage},
    core::{BOOL, HSTRING, Interface, PWSTR, w},
};

pub fn environment(
    profile: &Path,
    #[cfg(not(target_env = "msvc"))] loader: &super::loader::Loader,
) -> Result<ICoreWebView2Environment10> {
    let (tx, rx) = mpsc::channel();
    let handler =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |hr, env| {
            let _ = tx.send(hr.map(|_| env));
            Ok(())
        }));
    let options = CoreWebView2EnvironmentOptions::default();
    let path = HSTRING::from(profile.as_os_str());
    unsafe {
        options.set_exclusive_user_data_folder_access(true);
        // Additional defenses for browser features outside WebResourceRequested.
        options.set_additional_browser_arguments(
            concat!(
                "--disable-background-networking --disable-component-update --no-pings ",
                "--host-resolver-rules=\"MAP * ~NOTFOUND\" --proxy-server=127.0.0.1:0 ",
                "--proxy-bypass-list=<-loopback> --force-webrtc-ip-handling-policy=disable_non_proxied_udp"
            ).into(),
        );
    }
    let options: ICoreWebView2EnvironmentOptions = options.into();
    #[cfg(target_env = "msvc")]
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            windows::core::PCWSTR::null(),
            &path,
            &options,
            &handler,
        )?;
    }
    #[cfg(not(target_env = "msvc"))]
    loader.create(&path, &options, &handler)?;
    let env = wait_with_pump(rx)??
        .ok_or("missing WebView2 environment")?
        .cast::<ICoreWebView2Environment10>()?;
    // Refuse to use a shared profile even if policy overrides the path.
    let mut actual = PWSTR::null();
    unsafe { env.UserDataFolder(&mut actual)? };
    if Path::new(&take_pwstr(actual)).canonicalize()? != profile.canonicalize()? {
        return Err("WebView2 profile override".into());
    }
    Ok(env)
}

pub fn controller(env: &ICoreWebView2Environment10, hwnd: HWND) -> Result<ICoreWebView2Controller> {
    let (tx, rx) = mpsc::channel();
    let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |hr, ctl| {
        let _ = tx.send(hr.map(|_| ctl));
        Ok(())
    }));
    unsafe {
        let options = env.CreateCoreWebView2ControllerOptions()?;
        options.SetIsInPrivateModeEnabled(true)?;
        env.CreateCoreWebView2ControllerWithOptions(hwnd, &options, &handler)?;
    }
    Ok(wait_with_pump(rx)??.ok_or("missing WebView2 controller")?)
}

fn allow_once(expected: String) -> ICoreWebView2NavigationStartingEventHandler {
    let mut initial = true;
    NavigationStartingEventHandler::create(Box::new(move |_, args| unsafe {
        if let Some(args) = args {
            let mut uri = PWSTR::null();
            let allowed = initial && args.Uri(&mut uri).is_ok() && take_pwstr(uri) == expected;
            initial = false;
            args.SetCancel(!allowed)?;
            if !allowed {
                PostQuitMessage(1);
            }
        }
        Ok(())
    }))
}

pub fn configure(
    web: &ICoreWebView2,
    env: &ICoreWebView2Environment10,
    events: mpsc::SyncSender<String>,
) -> Result<()> {
    // All of these interfaces and registrations are mandatory. Fail closed
    // on older WebView2 versions before navigating to the trusted wrapper.
    let web = web.cast::<ICoreWebView2_22>()?;
    unsafe {
        let settings = web.Settings()?.cast::<ICoreWebView2Settings6>()?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        settings.SetAreBrowserAcceleratorKeysEnabled(false)?;
        settings.SetIsGeneralAutofillEnabled(false)?;
        settings.SetIsPasswordAutosaveEnabled(false)?;
        settings.SetIsSwipeNavigationEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetIsBuiltInErrorPageEnabled(false)?;
        settings.SetIsWebMessageEnabled(true)?;

        let mut token = 0;
        // NavigateToString reports the encoded document in NavigationStarting,
        // but the resulting document and message source are both about:blank.
        let wrapper = format!(
            "data:text/html;charset=utf-8;base64,{}",
            BASE64_STANDARD.encode(include_str!("../host.html"))
        );
        web.add_NavigationStarting(&allow_once(wrapper), &mut token)?;
        web.add_FrameNavigationStarting(&allow_once("about:srcdoc".into()), &mut token)?;
        web.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(|_, args| {
                let mut ok = BOOL::default();
                if let Some(args) = args {
                    args.IsSuccess(&mut ok)?;
                }
                if !ok.as_bool() {
                    PostQuitMessage(1);
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(|_, _| {
                PostQuitMessage(0);
                Ok(())
            })),
            &mut token,
        )?;
        web.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetCancel(true)?;
                    args.SetHandled(true)?;
                }
                PostQuitMessage(1);
                Ok(())
            })),
            &mut token,
        )?;
        web.add_LaunchingExternalUriScheme(
            &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetCancel(true)?;
                }
                PostQuitMessage(1);
                Ok(())
            })),
            &mut token,
        )?;
        web.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                }
                Ok(())
            })),
            &mut token,
        )?;

        // This overload also covers subframes. No local server, file access,
        // accepted network origin or navigation fallback is needed.
        let denied = env.CreateWebResourceResponse(None, 403, w!("Forbidden"), w!(""))?;
        web.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    args.SetResponse(&denied)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.AddWebResourceRequestedFilterWithRequestSourceKinds(
            w!("*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        )?;
        web.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(|_, _| {
                PostQuitMessage(1);
                Ok(())
            })),
            &mut token,
        )?;
        // Subscribe only on the top-level WebView. No ICoreWebView2Frame
        // message handler is ever installed for the extension's srcdoc.
        web.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut source = PWSTR::null();
                args.Source(&mut source)?;
                if take_pwstr(source) != "about:blank" {
                    PostQuitMessage(1);
                    return Ok(());
                }
                let mut raw = PWSTR::null();
                args.WebMessageAsJson(&mut raw)?;
                // Check UTF-16 length before allocating a Rust copy, then cap
                // the actual UTF-8 bytes queued for the application.
                const LIMIT: usize = 2 * 1024 * 1024;
                let message = CoTaskMemPWSTR::from(raw);
                if raw.is_null() || raw.len() > LIMIT {
                    PostQuitMessage(1);
                    return Ok(());
                }
                let json = message.to_string();
                if json.len() > LIMIT || !json.starts_with('{') || events.try_send(json).is_err() {
                    PostQuitMessage(1);
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}
