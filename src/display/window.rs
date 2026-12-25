//! Adapter for GPUI 0.3. Desktop bounds and raw handles stay native. GPUI
//! renders a device-pixel scene, so draw() needs no bitmap scaling.
use super::Scale;
use futures_channel::oneshot;
use gpui::*;
use raw_window_handle::{HandleError, HasDisplayHandle, HasWindowHandle};
use std::{path::Path, rc::Rc, sync::Arc};

pub(super) struct ScaledWindow {
    native: Box<dyn PlatformWindow>,
    scale: Rc<Scale>,
}
impl ScaledWindow {
    pub(super) fn new(native: Box<dyn PlatformWindow>, scale: Rc<Scale>) -> Self {
        scale.size.set(native.content_size());
        Self { native, scale }
    }
}
#[cfg(target_os = "linux")]
impl Drop for ScaledWindow {
    fn drop(&mut self) {
        // Both guest Wayland queues borrow the platform's display.
        self.scale.picker.release();
        self.scale.contacts.take();
    }
}

impl HasWindowHandle for ScaledWindow {
    fn window_handle(
        &self,
    ) -> std::result::Result<raw_window_handle::WindowHandle<'_>, HandleError> {
        self.native.window_handle()
    }
}
impl HasDisplayHandle for ScaledWindow {
    fn display_handle(
        &self,
    ) -> std::result::Result<raw_window_handle::DisplayHandle<'_>, HandleError> {
        self.native.display_handle()
    }
}

