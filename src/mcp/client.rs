use crate::{
    config::{DEFAULT_MCP_TIMEOUT_SECONDS, McpServerConfig, McpStdioServerConfig},
    mcp::{
        McpError, McpResult,
        jsonrpc::{ErrorData, JsonRpcMessage, JsonRpcNotification, JsonRpcRequest, RequestId},
        protocol::{
            CallToolParams, CallToolResult, InitializeRequestParams, InitializeResult,
            ListToolsParams, ListToolsResult, METHOD_INITIALIZE, METHOD_INITIALIZED,
            METHOD_TOOLS_CALL, METHOD_TOOLS_LIST, Tool,
        },
        stdio::{McpStdioTransport, read_message},
    },
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, SyncSender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

type PendingMap = Arc<Mutex<HashMap<RequestId, SyncSender<McpResult<Value>>>>>;

pub(crate) struct McpClient {
    transport: McpStdioTransport,
    pending: PendingMap,
    reader_thread: Option<JoinHandle<()>>,
    next_id: AtomicU64,
    timeout: Duration,
    server_info: Arc<Mutex<Option<crate::mcp::protocol::Implementation>>>,
    closed: Arc<AtomicBool>,
}

impl McpClient {
    pub(crate) fn connect_stdio(config: &McpStdioServerConfig) -> McpResult<Self> {
        let mut transport = McpStdioTransport::spawn(config)?;
        let reader = transport.take_stdout()?;
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let reader_pending = Arc::clone(&pending);
        let closed = Arc::new(AtomicBool::new(false));
        let reader_closed = Arc::clone(&closed);
        let reader_thread = thread::spawn(move || {
            let mut reader = reader;
            loop {
                let value = match read_message(&mut reader) {
                    Ok(value) => value,
                    Err(error) => {
                        reader_closed.store(true, Ordering::SeqCst);
                        fail_pending(
                            &reader_pending,
                            McpError::Transport(format!(
                                "MCP server stdout closed or unreadable: {error}"
                            )),
                        );
                        break;
                    }
                };
                let message = match serde_json::from_value::<JsonRpcMessage>(value) {
                    Ok(message) => message,
                    Err(error) => {
                        reader_closed.store(true, Ordering::SeqCst);
                        fail_pending(
                            &reader_pending,
                            McpError::Transport(format!("MCP malformed JSON-RPC message: {error}")),
                        );
                        break;
                    }
                };
                match message {
                    JsonRpcMessage::Response(response) => {
                        if let Ok(mut pending) = reader_pending.lock()
                            && let Some(sender) = pending.remove(&response.id)
                        {
                            let _ = sender.send(Ok(response.result));
                        }
                    }
                    JsonRpcMessage::Error(error) => {
                        if let Some(id) = error.id
                            && let Ok(mut pending) = reader_pending.lock()
                            && let Some(sender) = pending.remove(&id)
                        {
                            let ErrorData { code, message, .. } = error.error;
                            let _ = sender.send(Err(McpError::Protocol { code, message }));
                        }
                    }
                    JsonRpcMessage::Notification(_) | JsonRpcMessage::Request(_) => {}
                }
            }
        });
        Ok(Self {
            transport,
            pending,
            reader_thread: Some(reader_thread),
            next_id: AtomicU64::new(1),
            timeout: Duration::from_secs(config.timeout.unwrap_or(DEFAULT_MCP_TIMEOUT_SECONDS)),
            server_info: Arc::new(Mutex::new(None)),
            closed,
        })
    }

    pub(crate) fn connect(config: &McpServerConfig) -> McpResult<Self> {
        match config {
            McpServerConfig::Stdio(config) => Self::connect_stdio(config),
        }
    }

    fn next_id(&self) -> RequestId {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        RequestId::Number(i64::try_from(id).unwrap_or(i64::MAX))
    }

    fn send_request_inner(
        &self,
        method: &str,
        params: Option<Value>,
        cancellation: Option<&crate::agent::cancellation::AgentCancellation>,
    ) -> McpResult<Value> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(McpError::Transport("MCP server is closed".to_string()));
        }
        let id = self.next_id();
        let (sender, receiver) = mpsc::sync_channel(1);
        self.pending
            .lock()
            .map_err(|_| McpError::Transport("pending request map poisoned".to_string()))?
            .insert(id.clone(), sender);
        let message = serde_json::to_value(JsonRpcRequest::new(id.clone(), method, params))
            .map_err(McpError::transport)?;
        if let Err(error) = McpStdioTransport::write_message_to(&self.transport.writer(), &message)
        {
            let _ = self.pending.lock().map(|mut pending| pending.remove(&id));
            return Err(error);
        }
        let started = std::time::Instant::now();
        loop {
            if let Some(cancellation) = cancellation
                && let Err(error) = cancellation.check()
            {
                let _ = self.pending.lock().map(|mut pending| pending.remove(&id));
                self.close_after_inflight_failure();
                return Err(McpError::Transport(error.to_string()));
            }
            let remaining = self.timeout.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                let _ = self.pending.lock().map(|mut pending| pending.remove(&id));
                self.close_after_inflight_failure();
                return Err(McpError::Timeout {
                    seconds: self.timeout.as_secs(),
                });
            }
            match receiver.recv_timeout(remaining.min(Duration::from_millis(100))) {
                Ok(result) => return result,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let _ = self.pending.lock().map(|mut pending| pending.remove(&id));
                    self.close_after_inflight_failure();
                    return Err(McpError::Transport(
                        "MCP reader thread disconnected before response".to_string(),
                    ));
                }
            }
        }
    }

    fn close_after_inflight_failure(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.transport.terminate();
        fail_pending(
            &self.pending,
            McpError::Transport("MCP server closed after in-flight request failure".to_string()),
        );
    }

    #[cfg(test)]
    fn is_process_running(&self) -> bool {
        self.transport.is_running()
    }

    pub(crate) fn send_request(&self, method: &str, params: Option<Value>) -> McpResult<Value> {
        self.send_request_inner(method, params, None)
    }

    pub(crate) fn send_request_cancellable(
        &self,
        method: &str,
        params: Option<Value>,
        cancellation: &crate::agent::cancellation::AgentCancellation,
    ) -> McpResult<Value> {
        self.send_request_inner(method, params, Some(cancellation))
    }

    pub(crate) fn send_notification(&self, method: &str, params: Option<Value>) -> McpResult<()> {
        let message = serde_json::to_value(JsonRpcNotification::new(method, params))
            .map_err(McpError::transport)?;
        McpStdioTransport::write_message_to(&self.transport.writer(), &message)
    }

    pub(crate) fn initialize(&self) -> McpResult<InitializeResult> {
        let params = serde_json::to_value(InitializeRequestParams::default())
            .map_err(McpError::transport)?;
        let result: InitializeResult = decode(self.send_request(METHOD_INITIALIZE, Some(params))?)?;
        if let Ok(mut server_info) = self.server_info.lock() {
            *server_info = Some(result.server_info.clone());
        }
        self.send_notification(METHOD_INITIALIZED, None)?;
        Ok(result)
    }

    pub(crate) fn list_tools(&self) -> McpResult<Vec<Tool>> {
        let mut tools = Vec::new();
        let mut cursor = None;
        loop {
            let params = serde_json::to_value(ListToolsParams {
                cursor: cursor.clone(),
            })
            .map_err(McpError::transport)?;
            let result: ListToolsResult =
                decode(self.send_request(METHOD_TOOLS_LIST, Some(params))?)?;
            tools.extend(result.tools);
            cursor = result.next_cursor;
            if cursor.is_none() {
                break;
            }
        }
        Ok(tools)
    }

    #[cfg(test)]
    pub(crate) fn call_tool(
        &self,
        name: &str,
        arguments: Option<Value>,
    ) -> McpResult<CallToolResult> {
        let params = serde_json::to_value(CallToolParams {
            name: name.to_string(),
            arguments,
        })
        .map_err(McpError::transport)?;
        decode(self.send_request(METHOD_TOOLS_CALL, Some(params))?)
    }

    pub(crate) fn call_tool_cancellable(
        &self,
        name: &str,
        arguments: Option<Value>,
        cancellation: &crate::agent::cancellation::AgentCancellation,
    ) -> McpResult<CallToolResult> {
        let params = serde_json::to_value(CallToolParams {
            name: name.to_string(),
            arguments,
        })
        .map_err(McpError::transport)?;
        decode(self.send_request_cancellable(METHOD_TOOLS_CALL, Some(params), cancellation)?)
    }

    pub(crate) fn shutdown(&mut self) {
        self.transport.shutdown();
        if let Some(handle) = self.reader_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn decode<T: DeserializeOwned>(value: Value) -> McpResult<T> {
    serde_json::from_value(value).map_err(McpError::transport)
}

fn fail_pending(pending: &PendingMap, error: McpError) {
    if let Ok(mut pending) = pending.lock() {
        for (_, sender) in pending.drain() {
            let _ = sender.send(Err(error.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{Arc, atomic::AtomicBool};
    use std::time::{Duration, Instant};

    fn mock_config(mode: &str, timeout: u64) -> McpStdioServerConfig {
        let mut env = BTreeMap::new();
        env.insert("MCP_MOCK_MODE".to_string(), mode.to_string());
        McpStdioServerConfig {
            command: "sh".to_string(),
            args: vec![format!(
                "{}/tests/fixtures/mcp/mock_stdio_server.sh",
                env!("CARGO_MANIFEST_DIR")
            )],
            env,
            enabled: true,
            timeout: Some(timeout),
        }
    }

    #[test]
    fn mock_server_initializes_lists_and_calls_tool() {
        let mut client = McpClient::connect_stdio(&mock_config("normal", 2)).unwrap();
        let init = client.initialize().unwrap();
        assert_eq!(init.server_info.name, "mock-mcp");

        let tools = client.list_tools().unwrap();
        assert_eq!(tools.len(), 2);
        assert!(tools.iter().any(|tool| tool.name == "echo"));

        let result = client
            .call_tool("echo", Some(serde_json::json!({"text":"hello"})))
            .unwrap();
        assert_eq!(result.is_error, Some(false));
        assert!(matches!(
            &result.content[0],
            crate::mcp::ContentBlock::Text { text } if text == "hello"
        ));
        client.shutdown();
    }

    #[test]
    fn mock_server_reports_protocol_and_tool_errors() {
        let mut protocol = McpClient::connect_stdio(&mock_config("protocol_error", 2)).unwrap();
        protocol.initialize().unwrap();
        let error = protocol.list_tools().unwrap_err().to_string();
        assert!(error.contains("mock protocol error"), "{error}");
        protocol.shutdown();

        let mut tool = McpClient::connect_stdio(&mock_config("tool_error", 2)).unwrap();
        tool.initialize().unwrap();
        let result = tool.call_tool("echo", Some(serde_json::json!({}))).unwrap();
        assert_eq!(result.is_error, Some(true));
        tool.shutdown();
    }

    #[test]
    fn mock_server_timeout_is_bounded() {
        let client = McpClient::connect_stdio(&mock_config("hang", 1)).unwrap();
        let error = client.initialize().unwrap_err().to_string();
        assert!(error.contains("timed out"), "{error}");
        assert!(!client.is_process_running());
    }

    #[test]
    fn canceled_call_terminates_hanging_server() {
        let client = McpClient::connect_stdio(&mock_config("hang", 5)).unwrap();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let cancellation =
            crate::agent::cancellation::AgentCancellation::new(Arc::clone(&cancel_flag));
        let canceler = {
            let cancel_flag = Arc::clone(&cancel_flag);
            thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(150));
                cancel_flag.store(true, Ordering::SeqCst);
            })
        };

        let error = client
            .send_request_cancellable(METHOD_INITIALIZE, None, &cancellation)
            .unwrap_err()
            .to_string();
        canceler.join().unwrap();
        assert!(error.contains("prompt canceled"), "{error}");
        assert!(!client.is_process_running());
    }

    #[test]
    fn malformed_json_fails_pending_request_without_timeout_delay() {
        let mut client = McpClient::connect_stdio(&mock_config("malformed_json", 5)).unwrap();
        let started = Instant::now();
        let error = client.initialize().unwrap_err().to_string();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "elapsed: {:?}",
            started.elapsed()
        );
        assert!(
            error.contains("stdout closed") || error.contains("malformed"),
            "{error}"
        );
        client.shutdown();
    }

    #[test]
    fn list_tools_accepts_missing_input_schema() {
        let mut client = McpClient::connect_stdio(&mock_config("missing_input_schema", 2)).unwrap();
        client.initialize().unwrap();
        let tools = client.list_tools().unwrap();
        assert_eq!(tools[0].name, "no_schema");
        assert_eq!(
            tools[0].input_schema,
            serde_json::json!({"type":"object","properties":{}})
        );
        client.shutdown();
    }

    #[test]
    fn list_changed_notification_is_ignored() {
        let mut client = McpClient::connect_stdio(&mock_config("list_changed", 2)).unwrap();
        client.initialize().unwrap();
        let tools = client.list_tools().unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "echo");
        client.shutdown();
    }
}
