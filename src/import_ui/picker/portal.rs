//! GPUI's Linux picker doesn't expose filters. Pass the original XID or the
//! initiating Wayland toplevel's xdg-foreign handle to the same ashpd portal.
use super::{
    Answer, Context, MapView, Mode, OPEN_ERROR, PathBuf, SAVE_ERROR, Task, Window, with_extension,
};
use ashpd::{
    Error, Uri, WindowIdentifier,
    desktop::{
        ResponseError,
        file_chooser::{FileFilter, OpenFileRequest, SaveFileRequest, SelectedFiles},
    },
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
pub(crate) use wayland::WaylandPicker;

fn filter(mode: Mode) -> FileFilter {
    let mut filter = if mode == Mode::Zip {
        FileFilter::new("ZIP")
    } else {
        FileFilter::new("Markdown / CSV / TSV / Excalidraw / ZIP")
    };
    if mode != Mode::Zip {
        for suffix in ["md", "markdown", "csv", "tsv", "excalidraw"] {
            filter = filter
                .glob(&format!("*.{suffix}"))
                .glob(&format!("*.{}", suffix.to_ascii_uppercase()));
        }
    }
    filter.glob("*.zip").glob("*.ZIP")
}

fn local_paths(uris: &[Uri]) -> Option<Vec<PathBuf>> {
    uris.iter()
        .map(|uri| {
            let url = url::Url::parse(uri.as_str()).ok()?;
            if url.scheme() != "file" {
                return None;
            }
            url.to_file_path().ok()
        })
        .collect()
}

fn selection(result: Result<SelectedFiles, Error>, error: &'static str) -> Answer<Vec<PathBuf>> {
    match result {
        Ok(files) if files.uris().is_empty() => Ok(None),
        Ok(files) => local_paths(files.uris()).map(Some).ok_or(error),
        Err(Error::Response(ResponseError::Cancelled)) => Ok(None),
        Err(_) => Err(error),
    }
}

enum Owner {
    X11(std::os::raw::c_ulong),
    Wayland(wayland::Lease),
}

// Only an unsupported backend falls back to GPUI. Losing the initiating
// window or cancelling must never open a second or unparented dialog.
fn prompt<T: 'static>(
    w: &Window,
    cx: &mut Context<MapView>,
    error: &'static str,
    send: impl AsyncFnOnce(WindowIdentifier) -> Result<SelectedFiles, Error> + 'static,
    convert: fn(Vec<PathBuf>) -> Option<T>,
    fallback: impl FnOnce(&mut gpui::App) -> Task<Answer<T>> + 'static,
) -> Task<Answer<T>> {
    let origin = w.window_handle();
    if crate::session::smoke(cx) || !w.is_window_active() || cx.active_window() != Some(origin) {
        return Task::ready(Ok(None));
    }
    let parent = match HasWindowHandle::window_handle(w).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Xcb(x)) => Owner::X11(x.window.get().into()),
        Ok(RawWindowHandle::Xlib(x)) if x.window != 0 => Owner::X11(x.window),
        Ok(RawWindowHandle::Wayland(_)) => match wayland::Lease::start(w, cx) {
            Some(lease) => Owner::Wayland(lease),
            None => return Task::ready(Ok(None)),
        },
        _ => return Task::ready(Ok(None)),
    };
    let ticket = crate::session::epoch(cx);
    cx.spawn(async move |view, cx| {
        let identifier = match parent {
            Owner::X11(xid) => Ok(Some(WindowIdentifier::from_xid(xid))),
            Owner::Wayland(ref lease) => lease.identifier(cx).await,
        };
        if view.upgrade().is_none()
            || !cx.update(|cx| {
                crate::session::valid(ticket, cx) && cx.active_window() == Some(origin)
            })
        {
            return Ok(None);
        }
        let Some(identifier) = identifier.map_err(|_| error)? else {
            drop(parent);
            return cx.update(fallback).await;
        };
        let result = send(identifier).await;
        drop(parent);
        match selection(result, error)? {
            Some(paths) => convert(paths).map(Some).ok_or(error),
            None => Ok(None),
        }
    })
}

