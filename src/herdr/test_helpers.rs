use super::*;

pub(super) struct RecordingHerdrTransport {
    pub(super) lines: Arc<Mutex<Vec<String>>>,
}

impl HerdrTransport for RecordingHerdrTransport {
    fn write_line(&self, _socket_path: &Path, line: &str) -> io::Result<()> {
        self.lines
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(line.to_string());
        Ok(())
    }
}
