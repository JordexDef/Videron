//! Ownership of an interpreter and the ordinary subprocesses it launches.
//! The parent never sends any script bytes until the process is in its group.

use std::{
    io,
    process::{Child, Command},
};

#[cfg(unix)]
mod platform {
    use super::*;
    use rustix::process::{Pid, Signal, kill_process_group};
    use std::os::unix::process::CommandExt;

    pub(super) struct Group(Pid);

    impl Drop for Group {
        fn drop(&mut self) {
            let _ = kill_process_group(self.0, Signal::KILL);
        }
    }

    pub(super) fn configure(cmd: &mut Command) {
        cmd.process_group(0);
    }

    pub(super) fn own(child: &Child) -> io::Result<Group> {
        Pid::from_raw(child.id() as _)
            .map(Group)
            .ok_or_else(|| io::Error::other("invalid process group"))
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    };
    use windows_sys::Win32::System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
        Threading::CREATE_NO_WINDOW,
    };

    pub(super) type Group = OwnedHandle;

    pub(super) fn configure(cmd: &mut Command) {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    pub(super) fn own(child: &Child) -> io::Result<Group> {
        // SAFETY: null selects default security and an unnamed, non-inheritable
        // job. Only this OwnedHandle owns it. Both process and job handles stay
        // live through assignment and the information buffer has the given size.
        unsafe {
            let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = OwnedHandle::from_raw_handle(raw);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            ) == 0
                || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }
    }
}

pub(super) struct Tree {
    _group: platform::Group,
}

#[cfg(feature = "screenshots")]
pub(super) static CHILDREN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(super) fn spawn(cmd: &mut Command) -> io::Result<(Child, Tree)> {
    platform::configure(cmd);
    let mut child = cmd.spawn()?;
    #[cfg(feature = "screenshots")]
    CHILDREN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    match platform::own(&child) {
        Ok(group) => Ok((child, Tree { _group: group })),
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(e)
        }
    }
}
