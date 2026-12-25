//! GPUI's Linux backend has no offscreen readback. The opt-in Xvfb harness
//! captures only this client's drawable, never the desktop or root window.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};

pub(super) fn client(window: &super::ScaledWindow) -> gpui::Result<image::RgbaImage> {
    let invalid =
        || std::io::Error::other("expected an Xvfb client with a 24-bit TrueColor visual");
    let id = match window.window_handle().map_err(|_| invalid())?.as_raw() {
        RawWindowHandle::Xcb(h) => h.window.get(),
        RawWindowHandle::Xlib(h) => h.window.try_into()?,
        _ => return Err(invalid().into()),
    };
    let (conn, _) = x11rb::connect(None)?;
    let geom = conn.get_geometry(id)?.reply()?;
    if !matches!(geom.depth, 24 | 32) || geom.width == 0 || geom.height == 0 {
        return Err(invalid().into());
    }
    // Allow the software Vulkan queue to present the submitted frame.
    std::thread::sleep(std::time::Duration::from_millis(32));
    let mut bytes = conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            id,
            0,
            0,
            geom.width,
            geom.height,
            u32::MAX,
        )?
        .reply()?
        .data;
    if bytes.len() != usize::from(geom.width) * usize::from(geom.height) * 4 {
        return Err(invalid().into());
    }
    for pixel in bytes.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    Ok(
        image::RgbaImage::from_raw(geom.width.into(), geom.height.into(), bytes)
            .ok_or_else(invalid)?,
    )
}
