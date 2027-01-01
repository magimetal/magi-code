//! Deadline-aware, serialized writes to nonblocking child stdin.
use crate::cancellation::AgentCancellation;
use std::{
    io::{self, Write},
    process::ChildStdin,
    sync::{
        Mutex, TryLockError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const FRAME_COMPLETION_GRACE: Duration = Duration::from_millis(100);

pub(crate) struct ChildPipeWriter {
    stdin: Mutex<Option<ChildStdin>>,
    closed: AtomicBool,
}

pub(crate) struct FrameWriteError {
    pub(crate) error: anyhow::Error,
    /// A broken pipe or an unfinished frame prevents writing further messages safely.
    pub(crate) broken: bool,
}

impl FrameWriteError {
    fn unsent(error: anyhow::Error) -> Self {
        Self {
            error,
            broken: false,
        }
    }

    fn broken(error: impl Into<anyhow::Error>) -> Self {
        Self {
            error: error.into(),
            broken: true,
        }
    }
}

impl ChildPipeWriter {
    pub(crate) fn new(stdin: ChildStdin) -> io::Result<Self> {
        set_nonblocking(&stdin)?;
        Ok(Self {
            stdin: Mutex::new(Some(stdin)),
            closed: AtomicBool::new(false),
        })
    }

    pub(crate) fn close(&self) -> bool {
        self.closed.store(true, Ordering::Release);
        let deadline = Instant::now() + FRAME_COMPLETION_GRACE + Duration::from_millis(20);
        loop {
            match self.stdin.try_lock() {
                Ok(mut writer) => {
                    writer.take();
                    return true;
                }
                Err(TryLockError::Poisoned(error)) => {
                    error.into_inner().take();
                    return true;
                }
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => pause(deadline),
                Err(TryLockError::WouldBlock) => return false,
            }
        }
    }

    pub(crate) fn write(
        &self,
        bytes: &[u8],
        deadline: Instant,
        cancellation: Option<&AgentCancellation>,
    ) -> Result<(), FrameWriteError> {
        let mut guard = loop {
            check_deadline(deadline, cancellation).map_err(FrameWriteError::unsent)?;
            if self.closed.load(Ordering::Acquire) {
                return Err(FrameWriteError::unsent(anyhow::anyhow!(
                    "child stdin closed"
                )));
            }
            match self.stdin.try_lock() {
                Ok(writer) => break writer,
                Err(TryLockError::Poisoned(error)) => {
                    self.closed.store(true, Ordering::Release);
                    error.into_inner().take();
                    return Err(FrameWriteError::broken(anyhow::anyhow!(
                        "child stdin lock poisoned"
                    )));
                }
                Err(TryLockError::WouldBlock) => pause(deadline),
            }
        };
        let result = (|| {
            let writer = guard
                .as_mut()
                .ok_or_else(|| FrameWriteError::broken(anyhow::anyhow!("child stdin closed")))?;
            let mut remaining = bytes;
            let mut grace = None;
            while !remaining.is_empty() {
                if let Some(until) = grace {
                    check_deadline(until, None).map_err(FrameWriteError::broken)?;
                } else if self.closed.load(Ordering::Acquire) {
                    return Err(if remaining.len() == bytes.len() {
                        FrameWriteError::unsent(anyhow::anyhow!("child stdin closed"))
                    } else {
                        FrameWriteError::broken(anyhow::anyhow!(
                            "child stdin closed during a frame"
                        ))
                    });
                } else if let Err(error) = check_deadline(deadline, cancellation) {
                    if remaining.len() == bytes.len() {
                        return Err(FrameWriteError::unsent(error));
                    }
                    // Finish only the already-started frame. A truncated line cannot be followed
                    // safely by another request, even if its own caller was not canceled.
                    grace = Some(Instant::now() + FRAME_COMPLETION_GRACE);
                }
                match writer.write(remaining) {
                    Ok(0) => {
                        #[cfg(not(windows))]
                        return Err(FrameWriteError::broken(io::Error::from(
                            io::ErrorKind::WriteZero,
                        )));
                        #[cfg(windows)]
                        pause(grace.unwrap_or(deadline));
                    }
                    Ok(count) => remaining = &remaining[count..],
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) if would_block(&error) => pause(grace.unwrap_or(deadline)),
                    Err(error) => return Err(FrameWriteError::broken(error)),
                }
            }
            // The full frame was issued, even if cancellation arrived during the last write.
            Ok(())
        })();
        if result.as_ref().is_err_and(|error| error.broken) {
            self.closed.store(true, Ordering::Release);
            guard.take();
        }
        result
    }
}

fn check_deadline(
    deadline: Instant,
    cancellation: Option<&AgentCancellation>,
) -> anyhow::Result<()> {
    if let Some(cancellation) = cancellation {
        cancellation.check()?;
    }
    if Instant::now() >= deadline {
        anyhow::bail!("child stdin write timed out");
    }
    Ok(())
}

fn pause(deadline: Instant) {
    std::thread::sleep(
        deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(10)),
    );
}

fn would_block(error: &io::Error) -> bool {
    #[cfg(windows)]
    if error.raw_os_error() == Some(232) {
        return true;
    } // ERROR_NO_DATA for PIPE_NOWAIT
    error.kind() == io::ErrorKind::WouldBlock
}

#[cfg(unix)]
fn set_nonblocking(stdin: &ChildStdin) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let fd = stdin.as_raw_fd();
    // SAFETY: stdin owns a live descriptor; fcntl only changes its status flags.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
fn set_nonblocking(stdin: &ChildStdin) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetNamedPipeHandleState(
            handle: *mut std::ffi::c_void,
            mode: *const u32,
            max_count: *const u32,
            timeout: *const u32,
        ) -> i32;
    }
    let mode = 1u32; // PIPE_NOWAIT; anonymous pipes are implemented with named pipes.
    // SAFETY: the handle is live and mode points to an initialized DWORD for this call.
    if unsafe {
        SetNamedPipeHandleState(
            stdin.as_raw_handle(),
            &mode,
            std::ptr::null(),
            std::ptr::null(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn set_nonblocking(_: &ChildStdin) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "nonblocking child stdin is unsupported on this platform",
    ))
}