fn logical_input(mut event: PlatformInput, z: f32) -> PlatformInput {
    use PlatformInput::*;
    if z == 1. {
        return event;
    }
    match &mut event {
        MouseDown(e) => e.position = e.position / z,
        MouseUp(e) => e.position = e.position / z,
        MouseMove(e) => e.position = e.position / z,
        MouseExited(e) => e.position = e.position / z,
        MousePressure(e) => e.position = e.position / z,
        Pinch(e) => e.position = e.position / z,
        Touch(e) => e.position = e.position / z,
        LongPress(e) => {
            e.position = e.position / z;
            e.start_position = e.start_position / z
        }
        TouchDrag(e) => {
            e.position = e.position / z;
            e.start_position = e.start_position / z
        }
        BackGesture(e) => e.start_position = e.start_position / z,
        Scroll(e) => {
            e.position = e.position / z;
            if let ScrollDelta::Pixels(delta) = &mut e.delta {
                *delta = *delta / z;
            }
        }
        FileDrop(
            FileDropEvent::Entered { position, .. }
            | FileDropEvent::Pending { position }
            | FileDropEvent::Submit { position },
        ) => *position = *position / z,
        FileDrop(FileDropEvent::Exited | FileDropEvent::Ended)
        | KeyDown(_)
        | KeyUp(_)
        | ModifiersChanged(_) => {}
    }
    event
}
macro_rules! forward {
    ($( $(#[$attr:meta])* fn $method:ident(&$receiver:ident $(, $arg:ident:$kind:ty)* ) $( -> $out:ty )?; )*) => {
        $( $(#[$attr])* fn $method(&$receiver $(, $arg:$kind)* ) $( -> $out )? {
            $receiver.native.$method($($arg),*)
        })*
    }
}

impl PlatformWindow for ScaledWindow {
    fn content_size(&self) -> Size<Pixels> {
        self.native.content_size().map(|n| n / self.scale.factor())
    }
    fn scale_factor(&self) -> f32 {
        self.native.scale_factor() * self.scale.factor()
    }
    fn visual_viewport_bounds(&self) -> Bounds<Pixels> {
        self.native.visual_viewport_bounds() / self.scale.factor()
    }
    fn mouse_position(&self) -> Point<Pixels> {
        self.native.mouse_position() / self.scale.factor()
    }
    fn on_input(&self, mut callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        let scale = self.scale.clone();
        self.native.on_input(Box::new(move |event| {
            #[cfg(target_os = "linux")]
            let _pen = crate::pen_input::linux::annotate(&scale, &event);
            callback(logical_input(event, scale.factor()))
        }))
    }
    fn on_resize(&self, mut callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        let scale = self.scale.clone();
        self.native.on_resize(Box::new(move |size, dpi| {
            #[cfg(target_os = "linux")]
            crate::pen_input::linux::resize(&scale, dpi);
            scale.size.set(size);
            let z = scale.factor();
            callback(size.map(|n| n / z), dpi * z)
        }))
    }
    fn show_window_menu(&self, position: Point<Pixels>) {
        self.native.show_window_menu(position * self.scale.factor())
    }
    fn on_hit_test_native_view(
        &self,
        mut callback: Box<dyn FnMut(Point<Pixels>) -> Option<NativeViewId>>,
    ) {
        let scale = self.scale.clone();
        self.native
            .on_hit_test_native_view(Box::new(move |pos| callback(pos / scale.factor())))
    }
    unsafe fn attach_native_view(
        &self,
        id: NativeViewId,
        view: std::ptr::NonNull<std::ffi::c_void>,
    ) -> Option<Box<dyn std::any::Any>> {
        // SAFETY: GPUI owns both values and the adapter passes them through unchanged.
        unsafe { self.native.attach_native_view(id, view) }
    }
    fn resize(&mut self, sz: Size<Pixels>) {
        self.native.resize(sz)
    }
    fn set_input_handler(&mut self, h: PlatformInputHandler) {
        self.native.set_input_handler(h)
    }
    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.native.take_input_handler()
    }
    fn set_text_input_configuration(&mut self, c: TextInputConfiguration) {
        self.native.set_text_input_configuration(c)
    }
    fn set_title(&mut self, title: &str) {
        self.native.set_title(title)
    }
    fn set_edited(&mut self, b: bool) {
        self.native.set_edited(b)
    }
    fn set_app_id(&mut self, id: &str) {
        self.native.set_app_id(id)
    }
    fn map_window(&mut self) -> gpui::Result<()> {
        self.native.map_window()
    }
    forward! {
        fn bounds(&self)->Bounds<Pixels>;
        fn is_maximized(&self)->bool;
        fn window_bounds(&self)->WindowBounds;
        fn inner_window_bounds(&self)->WindowBounds;
        fn on_visual_viewport_changed(&self,cb:Box<dyn FnMut()>);
        fn prepare_frame(&self)->bool;

        fn appearance(&self)->WindowAppearance;
        fn display(&self)->Option<Rc<dyn PlatformDisplay>>;
        fn modifiers(&self)->Modifiers;
        fn capslock(&self)->Capslock;



        fn prompt(&self,level:PromptLevel,msg:&str,detail:Option<&str>,answers:&[PromptButton])->Option<oneshot::Receiver<usize>>;
        fn activate(&self);
        fn request_attention(&self);
        fn is_active(&self)->bool;
        fn visibility(&self)->WindowVisibility;
        fn is_hovered(&self)->bool;
        fn background_appearance(&self)->WindowBackgroundAppearance;

        fn set_background_appearance(&self,a:WindowBackgroundAppearance);
        fn minimize(&self);
        fn zoom(&self);
        fn toggle_fullscreen(&self);
        fn is_fullscreen(&self)->bool;
        fn debug_state(&self)->serde_json::Value;
        fn frame_waker(&self)->Option<Rc<dyn Fn()>>;
        fn on_request_frame(&self,f:Box<dyn FnMut(RequestFrameOptions)>);
        fn on_active_status_change(&self,f:Box<dyn FnMut(bool)>);
        fn on_visibility_change(&self,f:Box<dyn FnMut(WindowVisibility)>);
        fn on_hover_status_change(&self,f:Box<dyn FnMut(bool)>);
        fn on_moved(&self,f:Box<dyn FnMut()>);
        fn on_display_changed(&self,f:Box<dyn FnMut()>);
        fn on_should_close(&self,f:Box<dyn FnMut()->bool>);
        fn on_hit_test_window_control(&self,f:Box<dyn FnMut()->Option<WindowControlArea>>);
        fn on_close(&self,f:Box<dyn FnOnce()>);
        fn set_focused_native_view(&self,id:Option<NativeViewId>);
        fn on_native_view_focused(&self,f:Box<dyn FnMut(NativeViewId)>);
        fn on_key_down_before_native_view(&self,f:Box<dyn FnMut(KeyDownEvent)->bool>);
        fn on_appearance_changed(&self,f:Box<dyn FnMut()>);
        fn on_button_layout_changed(&self,f:Box<dyn FnMut()>);
        fn draw(&self,scene:&Scene);
        fn schedule_frame(&self);
        fn sprite_atlas(&self)->Arc<dyn PlatformAtlas>;
        fn is_subpixel_rendering_supported(&self)->bool;
        fn get_title(&self)->String;
        fn tabbed_windows(&self)->Option<Vec<SystemWindowTab>>;
        fn tab_bar_visible(&self)->bool;

        fn set_document_path(&self,path:Option<&Path>);
        fn can_preview_files(&self)->bool;
        fn preview_file(&self,path:&Path,keys:Vec<KeybindingKeystroke>);
        fn toggle_simple_fullscreen(&self);
        fn is_simple_fullscreen(&self)->bool;
        #[cfg(target_os="macos")]
        fn set_traffic_light_position(&self,pos:Point<Pixels>);
        #[cfg(target_os="macos")]
        fn set_native_titlebar_visibility(&self,visible:bool);
        fn show_character_palette(&self);
        fn titlebar_double_click(&self,resizable:bool,minimizable:bool);
        fn on_move_tab_to_new_window(&self,f:Box<dyn FnMut()>);
        fn on_merge_all_windows(&self,f:Box<dyn FnMut()>);
        fn on_select_previous_tab(&self,f:Box<dyn FnMut()>);
        fn on_select_next_tab(&self,f:Box<dyn FnMut()>);
        fn on_toggle_tab_bar(&self,f:Box<dyn FnMut()>);
        fn merge_all_windows(&self);
        fn move_tab_to_new_window(&self);
        fn toggle_window_tab_overview(&self);
        fn set_tabbing_identifier(&self,id:Option<String>);
        fn native_window_state(&self)->Option<Vec<u8>>;
        fn restore_native_window_state(&self,state:&[u8]);
        #[cfg(windows)]
        fn get_raw_handle(&self)->windows::Win32::Foundation::HWND;
        fn request_decorations(&self,d:WindowDecorations);
        fn start_window_move(&self);
        fn can_start_external_drag(&self)->bool;
        fn start_external_drag(&self,payload:&ExternalDragPayload)->bool;
        fn start_window_resize(&self,edge:ResizeEdge);
        fn set_exclusive_zone(&self,zone:Pixels);
        fn set_input_region(&self,region:Option<&[Bounds<Pixels>]>);
        fn window_decorations(&self)->Decorations;


        fn window_controls(&self)->WindowControls;
        fn set_client_inset(&self,inset:Pixels);
        fn set_client_corner_radii(&self,radii:Corners<Pixels>);
        fn gpu_specs(&self)->Option<GpuSpecs>;
        fn update_ime_position(&self,bounds:Bounds<Pixels>);
        fn insets(&self)->WindowInsets;
        fn on_insets_changed(&self,f:Box<dyn FnMut(WindowInsets)>);
        fn set_back_handler(&self,f:Box<dyn FnMut()>);
        fn set_back_enabled(&self,b:bool);
        fn show_soft_keyboard(&self);
        fn hide_soft_keyboard(&self);
        fn text_input_state_changed(&self,change:TextInputStateChange);
        fn play_system_bell(&self);
        fn a11y_init(&self,callbacks:A11yCallbacks);
        fn a11y_tree_update(&self,tree:accesskit::TreeUpdate);
        fn a11y_update_window_bounds(&self);
    }

    #[cfg(feature = "screenshots")]
    fn render_to_image(&self, scene: &Scene) -> gpui::Result<image::RgbaImage> {
        #[cfg(target_os = "linux")]
        if std::env::var("VD_TEST_XCLIP").as_deref() == Ok("isolated") {
            self.native.draw(scene);
            return x11_capture::client(self);
        }
        self.native.render_to_image(scene)
    }
}

#[cfg(all(feature = "screenshots", target_os = "linux"))]
#[path = "x11_capture.rs"]
mod x11_capture;

#[cfg(test)]
mod tests {
    use super::logical_input;
    use gpui::{
        FileDropEvent, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, ScrollDelta,
        ScrollEvent, point, px,
    };
    #[test]
    fn pointer_and_drop_convert_to_same_logical_position_at_every_zoom() {
        for n in (80..=150).step_by(10) {
            let z = n as f32 / 100.;
            let logical = point(px(362.), px(43.));
            let native = logical * z;
            for e in [
                PlatformInput::MouseDown(MouseDownEvent {
                    position: native,
                    ..Default::default()
                }),
                PlatformInput::MouseUp(MouseUpEvent {
                    position: native,
                    ..Default::default()
                }),
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: native,
                    ..Default::default()
                }),
                PlatformInput::FileDrop(FileDropEvent::Submit { position: native }),
            ] {
                let actual = match logical_input(e, z) {
                    PlatformInput::MouseDown(e) => e.position,
                    PlatformInput::MouseUp(e) => e.position,
                    PlatformInput::MouseMove(e) => e.position,
                    PlatformInput::FileDrop(FileDropEvent::Submit { position }) => position,
                    _ => unreachable!(),
                };
                assert!((actual.x - logical.x).abs() < px(0.001));
                assert!((actual.y - logical.y).abs() < px(0.001));
            }
        }
    }
    #[test]
    fn wheel_line_units_stay_independent_of_ui_zoom() {
        let position = point(px(50.), px(25.));
        for delta in [
            ScrollDelta::Pixels(position),
            ScrollDelta::Lines(point(1., -2.)),
        ] {
            let event = PlatformInput::Scroll(ScrollEvent {
                position,
                delta,
                ..Default::default()
            });
            let PlatformInput::Scroll(result) = logical_input(event, 1.25) else {
                unreachable!()
            };
            assert_eq!(result.position, position / 1.25);
            match result.delta {
                ScrollDelta::Pixels(p) => assert_eq!(p, position / 1.25),
                ScrollDelta::Lines(p) => assert_eq!(p, point(1., -2.)),
            }
        }
    }
}
