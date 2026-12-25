//! GTK and browser clipboard owners speak standard X11 selection requests.
//! Use a private, input-only window. Never touch PRIMARY, watch root events or
//! start a helper executable. Idle owners sleep in wait_for_event().
use super::decode;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::time::{Duration, Instant};
use x11rb::{
    COPY_FROM_PARENT, CURRENT_TIME, NONE,
    connection::Connection,
    protocol::{Event, xproto::*},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

x11rb::atom_manager! {
    pub Atoms: AtomsCookie {
        CLIPBOARD, TARGETS, INCR, UTF8_STRING,
        VIDERON_HTML_REPLY,
        HTML: b"text/html",
        HTML_UTF8: b"text/html;charset=utf-8",
        HTML_UTF8_ALT: b"text/html;charset=UTF-8",
        TEXT: b"text/plain",
        TEXT_UTF8: b"text/plain;charset=utf-8",
        TEXT_UTF8_ALT: b"text/plain;charset=UTF-8",
        URI_LIST: b"text/uri-list",
        PNG: b"image/png",
        TIFF: b"image/tiff",
        JPEG: b"image/jpeg",
        GIF: b"image/gif",
        WEBP: b"image/webp",
    }
}

struct Selection {
    conn: RustConnection,
    window: Window,
    a: Atoms,
}

pub(crate) fn write(text: String, html: String) -> bool {
    publish(text, Some(html))
}

pub(crate) fn write_plain(text: String) -> bool {
    publish(zeroize::Zeroizing::new(text), None)
}

// A plain selection never advertises an HTML target. Keep the owned text
// until SelectionClear, as required by the X11 selection protocol.
fn publish(text: impl AsRef<str> + Send + 'static, html: Option<String>) -> bool {
    let Ok(owner) = Selection::new() else {
        return false;
    };
    if owner.claim().is_err() {
        return false;
    }
    std::thread::Builder::new()
        .name("videron-html-selection".into())
        .spawn(move || {
            while let Ok(event) = owner.conn.wait_for_event() {
                match event {
                    Event::SelectionClear(_) => break,
                    Event::SelectionRequest(request)
                        if request.owner == owner.window
                            && request.selection == owner.a.CLIPBOARD =>
                    {
                        if owner
                            .serve(request, text.as_ref(), html.as_deref())
                            .is_err()
                        {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            // Strings leave scope when another app or a plain GPUI copy takes over.
        })
        .is_ok()
}

pub(crate) fn read(limit: usize) -> Option<(Option<String>, String)> {
    Selection::new().ok()?.rich(limit).ok()
}

impl Selection {
    fn new() -> Result<Self> {
        let (conn, screen) = x11rb::connect(None)?;
        let window = conn.generate_id()?;
        let root = conn.setup().roots[screen].root;
        conn.create_window(
            0,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            COPY_FROM_PARENT,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?
        .check()?;
        let a = Atoms::new(&conn)?.reply()?;
        Ok(Self { conn, window, a })
    }

    fn owner(&self) -> Result<Window> {
        Ok(self
            .conn
            .get_selection_owner(self.a.CLIPBOARD)?
            .reply()?
            .owner)
    }

    fn claim(&self) -> Result<()> {
        self.conn
            .set_selection_owner(self.window, self.a.CLIPBOARD, CURRENT_TIME)?
            .check()?;
        if self.owner()? != self.window {
            return Err("clipboard ownership denied".into());
        }
        Ok(())
    }

    fn serve(&self, req: SelectionRequestEvent, text: &str, html: Option<&str>) -> Result<()> {
        let c = &self.conn;
        let a = &self.a;
        let rich: &[Atom] = if html.is_some() {
            &[a.HTML, a.HTML_UTF8, a.HTML_UTF8_ALT]
        } else {
            &[]
        };
        let plain = [a.UTF8_STRING, a.TEXT_UTF8, a.TEXT_UTF8_ALT, a.TEXT];
        let mut prop = if req.property == NONE {
            req.target
        } else {
            req.property
        };
        if self.owner()? != self.window {
            return Err("clipboard changed".into());
        }
        if req.target == a.TARGETS {
            let targets = [&[a.TARGETS][..], &plain[..], rich].concat();
            c.change_property32(
                PropMode::REPLACE,
                req.requestor,
                prop,
                AtomEnum::ATOM,
                &targets,
            )?;
        } else if rich.contains(&req.target) || plain.contains(&req.target) {
            let value = html.filter(|_| rich.contains(&req.target)).unwrap_or(text);
            // Fill the property in bounded requests before notifying the reader,
            // including on X servers without the BIG-REQUESTS extension.
            for (i, chunk) in value.as_bytes().chunks(60 * 1024).enumerate() {
                let mode = if i == 0 {
                    PropMode::REPLACE
                } else {
                    PropMode::APPEND
                };
                c.change_property8(mode, req.requestor, prop, req.target, chunk)?;
            }
        } else {
            prop = NONE
        }
        c.send_event(
            false,
            req.requestor,
            EventMask::NO_EVENT,
            SelectionNotifyEvent {
                response_type: SELECTION_NOTIFY_EVENT,
                sequence: 0,
                time: req.time,
                requestor: req.requestor,
                selection: req.selection,
                target: req.target,
                property: prop,
            },
        )?;
        c.flush()?;
        Ok(())
    }

    fn next(&self, end: Instant) -> Result<Event> {
        loop {
            let delay = end
                .checked_duration_since(Instant::now())
                .ok_or("clipboard timeout")?;
            if let Some(event) = self.conn.poll_for_event()? {
                return Ok(event);
            }
            let mut fds = [PollFd::new(self.conn.stream(), PollFlags::IN)];
            let timeout = Timespec::try_from(delay)?;
            if poll(&mut fds, Some(&timeout))? == 0 || !fds[0].revents().contains(PollFlags::IN) {
                return Err("clipboard timeout".into());
            }
        }
    }

    fn convert(&self, target: Atom, limit: usize, end: Instant) -> Result<GetPropertyReply> {
        let prop = self.a.VIDERON_HTML_REPLY;
        self.conn
            .convert_selection(self.window, self.a.CLIPBOARD, target, prop, CURRENT_TIME)?;
        self.conn.flush()?;
        loop {
            if let Event::SelectionNotify(ev) = self.next(end)?
                && ev.requestor == self.window
                && ev.selection == self.a.CLIPBOARD
                && ev.target == target
            {
                if ev.property != prop {
                    return Err("clipboard format unavailable".into());
                }
                return self.property(limit);
            }
        }
    }

    fn property(&self, limit: usize) -> Result<GetPropertyReply> {
        let response = self
            .conn
            .get_property(
                true,
                self.window,
                self.a.VIDERON_HTML_REPLY,
                AtomEnum::ANY,
                0,
                u32::try_from(limit.div_ceil(4))?,
            )?
            .reply()?;
        if response.bytes_after != 0 || response.value.len() > limit {
            return Err("clipboard too large".into());
        }
        Ok(response)
    }

    fn bytes(&self, target: Atom, limit: usize, end: Instant) -> Result<Vec<u8>> {
        let first = self.convert(target, limit, end)?;
        if first.type_ == target && first.format == 8 {
            return Ok(first.value);
        }
        if first.type_ != self.a.INCR || first.format != 32 {
            return Err("unexpected clipboard type".into());
        }
        let mut value = Vec::new();
        loop {
            if let Event::PropertyNotify(ev) = self.next(end)?
                && ev.window == self.window
                && ev.atom == self.a.VIDERON_HTML_REPLY
                && ev.state == Property::NEW_VALUE
            {
                let chunk = self.property(limit - value.len())?;
                if chunk.type_ != target || chunk.format != 8 {
                    return Err("invalid clipboard chunk".into());
                }
                if chunk.value.is_empty() {
                    return Ok(value);
                }
                value.extend_from_slice(&chunk.value);
            }
        }
    }

    fn rich(&self, limit: usize) -> Result<(Option<String>, String)> {
        let a = &self.a;
        let owner = self.owner()?;
        if owner == NONE {
            return Err("empty clipboard".into());
        }
        let end = Instant::now() + Duration::from_millis(300);
        let formats = self.convert(a.TARGETS, 4096, end)?;
        if formats.type_ != u32::from(AtomEnum::ATOM) {
            return Err("invalid targets".into());
        }
        let formats = formats
            .value32()
            .ok_or("invalid targets")?
            .collect::<Vec<_>>();
        let has = |id: &Atom| formats.contains(id);
        if [a.URI_LIST, a.PNG, a.TIFF, a.JPEG, a.GIF, a.WEBP]
            .iter()
            .any(has)
        {
            return Err("prefer image or files".into());
        }
        let target = [a.HTML, a.HTML_UTF8, a.HTML_UTF8_ALT]
            .into_iter()
            .find(has)
            .ok_or("no HTML")?;
        let html = decode(&self.bytes(target, limit, end)?, limit).ok_or("invalid HTML")?;
        let text = if let Some(id) = [a.UTF8_STRING, a.TEXT_UTF8, a.TEXT_UTF8_ALT, a.TEXT]
            .into_iter()
            .find(has)
        {
            decode(&self.bytes(id, limit, end)?, limit)
        } else {
            None
        };
        if self.owner()? != owner {
            return Err("clipboard changed".into());
        }
        Ok((text, html))
    }
}
