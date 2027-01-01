use crate::{
    cancellation::AgentCancellation,
    config::{McpServerConfig, McpStdioServerConfig},
    mcp::{
        McpError, McpResult, Tool,
        catalog::{ToolCatalog, ToolPages},
        http::{DiscoveryWait, HttpConnection, RequestScope},
        jsonrpc::RequestId,
        protocol::{
            CallToolParams, CallToolResult, InitializeRequestParams, InitializeResult,
            ListToolsParams, METHOD_INITIALIZE, METHOD_INITIALIZED, METHOD_TOOLS_CALL,
            METHOD_TOOLS_LIST, SUPPORTED_PROTOCOL_VERSIONS,
        },
        stdio::StdioConnection,
    },
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::{
    path::Path,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

pub(crate) struct McpClient {
    connection: McpConnection,
    next_id: AtomicU64,
    tasks_tools_call: AtomicBool,
    tools_available: AtomicBool,
    legacy_implicit_schema: AtomicBool,
}

impl std::fmt::Debug for McpClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpClient")
            .field("connection", &self.connection)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for McpConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stdio(_) => f.debug_tuple("Stdio").field(&"<stdio connection>").finish(),
            Self::Http(connection) => f.debug_tuple("Http").field(connection).finish(),
        }
    }
}

enum McpConnection {
    Stdio(Box<StdioConnection>),
    Http(HttpConnection),
}

impl McpConnection {
    fn send_request(
        &self,
        id: RequestId,
        method: &str,
        params: Option<Value>,
        cancellation: Option<&AgentCancellation>,
    ) -> McpResult<Value> {
        match self {
            Self::Stdio(connection) => connection.send_request(id, method, params, cancellation),
            Self::Http(connection) => connection.send_request(id, method, params, cancellation),
        }
    }

    fn server_messages(&self) -> &crate::mcp::server_messages::ServerMessages {
        match self {
            Self::Stdio(connection) => &connection.server_messages,
            Self::Http(connection) => &connection.server_messages,
        }
    }

    fn request_shutdown(&self) {
        match self {
            Self::Stdio(connection) => connection.request_shutdown(),
            Self::Http(connection) => connection.request_shutdown(),
        }
    }

    fn shutdown(&self) {
        match self {
            Self::Stdio(connection) => connection.shutdown(),
            Self::Http(connection) => connection.shutdown(),
        }
    }
}

impl McpClient {
    pub(crate) fn connect_stdio(config: &McpStdioServerConfig) -> McpResult<Self> {
        Ok(Self {
            connection: McpConnection::Stdio(Box::new(StdioConnection::connect(config)?)),
            next_id: AtomicU64::new(1),
            tasks_tools_call: AtomicBool::new(false),
            tools_available: AtomicBool::new(true),
            legacy_implicit_schema: AtomicBool::new(true),
        })
    }

    pub(crate) fn connect_named(
        server_name: Option<&str>,
        config: &McpServerConfig,
        mc_home: Option<&Path>,
    ) -> McpResult<Self> {
        if let Some(server_name) = server_name {
            crate::config::validate_mcp_server_name(server_name)
                .map_err(|error| McpError::Config(error.to_string()))?;
        }
        match config {
            McpServerConfig::Stdio(config) => Self::connect_stdio(config),
            McpServerConfig::Http(config) => Ok(Self {
                connection: McpConnection::Http(HttpConnection::connect_named(
                    server_name,
                    config,
                    mc_home,
                )?),
                next_id: AtomicU64::new(1),
                tasks_tools_call: AtomicBool::new(false),
                tools_available: AtomicBool::new(true),
                legacy_implicit_schema: AtomicBool::new(true),
            }),
        }
    }

