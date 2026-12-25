//! Adapt each new GPUI window at the native boundary. Keep process-wide
//! services, including platform-specific overrides of default methods, intact.
use futures_channel::oneshot;
use gpui::{Result, *};
use smallvec::SmallVec;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

struct ScaledPlatform {
    native: Rc<dyn Platform>,
    scale: Rc<super::State>,
}

pub(super) fn wrap(native: Rc<dyn Platform>, scale: Rc<super::State>) -> Rc<dyn Platform> {
    Rc::new(ScaledPlatform { native, scale })
}

type PathChoice<T> = oneshot::Receiver<Result<Option<T>>>;

// GPUI captures the active HWND synchronously, then shows the shell picker on
// its own STA thread. Never queue that capture on a later frame: by then the
// window on the other monitor may be active. A lost owner means cancellation.
fn path_choice<T>(has_owner: bool, show: impl FnOnce() -> PathChoice<T>) -> PathChoice<T> {
    if has_owner {
        return show();
    }
    let (send, receive) = oneshot::channel();
    let _ = send.send(Ok(None));
    receive
}

impl ScaledPlatform {
    fn can_prompt(&self) -> bool {
        !cfg!(windows)
            || self.native.active_window().is_some()
            || (cfg!(feature = "screenshots") && std::env::args_os().any(|a| a == "--smoke"))
    }
}

