use super::{CLEANUP_POLL_INTERVAL, CleanupOutcome, KILL_GRACE, TreeChild, terminate_direct_child};
use std::{
    io,
    mem::size_of,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Child, Command},
    ptr, thread,
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    System::{Diagnostics::ToolHelp::*, JobObjects::*, Threading::*},
};

pub(super) struct Job(OwnedHandle);

pub(super) fn spawn(command: &mut Command) -> io::Result<TreeChild> {
    // SAFETY: null security attributes create a non-inheritable, unnamed job.
    let raw = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the new handle is valid and exclusively owned here.
    let job = Job(unsafe { OwnedHandle::from_raw_handle(raw) });
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: the live job and initialized structure match the information class and length.
    if unsafe {
        SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut child = command
        .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
        .spawn()?;
    // SAFETY: both handles remain owned through assignment, before any CLI code runs.
    let assigned = unsafe { AssignProcessToJobObject(raw, child.as_raw_handle()) };
    let started = if assigned == 0 {
        Err(io::Error::last_os_error())
    } else {
        resume_primary_thread(child.id())
    };
    if let Err(error) = started {
        let _ = terminate_direct_child(&mut child);
        return Err(error);
    }
    Ok(TreeChild { child, job })
}

// ChildExt::main_thread_handle requires Rust 1.100; our MSRV is 1.99.
fn resume_primary_thread(pid: u32) -> io::Result<()> {
    // SAFETY: thread snapshots take no pointers and ignore the PID parameter.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: this valid snapshot must be closed exactly once.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    // SAFETY: the snapshot is live and entry is a writable, sized buffer.
    let mut found = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) };
    while found != 0 {
        if entry.th32OwnerProcessID == pid {
            // SAFETY: request only resume and identity query rights, without inheritance.
            let raw = unsafe {
                OpenThread(
                    THREAD_SUSPEND_RESUME | THREAD_QUERY_LIMITED_INFORMATION,
                    0,
                    entry.th32ThreadID,
                )
            };
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: OpenThread returned a new valid handle.
            let thread = unsafe { OwnedHandle::from_raw_handle(raw) };
            // SAFETY: the open handle pins the thread identity across both calls.
            if unsafe { GetProcessIdOfThread(thread.as_raw_handle()) } != pid {
                return Err(io::Error::other("CLI thread identity changed"));
            }
            // SAFETY: this handle belongs to the suspended child and has resume rights.
            return match unsafe { ResumeThread(thread.as_raw_handle()) } {
                1 => Ok(()),
                u32::MAX => Err(io::Error::last_os_error()),
                _ => Err(io::Error::other("unexpected CLI thread suspend count")),
            };
        }
        // SAFETY: snapshot and entry remain live throughout enumeration.
        found = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) };
    }
    Err(io::Error::last_os_error())
}

impl Job {
    pub(super) fn terminate(&self, child: &mut Child) -> anyhow::Result<CleanupOutcome> {
        let mut warnings = Vec::new();
        // SAFETY: self keeps the job open, including after the direct child exits.
        if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 {
            warnings.push("job termination failed");
        }
        let start = Instant::now();
        loop {
            let status = child.try_wait()?;
            let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
            // SAFETY: the writable buffer matches this information class; length output is optional.
            let queried = unsafe {
                QueryInformationJobObject(
                    self.0.as_raw_handle(),
                    JobObjectBasicAccountingInformation,
                    (&raw mut info).cast(),
                    size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                    ptr::null_mut(),
                )
            };
            let empty = queried != 0 && info.ActiveProcesses == 0;
            if status.is_some() && empty || start.elapsed() >= KILL_GRACE {
                if status.is_none() {
                    warnings.push("CLI exit not confirmed");
                }
                if !empty {
                    warnings.push("could not confirm empty job after cleanup grace period");
                }
                return Ok(CleanupOutcome::new(status, warnings));
            }
            thread::sleep(CLEANUP_POLL_INTERVAL);
        }
    }
}
