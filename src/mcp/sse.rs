use crate::mcp::{McpError, McpResult};

pub(crate) const DEFAULT_MAX_SSE_EVENT_BYTES: usize = 1_048_576;

#[derive(Debug, Default)]
pub(crate) struct SseEvent {
    pub(crate) id: Option<String>,
    pub(crate) data: String,
}

/// Each response body has its own decoder. Only a terminated event can advance a cursor.
#[derive(Debug, Default)]
pub(crate) struct SseDecoder {
    line: Vec<u8>,
    current: SseEvent,
    bytes: usize,
    saw_data: bool,
    saw_cr: bool,
    saw_line: bool,
    pub(crate) retry: Option<u64>,
}

impl SseDecoder {
    pub(crate) fn push_chunk(&mut self, chunk: &[u8]) -> McpResult<Vec<SseEvent>> {
        let mut events = Vec::new();
        for &byte in chunk {
            if std::mem::take(&mut self.saw_cr) && byte == b'\n' {
                continue;
            }
            self.bytes += 1;
            if self.bytes > DEFAULT_MAX_SSE_EVENT_BYTES {
                return Err(McpError::Transport(
                    "MCP SSE event exceeded byte limit".to_owned(),
                ));
            }
            match byte {
                b'\r' | b'\n' => {
                    self.saw_cr = byte == b'\r';
                    if let Some(event) = self.line_complete()? {
                        events.push(event);
                    }
                }
                _ => self.line.push(byte),
            }
        }
        Ok(events)
    }

    pub(crate) fn finish(&mut self) {
        // A final retry directive need not have a blank line. Ignore unfinished data and IDs.
        if !self.line.is_empty() {
            let _ = self.line_complete();
        }
    }

    fn line_complete(&mut self) -> McpResult<Option<SseEvent>> {
        let line = std::str::from_utf8(&self.line)
            .map_err(|_| McpError::Transport("MCP SSE contained invalid UTF-8".to_string()))?;
        let line = if std::mem::replace(&mut self.saw_line, true) {
            line
        } else {
            line.strip_prefix('\u{feff}').unwrap_or(line)
        };
        if line.is_empty() {
            self.bytes = 0;
            self.saw_data = false;
            self.line.clear();
            let event = std::mem::take(&mut self.current);
            return Ok((event.id.is_some() || !event.data.is_empty()).then_some(event));
        }
        let (field, value) = line.split_once(':').map_or((line, ""), |(field, value)| {
            (field, value.strip_prefix(' ').unwrap_or(value))
        });
        match field {
            "id" if value.len() <= 1024
                && !value.starts_with([' ', '\t'])
                && !value.ends_with([' ', '\t'])
                && !value.chars().any(char::is_control)
                && reqwest::header::HeaderValue::from_str(value).is_ok() =>
            {
                self.current.id = Some(value.to_string());
            }
            "retry" if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) => {
                // An oversized numeric delay is still a delay; never shorten it.
                self.retry = Some(value.parse().unwrap_or(u64::MAX));
            }
            "data" => {
                if std::mem::replace(&mut self.saw_data, true) {
                    self.current.data.push('\n');
                }
                self.current.data.push_str(value);
            }
            _ => {}
        }
        self.line.clear();
        Ok(None)
    }
}