pub(super) fn open(
    mode: Mode,
    w: &Window,
    cx: &mut Context<MapView>,
) -> Task<Answer<Vec<PathBuf>>> {
    let title = crate::tr_owned(if mode == Mode::Zip {
        "ZIP-архив"
    } else {
        "Выбрать документы"
    });
    let mask = filter(mode);
    let request = OpenFileRequest::default()
        .modal(true)
        .title(title.as_str())
        .accept_label(crate::tr("Выбрать").as_str())
        .multiple(mode == Mode::Files)
        .directory(false)
        .filter(mask.clone())
        .current_filter(mask);
    prompt(
        w,
        cx,
        OPEN_ERROR,
        async move |parent| request.identifier(parent).send().await?.response(),
        Some,
        move |cx| super::platform_import(Some(mode), cx),
    )
}

pub(super) fn save(
    name: String,
    dir: PathBuf,
    w: &Window,
    cx: &mut Context<MapView>,
) -> Task<Answer<PathBuf>> {
    let mask = filter(Mode::Zip);
    let request = SaveFileRequest::default()
        .modal(true)
        .title(crate::tr("Сохранить ZIP-архив").as_str())
        .filter(mask.clone())
        .current_filter(mask)
        .current_name(name.as_str())
        .current_folder(&dir);
    prompt(
        w,
        cx,
        SAVE_ERROR,
        async move |parent| request?.identifier(parent).send().await?.response(),
        |mut paths| paths.pop().map(with_extension),
        move |cx| super::platform_save(&name, &dir, cx),
    )
}

// ashpd's raw-handle constructor sends the borrowed surface to a detached
// worker. Use a private queue on GPUI's display instead. GPUI reads the socket,
// and the foreground task only drains this queue while acquiring the handle.
mod wayland {
    use super::{HasWindowHandle, RawWindowHandle, Window, WindowIdentifier};
    use crate::display::{Display, Scale};
    use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    use std::{cell::RefCell, rc::Rc, task::Poll, time::Duration};
    use wayland_backend::client::{Backend, ObjectId, WaylandError};
    use wayland_client::{
        Connection, Dispatch, EventQueue, Proxy, QueueHandle,
        protocol::{wl_callback, wl_registry, wl_surface::WlSurface},
    };
    use wayland_protocols::xdg::foreign::{
        zv1::client::{zxdg_exported_v1 as v1, zxdg_exporter_v1::ZxdgExporterV1},
        zv2::client::{zxdg_exported_v2 as v2, zxdg_exporter_v2::ZxdgExporterV2},
    };

    #[derive(Default)]
    pub(crate) struct WaylandPicker(RefCell<Option<Export>>);
    impl WaylandPicker {
        pub(crate) fn release(&self) {
            self.0.take();
        }
    }

    pub(super) struct Lease(Rc<Scale>);
    impl Drop for Lease {
        fn drop(&mut self) {
            self.0.picker.release();
        }
    }

    impl Lease {
        pub(super) fn start(w: &Window, cx: &gpui::App) -> Option<Self> {
            let scale = Display::window(w, cx);
            let (RawWindowHandle::Wayland(win), RawDisplayHandle::Wayland(display)) = (
                HasWindowHandle::window_handle(w).ok()?.as_raw(),
                HasDisplayHandle::display_handle(w).ok()?.as_raw(),
            ) else {
                return None;
            };
            if scale.picker.0.borrow().is_some() {
                return None;
            }
            // SAFETY: Both pointers come from the same live GPUI window.
            // Only its picker slot holds the guest queue and surface. The
            // slot is cleared by ScaledWindow::drop before the native window
            // and display can be destroyed, even if the task outlives them.
            let (backend, id) = unsafe {
                (
                    Backend::from_foreign_display(display.display.as_ptr().cast()),
                    ObjectId::from_ptr(WlSurface::interface(), win.surface.as_ptr().cast()).ok()?,
                )
            };
            let conn = Connection::from_backend(backend);
            let surface = WlSurface::from_id(&conn, id).ok()?;
            let queue = conn.new_event_queue();
            let registry = conn.display().get_registry(&queue.handle(), ());
            conn.display().sync(&queue.handle(), ());
            scale.picker.0.replace(Some(Export {
                queue,
                registry,
                surface,
                state: State::default(),
                exported: None,
            }));
            Some(Self(scale))
        }