    fn next_id(&self) -> McpResult<RequestId> {
        let id = self
            .next_id
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| {
                (id <= i64::MAX as u64).then_some(id + 1)
            })
            .map_err(|_| McpError::Transport("MCP request IDs exhausted".to_owned()))?;
        Ok(RequestId::Number(id as i64))
    }

    fn send_request_inner(
        &self,
        method: &str,
        params: Option<Value>,
        cancellation: Option<&AgentCancellation>,
    ) -> McpResult<Value> {
        let id = self.next_id()?;
        self.connection
            .send_request(id, method, params, cancellation)
    }

    pub(crate) fn send_request(&self, method: &str, params: Option<Value>) -> McpResult<Value> {
        self.send_request_inner(method, params, None)
    }

    pub(crate) fn send_request_cancellable(
        &self,
        method: &str,
        params: Option<Value>,
        cancellation: &AgentCancellation,
    ) -> McpResult<Value> {
        self.send_request_inner(method, params, Some(cancellation))
    }

    pub(crate) fn initialize(&self) -> McpResult<InitializeResult> {
        self.initialize_inner(None)
    }

    pub(crate) fn initialize_cancellable(
        &self,
        cancellation: &AgentCancellation,
    ) -> McpResult<InitializeResult> {
        self.initialize_inner(Some(cancellation))
    }

    fn initialize_inner(
        &self,
        cancellation: Option<&AgentCancellation>,
    ) -> McpResult<InitializeResult> {
        if let Some(cancellation) = cancellation {
            cancellation.check().map_err(McpError::transport)?;
        }
        let params = serde_json::to_value(InitializeRequestParams::default())
            .map_err(McpError::transport)?;
        let http_init = match &self.connection {
            McpConnection::Http(http) => Some((http, http.current_generation())),
            McpConnection::Stdio(_) => None,
        };
        let response = if let Some((http, generation)) = http_init {
            http.send_request_scoped(
                self.next_id()?,
                METHOD_INITIALIZE,
                Some(params),
                cancellation,
                RequestScope {
                    generation: Some(generation),
                    ..RequestScope::default()
                },
            )
        } else {
            match cancellation {
                Some(cancel) => {
                    self.send_request_cancellable(METHOD_INITIALIZE, Some(params), cancel)
                }
                None => self.send_request(METHOD_INITIALIZE, Some(params)),
            }
        };
        let response = match response {
            Err(McpError::SessionExpired { .. })
                if let McpConnection::Http(http) = &self.connection =>
            {
                // A provisional initialize stream expired. The replacement already owns its handshake.
                return http.recovered_initialize(cancellation);
            }
            result => result?,
        };
        if let Some(cancellation) = cancellation {
            cancellation.check().map_err(McpError::transport)?;
        }
        let result: InitializeResult = decode(response)?;
        if !SUPPORTED_PROTOCOL_VERSIONS.contains(&result.protocol_version.as_str()) {
            return Err(McpError::Protocol {
                code: -32602,
                message: format!(
                    "unsupported MCP protocol version {}; supported versions: {}",
                    result.protocol_version,
                    SUPPORTED_PROTOCOL_VERSIONS.join(", ")
                ),
            });
        }
        self.tasks_tools_call
            .store(result.capabilities.tasks_tools_call(), Ordering::Release);
        self.tools_available.store(
            result.protocol_version != "2025-11-25" || result.capabilities.tools.is_some(),
            Ordering::Release,
        );
        self.legacy_implicit_schema.store(
            matches!(
                result.protocol_version.as_str(),
                "2025-03-26" | "2025-06-18"
            ),
            Ordering::Release,
        );
        if let Some(cancellation) = cancellation {
            cancellation.check().map_err(McpError::transport)?;
        }
        let list_changed = result
            .capabilities
            .tools
            .as_ref()
            .is_some_and(|tools| tools.list_changed == Some(true));
        match &self.connection {
            McpConnection::Http(http) => {
                let (_, generation) = http_init.expect("HTTP initialization has a generation");
                match http.send_initialized(generation, list_changed, cancellation) {
                    Err(McpError::SessionExpired { .. }) => {
                        return http.recovered_initialize(cancellation);
                    }
                    result => result?,
                }
            }
            McpConnection::Stdio(stdio) => {
                stdio.server_messages.enable_list_changed(list_changed);
                stdio.send_notification(METHOD_INITIALIZED, None, cancellation)?;
            }
        }
        if let Some(cancellation) = cancellation {
            cancellation.check().map_err(McpError::transport)?;
        }
        Ok(result)
    }

    pub(crate) fn take_tools_stale(&self) -> bool {
        self.connection.server_messages().take_tools_stale()
    }

    pub(crate) fn list_tools(&self, server: &str) -> McpResult<ToolCatalog> {
        self.list_tools_with_init(server).map(|(tools, _)| tools)
    }

    pub(crate) fn list_tools_with_init(
        &self,
        server: &str,
    ) -> McpResult<(ToolCatalog, Option<InitializeResult>)> {
        self.list_tools_inner(server, None)
    }

    pub(crate) fn list_tools_cancellable(
        &self,
        server: &str,
        cancellation: &AgentCancellation,
    ) -> McpResult<ToolCatalog> {
        self.list_tools_inner(server, Some(cancellation))
            .map(|(tools, _)| tools)
    }

    fn list_tools_inner(
        &self,
        server: &str,
        cancellation: Option<&AgentCancellation>,
    ) -> McpResult<(ToolCatalog, Option<InitializeResult>)> {
        let mut wait = match &self.connection {
            McpConnection::Http(http) => Some(http.discovery_wait()),
            McpConnection::Stdio(_) => None,
        };
        let first = self.list_once(server, cancellation, wait.as_mut());
        if matches!(first, Err(McpError::SessionExpired { .. })) {
            // A list is read-only. Restart at page one, never with a cursor from a dead session.
            return self.list_once(server, cancellation, wait.as_mut());
        }
        first
    }

    fn list_once(
        &self,
        server: &str,
        cancellation: Option<&AgentCancellation>,
        wait: Option<&mut DiscoveryWait>,
    ) -> McpResult<(ToolCatalog, Option<InitializeResult>)> {
        let http = match &self.connection {
            McpConnection::Http(http) => Some(http),
            _ => None,
        };
        let discovery = http
            .zip(wait)
            .map(|(http, wait)| http.discovery(wait, cancellation))
            .transpose()?;
        if let Some(state) = &discovery
            && let Some(catalog) = &state.catalog
        {
            return Ok(((**catalog).clone(), state.init.clone()));
        }
        let init = discovery.as_ref().and_then(|state| state.init.as_ref());
        let tasks = init.map_or_else(
            || self.tasks_tools_call.load(Ordering::Acquire),
            |init| init.capabilities.tasks_tools_call(),
        );
        let legacy = init.map_or_else(
            || self.legacy_implicit_schema.load(Ordering::Acquire),
            |init| init.protocol_version != "2025-11-25",
        );
        let generation = discovery.as_ref().map(|state| state.generation);
        if !init.map_or_else(
            || self.tools_available.load(Ordering::Acquire),
            |init| legacy || init.capabilities.tools.is_some(),
        ) {
            return Ok((
                ToolCatalog::default(),
                discovery.and_then(|state| state.init),
            ));
        }
        let mut pages = ToolPages::default();
        let mut cursor = None;
        loop {
            if let Some(cancellation) = cancellation {
                cancellation.check().map_err(McpError::transport)?;
            }
            let params =
                serde_json::to_value(ListToolsParams { cursor }).map_err(McpError::transport)?;
            let response = if let Some(http) = http {
                http.send_request_scoped(
                    self.next_id()?,
                    METHOD_TOOLS_LIST,
                    Some(params),
                    cancellation,
                    RequestScope {
                        generation,
                        ..RequestScope::default()
                    },
                )?
            } else {
                self.send_request_inner(METHOD_TOOLS_LIST, Some(params), cancellation)?
            };
            cursor = pages.add(response)?;
            if cursor.is_none() {
                break;
            }
        }
        if let Some(cancellation) = cancellation {
            cancellation.check().map_err(McpError::transport)?;
        }
        let catalog = pages.into_catalog(server, tasks, legacy, cancellation)?;
        if let Some((http, generation)) = http.zip(generation) {
            http.publish_catalog(generation, &catalog)?;
        }
        Ok((catalog, discovery.and_then(|state| state.init)))
    }

    pub(crate) fn call_tool_cancellable(
        &self,
        name: &str,
        expected: &Tool,
        arguments: Option<Value>,
        cancellation: &AgentCancellation,
    ) -> McpResult<CallToolResult> {
        let params = serde_json::to_value(CallToolParams {
            name: name.to_string(),
            arguments,
        })
        .map_err(McpError::transport)?;
        let value = match &self.connection {
            McpConnection::Http(http) => http.send_request_scoped(
                self.next_id()?,
                METHOD_TOOLS_CALL,
                Some(params),
                Some(cancellation),
                RequestScope {
                    generation: None,
                    tool_call: true,
                    expected: Some(expected.clone()),
                },
            )?,
            McpConnection::Stdio(_) => {
                self.send_request_cancellable(METHOD_TOOLS_CALL, Some(params), cancellation)?
            }
        };
        decode(value)
    }

    pub(crate) fn request_shutdown(&self) {
        self.connection.request_shutdown();
    }

    pub(crate) fn shutdown(&mut self) {
        self.shutdown_shared();
    }

    // Request handles share the client, but only transport teardown takes lifecycle locks.
    // Never wait for active requests before closing: closing must release those requests.
    pub(crate) fn shutdown_shared(&self) {
        self.connection.shutdown();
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