macro_rules! forward {
    ($( $(#[$attr:meta])* $name:ident($($arg:ident: $ty:ty),*) $(-> $out:ty)?; )*) => {
        $(
            $(#[$attr])*
            fn $name(&self, $($arg: $ty),*) $(-> $out)? {
                self.native.$name($($arg),*)
            }
        )*
    };
}

impl Platform for ScaledPlatform {
    fn open_window(
        &self,
        handle: AnyWindowHandle,
        options: WindowParams,
    ) -> Result<Box<dyn PlatformWindow>> {
        let native = self.native.open_window(handle, options)?;
        Ok(Box::new(super::ScaledWindow::new(
            native,
            self.scale.open(handle.window_id()),
        )))
    }

    fn prompt_for_paths(&self, options: PathPromptOptions) -> PathChoice<Vec<PathBuf>> {
        path_choice(self.can_prompt(), || self.native.prompt_for_paths(options))
    }

    fn prompt_for_new_path(
        &self,
        directory: &Path,
        suggested_name: Option<&str>,
    ) -> PathChoice<PathBuf> {
        path_choice(self.can_prompt(), || {
            self.native.prompt_for_new_path(directory, suggested_name)
        })
    }

    forward! {
        platform_info() -> PlatformInfo;
        background_executor() -> BackgroundExecutor;
        foreground_executor() -> ForegroundExecutor;
        text_system() -> Arc<dyn PlatformTextSystem>;
        run(on_finish_launching: Box<dyn FnOnce()>);
        quit();
        set_initial_windowing(request: WindowingRequest);
        request_windowing(request: WindowingRequest) -> Task<Result<()>>;
        restart(binary_path: Option<PathBuf>, arguments: Vec<OsString>);
        activate(ignoring_other_apps: bool);
        set_activation_policy(policy: ActivationPolicy);
        hide();
        hide_other_apps();
        unhide_other_apps();

        displays() -> Vec<Rc<dyn PlatformDisplay>>;
        primary_display() -> Option<Rc<dyn PlatformDisplay>>;
        on_displays_changed(callback: Box<dyn FnMut()>);
        active_window() -> Option<AnyWindowHandle>;
        window_stack() -> Option<Vec<AnyWindowHandle>>;
        is_screen_capture_supported() -> bool;
        screen_capture_sources() -> oneshot::Receiver<Result<Vec<Rc<dyn ScreenCaptureSource>>>>;
        window_appearance() -> WindowAppearance;
        set_window_appearance(appearance: Option<WindowAppearance>);
        button_layout() -> Option<WindowButtonLayout>;
        text_scale_factor() -> f32;
        on_text_scale_factor_change(callback: Box<dyn FnMut()>);

        open_url(url: &str);
        on_open_urls(callback: Box<dyn FnMut(Vec<String>)>);
        register_url_scheme(url: &str) -> Task<Result<()>>;
        can_select_mixed_files_and_dirs() -> bool;
        reveal_path(path: &Path);
        open_with_system(path: &Path);

        on_quit(callback: Box<dyn FnMut() -> bool>);
        on_reopen(callback: Box<dyn FnMut()>);
        on_system_sleep(callback: Box<dyn FnMut()>);
        on_system_wake(callback: Box<dyn FnMut()>);
        on_app_lifecycle(callback: Box<dyn FnMut(AppLifecyclePhase)>);
        on_memory_warning(callback: Box<dyn FnMut()>);
        gestures() -> Option<Rc<dyn PlatformGestures>>;

        set_menus(menus: Vec<Menu>, keymap: &Keymap);
        get_menus() -> Option<Vec<OwnedMenu>>;
        set_dock_menu(menu: Vec<MenuItem>, keymap: &Keymap);
        perform_dock_menu_action(action: usize);
        add_recent_document(path: &Path);
        update_jump_list(menus: Vec<MenuItem>, entries: Vec<SmallVec<[PathBuf; 2]>>) -> Task<Vec<SmallVec<[PathBuf; 2]>>>;
        on_app_menu_action(callback: Box<dyn FnMut(&dyn Action)>);
        on_will_open_app_menu(callback: Box<dyn FnMut()>);
        on_validate_app_menu_command(callback: Box<dyn FnMut(&dyn Action) -> bool>);

        debug_state() -> serde_json::Value;
        thermal_state() -> ThermalState;
        on_thermal_state_change(callback: Box<dyn FnMut()>);
        prevent_idle_sleep(reason: &str) -> Task<Result<ActivityGuard>>;
        power_mode() -> PowerMode;
        on_power_mode_change(callback: Box<dyn FnMut()>);
        set_app_identity(identifier: &str, name: &str);
        show_system_notification(notification: SystemNotification);
        dismiss_system_notification(tag: &str) -> Task<()>;
        on_system_notification_response(callback: Box<dyn FnMut(SystemNotificationResponse)>);

        compositor_name() -> &'static str;
        graphical_environment() -> Option<GraphicalEnvironment>;
        app_path() -> Result<PathBuf>;
        path_for_auxiliary_executable(name: &str) -> Result<PathBuf>;
        set_cursor_style(style: CursorStyle);
        hide_cursor_until_mouse_moves();
        is_cursor_visible() -> bool;
        should_auto_hide_scrollbars() -> bool;
        read_from_clipboard() -> Option<ClipboardItem>;
        write_to_clipboard(item: ClipboardItem);
        read_from_clipboard_async() -> Task<Result<Option<ClipboardItem>, ClipboardReadError>>;
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        read_from_primary() -> Option<ClipboardItem>;
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        write_to_primary(item: ClipboardItem);
        #[cfg(target_os = "macos")]
        read_from_find_pasteboard() -> Option<ClipboardItem>;
        #[cfg(target_os = "macos")]
        write_to_find_pasteboard(item: ClipboardItem);

        write_credentials(url: &str, username: &str, password: &[u8]) -> Task<Result<()>>;
        #[cfg(target_os = "macos")]
        write_credentials_if_not_exists(url: &str, username: &str, password: &[u8]) -> Task<Result<bool>>;
        read_credentials(url: &str) -> Task<Result<Option<(String, Vec<u8>)>>>;
        delete_credentials(url: &str) -> Task<Result<()>>;
        keyboard_layout() -> Box<dyn PlatformKeyboardLayout>;
        keyboard_mapper() -> Rc<dyn PlatformKeyboardMapper>;
        on_keyboard_layout_change(callback: Box<dyn FnMut()>);
    }
}

#[cfg(test)]
mod tests {
    use super::{PathChoice, path_choice};
    use futures_channel::oneshot;

    #[test]
    fn lost_owner_cancels_without_showing_an_orphan_picker() {
        let mut pick: PathChoice<()> = path_choice(false, || panic!("ownerless picker"));
        assert!(matches!(pick.try_recv(), Ok(Some(Ok(None)))));
    }

    #[test]
    fn picker_captures_owner_before_switch_and_preserves_async_cancellation() {
        let mut active = 1;
        let mut owner = None;
        let (send, receive) = oneshot::channel();
        let mut pick = path_choice(true, || {
            owner = Some(active);
            receive
        });
        active = 2;
        assert_eq!(owner, Some(1));
        assert_ne!(owner, Some(active));
        assert!(pick.try_recv().unwrap().is_none());
        send.send(Ok(Some("picked"))).unwrap();
        assert_eq!(pick.try_recv().unwrap().unwrap().unwrap(), Some("picked"));

        let (send, receive) = oneshot::channel();
        let pick: PathChoice<()> = path_choice(true, || receive);
        drop(pick);
        assert!(send.is_canceled());
    }
}
