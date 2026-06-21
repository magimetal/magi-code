use crate::{
    config::McpStdioServerConfig,
    mcp::{McpError, McpResult},
    tools::process::{
        recv_pipe_reader_with_timeout, spawn_bounded_pipe_reader, terminate_child_tree_and_wait,
    },
};
use serde_json::Value;
use std::{
    env,
    io::{BufRead, BufReader, BufWriter, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex, atomic::AtomicBool, mpsc},
};

pub(crate) const MAX_MCP_FRAME_BYTES: usize = 1_048_576;
const MAX_MCP_STDERR_BYTES: usize = 8192;

pub(crate) struct McpStdioTransport {
    child: Arc<Mutex<Child>>,
    stdin: Arc<Mutex<BufWriter<ChildStdin>>>,
    stdout: Option<BufReader<ChildStdout>>,
    stderr_receiver: Option<mpsc::Receiver<String>>,
}

impl McpStdioTransport {
    pub(crate) fn spawn(config: &McpStdioServerConfig) -> McpResult<Self> {
        if config.command.trim().is_empty() {
            return Err(McpError::Config(
                "stdio command must not be empty".to_string(),
            ));
        }
        let mut command = Command::new(&config.command);
        command
            .args(&config.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env_clear();
        if !config.env.contains_key("PATH")
            && let Some(path) = env::var_os("PATH")
        {
            command.env("PATH", path);
        }
        command.envs(&config.env);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().map_err(McpError::transport)?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| McpError::Transport("stdio stdin pipe unavailable".to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| McpError::Transport("stdio stdout pipe unavailable".to_string()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| McpError::Transport("stdio stderr pipe unavailable".to_string()))?;
        let stderr_truncated = Arc::new(AtomicBool::new(false));
        let stderr_receiver =
            spawn_bounded_pipe_reader(stderr, MAX_MCP_STDERR_BYTES, Arc::clone(&stderr_truncated));
        Ok(Self {
            child: Arc::new(Mutex::new(child)),
            stdin: Arc::new(Mutex::new(BufWriter::new(stdin))),
            stdout: Some(BufReader::new(stdout)),
            stderr_receiver: Some(stderr_receiver),
        })
    }

    pub(crate) fn writer(&self) -> Arc<Mutex<BufWriter<ChildStdin>>> {
        Arc::clone(&self.stdin)
    }

    pub(crate) fn take_stdout(&mut self) -> McpResult<BufReader<ChildStdout>> {
        self.stdout
            .take()
            .ok_or_else(|| McpError::Transport("stdio stdout already taken".to_string()))
    }

    pub(crate) fn write_message_to(
        writer: &Arc<Mutex<BufWriter<ChildStdin>>>,
        msg: &Value,
    ) -> McpResult<()> {
        let mut writer = writer
            .lock()
            .map_err(|_| McpError::Transport("stdio writer lock poisoned".to_string()))?;
        serde_json::to_writer(&mut *writer, msg).map_err(McpError::transport)?;
        writer.write_all(b"\n").map_err(McpError::transport)?;
        writer.flush().map_err(McpError::transport)
    }

    pub(crate) fn terminate(&self) {
        if let Ok(mut writer) = self.stdin.lock() {
            let _ = writer.flush();
        }
        if let Ok(mut child) = self.child.lock() {
            let _ = terminate_child_tree_and_wait(&mut child);
        }
    }

    #[cfg(test)]
    pub(crate) fn is_running(&self) -> bool {
        self.child
            .lock()
            .ok()
            .and_then(|mut child| child.try_wait().ok().flatten())
            .is_none()
    }

    pub(crate) fn shutdown(&mut self) {
        self.terminate();
        if let Some(receiver) = self.stderr_receiver.take() {
            let _ = recv_pipe_reader_with_timeout(&receiver);
        }
    }
}

impl Drop for McpStdioTransport {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub(crate) fn read_message(reader: &mut impl BufRead) -> McpResult<Value> {
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        let count = read_one_frame(reader, &mut bytes)?;
        if count == 0 {
            return Err(McpError::Transport("stdio stdout closed".to_string()));
        }
        while matches!(bytes.last(), Some(b'\n' | b'\r')) {
            bytes.pop();
        }
        if bytes.is_empty() {
            continue;
        }
        return serde_json::from_slice(&bytes).map_err(McpError::transport);
    }
}

fn read_one_frame(reader: &mut impl BufRead, bytes: &mut Vec<u8>) -> McpResult<usize> {
    loop {
        let available = reader.fill_buf().map_err(McpError::transport)?;
        if available.is_empty() {
            return Ok(bytes.len());
        }
        let take = available
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(available.len(), |index| index + 1);
        if bytes.len() + take > MAX_MCP_FRAME_BYTES {
            return Err(McpError::Transport(format!(
                "MCP frame exceeded {MAX_MCP_FRAME_BYTES} bytes"
            )));
        }
        bytes.extend_from_slice(&available[..take]);
        reader.consume(take);
        if bytes.ends_with(b"\n") {
            return Ok(bytes.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn read_message_skips_empty_and_accepts_crlf() {
        let mut reader = Cursor::new(b"\n\r\n{\"ok\":true}\r\n");
        assert_eq!(
            read_message(&mut reader).unwrap(),
            serde_json::json!({"ok": true})
        );
    }

    #[test]
    fn read_message_rejects_oversized_frame() {
        let mut data = vec![b'a'; MAX_MCP_FRAME_BYTES + 1];
        data.push(b'\n');
        let mut reader = Cursor::new(data);
        let error = read_message(&mut reader).unwrap_err().to_string();
        assert!(error.contains("exceeded"), "{error}");
    }
}