        pub(super) async fn identifier(
            &self,
            cx: &gpui::AsyncApp,
        ) -> Result<Option<WindowIdentifier>, ()> {
            // Two compositor replies, normally a few milliseconds. Never
            // block the UI or hold a RefCell borrow while waiting for either.
            for _ in 0..200 {
                let ready = self.0.picker.0.borrow_mut().as_mut().ok_or(())?.advance()?;
                if let Poll::Ready(value) = ready {
                    return Ok(value);
                }
                cx.background_executor()
                    .timer(Duration::from_millis(10))
                    .await;
            }
            Err(())
        }
    }

    enum Exported {
        V1(v1::ZxdgExportedV1),
        V2(v2::ZxdgExportedV2),
    }

    struct Export {
        queue: EventQueue<State>,
        registry: wl_registry::WlRegistry,
        surface: WlSurface,
        state: State,
        exported: Option<Exported>,
    }

    impl Drop for Export {
        fn drop(&mut self) {
            match self.exported.take() {
                Some(Exported::V1(proxy)) => proxy.destroy(),
                Some(Exported::V2(proxy)) => proxy.destroy(),
                None => return,
            }
            let _ = self.queue.flush();
        }
    }

    impl Export {
        fn advance(&mut self) -> Result<Poll<Option<WindowIdentifier>>, ()> {
            self.queue
                .dispatch_pending(&mut self.state)
                .map_err(|_| ())?;
            if self.state.discovered && self.exported.is_none() {
                let q = self.queue.handle();
                self.exported = Some(if let Some(name) = self.state.v2 {
                    let exporter = self.registry.bind::<ZxdgExporterV2, _, _>(name, 1, &q, ());
                    let proxy = exporter.export_toplevel(&self.surface, &q, ());
                    exporter.destroy();
                    Exported::V2(proxy)
                } else if let Some(name) = self.state.v1 {
                    let exporter = self.registry.bind::<ZxdgExporterV1, _, _>(name, 1, &q, ());
                    let proxy = exporter.export(&self.surface, &q, ());
                    exporter.destroy();
                    Exported::V1(proxy)
                } else {
                    // Registry sync confirmed that neither protocol exists.
                    return Ok(Poll::Ready(None));
                });
            }
            if let Err(e) = self.queue.flush()
                && !matches!(e, WaylandError::Io(ref io) if io.kind() == std::io::ErrorKind::WouldBlock)
            {
                return Err(());
            }
            match self.state.handle.take() {
                Some(s) if s.is_empty() => Err(()),
                Some(s) => Ok(Poll::Ready(Some(
                    WindowIdentifier::from_xdg_foreign_exported(s),
                ))),
                None => Ok(Poll::Pending),
            }
        }
    }

