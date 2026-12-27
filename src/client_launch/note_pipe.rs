//! One local message per launch. The existing activation event is the only
//! wakeup. No polling, files containing note IDs, or network listener.
use super::note_uri::{MAX_ID, valid};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND, SECURITY_ANONYMOUS},
    System::{Pipes::*, RemoteDesktop::ProcessIdToSessionId},
};

pub(super) fn name(event: &str) -> Option<String> {
    let mut session = 0;
    // SAFETY: session points to a live u32 for this synchronous query.
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0 {
        return None;
    }
    Some(format!(
        r"\\.\pipe\{}-{session}",
        event.strip_prefix(r"Local\")?
    ))
}

pub(super) struct Inbox(File);

impl Inbox {
    pub fn bind(name: &str) -> Option<Self> {
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        // SAFETY: name is NUL terminated. Use the caller's default DACL and
        // a single local inbound instance. Keep the desktop usable on error.
        let h = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_REJECT_REMOTE_CLIENTS
                    | PIPE_TYPE_MESSAGE
                    | PIPE_READMODE_MESSAGE
                    | PIPE_NOWAIT,
                1,
                0,
                MAX_ID as u32,
                0,
                null(),
            )
        };
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        // SAFETY: the successful call returned a fresh, owned handle.
        Some(Self(unsafe { File::from_raw_handle(h) }))
    }

    pub fn receive(&mut self) -> Option<String> {
        let mut bytes = [0; MAX_ID + 1];
        let result = self.0.read(&mut bytes);
        // SAFETY: the handle stays alive throughout. PIPE_NOWAIT makes
        // ConnectNamedPipe return immediately, normally ERROR_PIPE_LISTENING.
        unsafe {
            let h = self.0.as_raw_handle();
            if DisconnectNamedPipe(h) != 0 {
                ConnectNamedPipe(h, null_mut());
            }
        }
        let id = std::str::from_utf8(&bytes[..result.ok()?]).ok()?;
        valid(id).then(|| id.to_owned())
    }
}

pub(super) fn send(name: &str, id: &str) -> bool {
    // A racing first launch may have claimed its event a few milliseconds
    // before creating the pipe. Retry only in the short-lived sender.
    for _ in 0..15 {
        if let Ok(mut writer) = OpenOptions::new()
            .write(true)
            .security_qos_flags(SECURITY_ANONYMOUS)
            .open(name)
        {
            return writer.write(id.as_bytes()).ok() == Some(id.len());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonblocking_inbox_rechecks_every_request_and_rearms_after_disconnect() {
        let pipe = name(&format!(r"Local\Videron-Test-URI-{}", std::process::id())).unwrap();
        let mut inbox = Inbox::bind(&pipe).unwrap();
        assert!(Inbox::bind(&pipe).is_none());
        assert_eq!(inbox.receive(), None);
        for id in ["first", "../invalid", "другая", "last"] {
            assert!(send(&pipe, id));
            assert_eq!(inbox.receive().as_deref(), valid(id).then_some(id));
            assert_eq!(inbox.receive(), None);
        }
    }
}
