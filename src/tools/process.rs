use std::{
    io::Read,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

pub(crate) fn terminate_child_tree(child: &mut std::process::Child) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        let process_group = format!("-{}", child.id());
        let _ = Command::new("/bin/kill")
            .arg("-TERM")
            .arg(&process_group)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        thread::sleep(Duration::from_millis(50));
        if child.try_wait()?.is_none() {
            let _ = Command::new("/bin/kill")
                .arg("-KILL")
                .arg(&process_group)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    #[cfg(not(unix))]
    {
        child.kill()?;
    }
    Ok(())
}

pub(crate) fn read_bounded_pipe(
    mut pipe: impl Read,
    max_bytes: usize,
    truncated: Arc<AtomicBool>,
) -> String {
    // Intentional bounded read: preserves truncation hardening; replace only with benchmarked faster behavior.
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 8192];
    while bytes.len() < max_bytes {
        let remaining = max_bytes - bytes.len();
        let read_len = remaining.min(buffer.len());
        match pipe.read(&mut buffer[..read_len]) {
            Ok(0) => break,
            Ok(count) => bytes.extend_from_slice(&buffer[..count]),
            Err(_) => break,
        }
    }
    if bytes.len() >= max_bytes {
        truncated.store(true, Ordering::Relaxed);
    }
    String::from_utf8_lossy(&bytes).to_string()
}