    #[derive(Default)]
    struct State {
        v1: Option<u32>,
        v2: Option<u32>,
        discovered: bool,
        handle: Option<String>,
    }
    impl Dispatch<wl_registry::WlRegistry, ()> for State {
        fn event(
            state: &mut Self,
            _: &wl_registry::WlRegistry,
            e: wl_registry::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let wl_registry::Event::Global {
                name, interface, ..
            } = e
            {
                match interface.as_str() {
                    "zxdg_exporter_v1" => state.v1 = Some(name),
                    "zxdg_exporter_v2" => state.v2 = Some(name),
                    _ => (),
                }
            }
        }
    }
    impl Dispatch<wl_callback::WlCallback, ()> for State {
        fn event(
            state: &mut Self,
            _: &wl_callback::WlCallback,
            _: wl_callback::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            state.discovered = true;
        }
    }
    wayland_client::delegate_noop!(State:ignore ZxdgExporterV1);
    wayland_client::delegate_noop!(State:ignore ZxdgExporterV2);
    impl Dispatch<v1::ZxdgExportedV1, ()> for State {
        fn event(
            state: &mut Self,
            _: &v1::ZxdgExportedV1,
            e: v1::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let v1::Event::Handle { handle } = e {
                state.handle = Some(handle);
            }
        }
    }
    impl Dispatch<v2::ZxdgExportedV2, ()> for State {
        fn event(
            state: &mut Self,
            _: &v2::ZxdgExportedV2,
            e: v2::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let v2::Event::Handle { handle } = e {
                state.handle = Some(handle);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Requires a private Wayland compositor with xdg-foreign"]
    fn file_picker_wayland_exports_owned_surface() {
        use gpui::{AppContext, Application, EmptyView, WindowOptions};
        use std::{cell::Cell, rc::Rc};

        assert_eq!(std::env::var("VD_TEST_WAYLAND").as_deref(), Ok("isolated"));
        let display = crate::display::Display::default();
        let platform = display.platform(gpui_platform::current_platform(false));
        let done = Rc::new(Cell::new(false));
        let check = done.clone();
        Application::with_platform(platform).run(move |cx| {
            cx.set_global(display);
            cx.spawn(async move |cx| {
                let owner = cx
                    .open_window(WindowOptions::default(), |_, cx| cx.new(|_| EmptyView))
                    .await
                    .unwrap();
                let acquire = |cx: &mut gpui::AsyncApp| {
                    owner
                        .update(cx, |_, w, cx| wayland::Lease::start(w, cx))
                        .unwrap()
                };
                // Cancelling before the registry reply frees the slot.
                drop(acquire(cx).unwrap());
                let lease = acquire(cx).unwrap();
                assert!(acquire(cx).is_none());
                let id = lease.identifier(cx).await.unwrap().expect("xdg-foreign");
                assert!(
                    id.to_string()
                        .strip_prefix("wayland:")
                        .is_some_and(|s| !s.is_empty())
                );
                drop(lease);
                let pending = acquire(cx).unwrap();
                owner.update(cx, |_, w, _| w.remove_window()).unwrap();
                assert!(pending.identifier(cx).await.is_err());
                check.set(true);
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
        assert!(done.get());
    }

    #[test]
    fn file_picker_portal_limits_document_and_archive_masks() {
        for mode in [Mode::Files, Mode::File] {
            let docs = filter(mode);
            assert_eq!(
                docs.pattern_filters(),
                [
                    "*.md",
                    "*.MD",
                    "*.markdown",
                    "*.MARKDOWN",
                    "*.csv",
                    "*.CSV",
                    "*.tsv",
                    "*.TSV",
                    "*.excalidraw",
                    "*.EXCALIDRAW",
                    "*.zip",
                    "*.ZIP",
                ]
            );
            assert!(docs.mimetype_filters().is_empty());
        }
        assert_eq!(filter(Mode::Zip).pattern_filters(), ["*.zip", "*.ZIP"]);
    }

    #[test]
    fn file_picker_portal_preserves_order_and_distinguishes_cancel_from_error() {
        let uri = |s: &str| Uri::parse(s).unwrap();
        let first = uri("file:///tmp/%D0%9C%D0%BE%D0%B9%20file.MD");
        assert_eq!(
            local_paths(&[first.clone(), uri("file:///tmp/other.tsv")]).unwrap(),
            [
                PathBuf::from("/tmp/Мой file.MD"),
                PathBuf::from("/tmp/other.tsv")
            ]
        );
        assert!(local_paths(&[first, uri("https://example.invalid/path")]).is_none());
        assert_eq!(
            selection(Err(Error::Response(ResponseError::Cancelled)), OPEN_ERROR),
            Ok(None)
        );
        assert_eq!(
            selection(Err(Error::Response(ResponseError::Other)), SAVE_ERROR),
            Err(SAVE_ERROR)
        );
    }
}
