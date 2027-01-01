use crate::{
    cancellation::AgentCancellation,
    config::{McpServerConfig, McpServersSettings, validate_mcp_server_name},
    mcp::{
        CallToolResult, McpClient, McpError, McpResult, QualifiedMcpToolName, Tool,
        catalog::{OutputCheck, ToolCatalog},
        protocol::StructuredCheckNote,
    },
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, path::Path, sync::Arc};

#[derive(Debug)]
pub(crate) struct McpManager {
    servers: Vec<McpServerHandle>,
    routes: HashMap<QualifiedMcpToolName, (usize, String)>,
    statuses: HashMap<String, McpServerStatus>,
    shutting_down: bool,
}

#[derive(Debug)]
pub(crate) struct McpServerHandle {
    client: Arc<McpClient>,
    name: String,
    tools_digest: [u8; 32],
    retry_refresh: bool,
    refreshing: bool,
    catalog: ToolCatalog,
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedMcpToolCall {
    client: Arc<McpClient>,
    raw_tool_name: String,
    expected: Tool,
    output_check: Option<OutputCheck>,
    legacy_structured_content: bool,
}

impl ResolvedMcpToolCall {
    pub(crate) fn call_tool_cancellable(
        &self,
        arguments: Option<Value>,
        cancellation: &AgentCancellation,
    ) -> McpResult<CallToolResult> {
        let mut result = self.client.call_tool_cancellable(
            &self.raw_tool_name,
            &self.expected,
            arguments,
            cancellation,
        )?;
        if let (Some(check), Some(content)) = (&self.output_check, &result.structured_content) {
            let valid = match check {
                OutputCheck::Unchecked => None,
                OutputCheck::Checked(_) if cancellation.is_canceled() => None,
                OutputCheck::Checked(validator) => validator
                    .check(content)
                    .map(|valid| valid && (self.legacy_structured_content || content.is_object())),
            };
            match valid {
                Some(true) => {}
                Some(false) => {
                    result.structured_content = None;
                    result.structured_check_note = Some(StructuredCheckNote::Omitted);
                }
                None => result.structured_check_note = Some(StructuredCheckNote::Unchecked),
            }
        }
        Ok(result)
    }
}

#[derive(Debug, Clone)]
pub(crate) enum McpServerStatus {
    Connected { tool_count: usize },
    RefreshFailed { tool_count: usize },
    Failed { error: String, phase: String },
}

impl McpManager {
    pub(crate) fn from_settings_with_paths(
        mcp_servers: &McpServersSettings,
        mc_home: Option<&Path>,
    ) -> Self {
        let mut manager = Self {
            servers: Vec::new(),
            routes: HashMap::new(),
            statuses: HashMap::new(),
            shutting_down: false,
        };
        for (server_name, config) in mcp_servers {
            if !config.enabled() {
                continue;
            }
            if let Err(error) = validate_mcp_server_name(server_name) {
                manager.record_failure(server_name, "config", error);
                continue;
            }
            match Self::connect_server(server_name, config, mc_home, None) {
                Ok((client, catalog)) => {
                    let server_index = manager.servers.len();
                    let route_result = manager.validate_routes(server_index, &catalog);
                    match route_result {
                        Ok(routes) => {
                            manager.servers.push(McpServerHandle {
                                client: Arc::new(client),
                                name: server_name.clone(),
                                tools_digest: tools_digest(&catalog),
                                retry_refresh: false,
                                refreshing: false,
                                catalog,
                            });
                            manager.routes.extend(routes);
                            manager.statuses.insert(
                                server_name.clone(),
                                McpServerStatus::Connected {
                                    tool_count: manager.servers[server_index].catalog.tools.len(),
                                },
                            );
                        }
                        Err(error) => manager.record_failure(server_name, "route", error),
                    }
                }
                Err((phase, error)) => manager.record_failure(server_name, phase, error),
            }
        }
        manager
    }

    pub(crate) fn from_settings_strict_cancellable(
        mcp_servers: &McpServersSettings,
        mc_home: Option<&Path>,
        cancellation: &AgentCancellation,
    ) -> McpResult<Self> {
        Self::from_settings_strict_inner(mcp_servers, mc_home, Some(cancellation))
    }

    fn from_settings_strict_inner(
        mcp_servers: &McpServersSettings,
        mc_home: Option<&Path>,
        cancellation: Option<&AgentCancellation>,
    ) -> McpResult<Self> {
        let mut manager = Self {
            servers: Vec::new(),
            routes: HashMap::new(),
            statuses: HashMap::new(),
            shutting_down: false,
        };

        for (server_name, config) in mcp_servers {
            if let Some(cancellation) = cancellation
                && let Err(error) = cancellation.check()
            {
                manager.shutdown();
                return Err(McpError::transport(error));
            }
            if !config.enabled() {
                continue;
            }
            if let Err(error) = validate_mcp_server_name(server_name) {
                manager.shutdown();
                return Err(McpError::Config(format!(
                    "MCP server '{server_name}' failed during config validation: {error}"
                )));
            }
            let (client, catalog) =
                match Self::connect_server(server_name, config, mc_home, cancellation) {
                    Ok(connected) => connected,
                    Err((phase, error)) => {
                        manager.shutdown();
                        return Err(McpError::Config(format!(
                            "MCP server '{server_name}' failed during {phase}: {error}"
                        )));
                    }
                };
            let server_index = manager.servers.len();
            let routes = match manager.validate_routes(server_index, &catalog) {
                Ok(routes) => routes,
                Err(error) => {
                    manager.shutdown();
                    return Err(McpError::Config(format!(
                        "MCP server '{server_name}' failed during route validation: {error}"
                    )));
                }
            };
            manager.servers.push(McpServerHandle {
                client: Arc::new(client),
                name: server_name.clone(),
                tools_digest: tools_digest(&catalog),
                retry_refresh: false,
                refreshing: false,
                catalog,
            });
            manager.routes.extend(routes);
            manager.statuses.insert(
                server_name.clone(),
                McpServerStatus::Connected {
                    tool_count: manager.servers[server_index].catalog.tools.len(),
                },
            );
        }
        Ok(manager)
    }

    fn connect_server(
        server_name: &str,
        config: &McpServerConfig,
        mc_home: Option<&Path>,
        cancellation: Option<&AgentCancellation>,
    ) -> Result<(McpClient, ToolCatalog), (&'static str, McpError)> {
        let connect_phase = match config {
            McpServerConfig::Stdio(_) => "spawn",
            McpServerConfig::Http(_) => "connect",
        };
        if let Some(cancellation) = cancellation {
            cancellation
                .check()
                .map_err(|error| (connect_phase, McpError::transport(error)))?;
        }
        let client = McpClient::connect_named(Some(server_name), config, mc_home)
            .map_err(|error| (connect_phase, error))?;
        if let Some(cancellation) = cancellation {
            cancellation
                .check()
                .map_err(|error| (connect_phase, McpError::transport(error)))?;
        }
        match cancellation {
            Some(cancellation) => client.initialize_cancellable(cancellation),
            None => client.initialize(),
        }
        .map_err(|error| ("initialize", error))?;
        if let Some(cancellation) = cancellation {
            cancellation
                .check()
                .map_err(|error| ("initialize", McpError::transport(error)))?;
        }
        let catalog = match cancellation {
            Some(cancellation) => client.list_tools_cancellable(server_name, cancellation),
            None => client.list_tools(server_name),
        }
        .map_err(|error| ("list_tools", error))?;
        if let Some(cancellation) = cancellation {
            cancellation
                .check()
                .map_err(|error| ("list_tools", McpError::transport(error)))?;
        }
        Ok((client, catalog))
    }

    fn validate_routes(
        &self,
        server_index: usize,
        catalog: &ToolCatalog,
    ) -> McpResult<HashMap<QualifiedMcpToolName, (usize, String)>> {
        let mut routes = HashMap::new();
        for qualified in catalog.tools.keys() {
            if self
                .routes
                .get(qualified)
                .is_some_and(|(index, _)| *index != server_index)
            {
                return Err(McpError::Config(format!(
                    "duplicate MCP tool route '{qualified}'"
                )));
            }
            routes.insert(
                qualified.clone(),
                (server_index, qualified.tool().to_owned()),
            );
        }
        Ok(routes)
    }

    fn record_failure(
        &mut self,
        server_name: &str,
        phase: impl Into<String>,
        error: impl std::fmt::Display,
    ) {
        self.statuses.insert(
            server_name.to_string(),
            McpServerStatus::Failed {
                error: bounded_error(error.to_string()),
                phase: phase.into(),
            },
        );
    }

    /// Runs only at a new user-turn boundary. Network work never holds the manager lock.
    pub(crate) fn refresh_stale_servers(
        shared: &Arc<std::sync::Mutex<Self>>,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<()> {
        let server_count = shared
            .lock()
            .map_err(|_| anyhow::anyhow!("MCP manager lock poisoned"))?
            .servers
            .len();
        for index in 0..server_count {
            cancellation.check()?;
            let job = {
                let mut manager = shared
                    .lock()
                    .map_err(|_| anyhow::anyhow!("MCP manager lock poisoned"))?;
                if manager.shutting_down {
                    return Ok(());
                }
                let server = &mut manager.servers[index];
                if server.refreshing {
                    continue;
                }
                let notified = server.client.take_tools_stale();
                if !notified && !server.retry_refresh {
                    continue;
                }
                let retry = !notified && server.retry_refresh;
                server.retry_refresh = false;
                server.refreshing = true;
                (Arc::clone(&server.client), retry, server.name.clone())
            };
            let result = job.0.list_tools_cancellable(&job.2, cancellation);
            let mut manager = shared
                .lock()
                .map_err(|_| anyhow::anyhow!("MCP manager lock poisoned"))?;
            manager.servers[index].refreshing = false;
            if manager.shutting_down {
                return Ok(());
            }
            let name = manager.servers[index].name.clone();
            let result = result.and_then(|catalog| {
                let routes = manager.validate_routes(index, &catalog)?;
                Ok((catalog, routes))
            });
            match result {
                Ok((catalog, routes)) => {
                    let digest = tools_digest(&catalog);
                    if digest != manager.servers[index].tools_digest {
                        manager
                            .routes
                            .retain(|_, (server_index, _)| *server_index != index);
                        manager.routes.extend(routes);
                        manager.servers[index].tools_digest = digest;
                    }
                    manager.servers[index].catalog = catalog;
                    let tool_count = manager.servers[index].catalog.tools.len();
                    manager
                        .statuses
                        .insert(name, McpServerStatus::Connected { tool_count });
                }
                Err(_) => {
                    // Never expose server-controlled error bodies or credentials in refresh status.
                    manager.servers[index].retry_refresh = !job.1;
                    let tool_count = manager.servers[index].catalog.tools.len();
                    manager
                        .statuses
                        .insert(name, McpServerStatus::RefreshFailed { tool_count });
                }
            }
            cancellation.check()?;
        }
        Ok(())
    }

    pub(crate) fn resolve(&self, qualified_name: &str) -> Option<(usize, String)> {
        self.routes.get(qualified_name).cloned()
    }

    pub(crate) fn resolve_tool_call(
        &self,
        qualified_name: &str,
        expected: Option<&Tool>,
    ) -> McpResult<ResolvedMcpToolCall> {
        if self.shutting_down {
            return Err(McpError::Transport(
                "MCP manager is shutting down".to_string(),
            ));
        }
        let (server_index, raw_tool_name) = self.resolve(qualified_name).ok_or_else(|| {
            let unavailable =
                self.servers.iter().find_map(|server| {
                    server.catalog.unavailable.iter().find_map(|(key, reason)| {
                        (key.as_str() == qualified_name).then_some(*reason)
                    })
                });
            if let Some(reason) = unavailable {
                McpError::Config(format!("MCP tool {reason}"))
            } else {
                McpError::Config(format!("unknown MCP tool route '{qualified_name}'"))
            }
        })?;
        let server = self.servers.get(server_index).ok_or_else(|| {
            McpError::Config(format!("unknown MCP tool route '{qualified_name}'"))
        })?;
        let Some(expected) =
            expected.filter(|expected| server.catalog.tools.get(qualified_name) == Some(*expected))
        else {
            return Err(McpError::Config("MCP tool is not in this turn’s catalog or its descriptor changed; request was not sent".to_owned()));
        };
        Ok(ResolvedMcpToolCall {
            client: Arc::clone(&server.client),
            raw_tool_name,
            expected: expected.clone(),
            output_check: server.catalog.output_checks.get(qualified_name).cloned(),
            legacy_structured_content: server.catalog.legacy_structured_content,
        })
    }

    pub(crate) fn list_tool_definitions(&self) -> Vec<(QualifiedMcpToolName, Tool)> {
        let mut definitions = self
            .routes
            .iter()
            .filter_map(|(qualified, (server_index, _raw_tool_name))| {
                let tool = self
                    .servers
                    .get(*server_index)?
                    .catalog
                    .tools
                    .get(qualified)?;
                Some((qualified.clone(), tool.clone()))
            })
            .collect::<Vec<_>>();
        definitions.sort_by(|left, right| left.0.cmp(&right.0));
        definitions
    }

    pub(crate) fn notices(&self, server_name: &str) -> impl Iterator<Item = &str> {
        self.servers
            .iter()
            .find(|server| server.name == server_name)
            .into_iter()
            .flat_map(|server| server.catalog.diagnostics())
    }

    pub(crate) fn statuses(&self) -> &HashMap<String, McpServerStatus> {
        &self.statuses
    }

    pub(crate) fn shutdown(&mut self) {
        self.shutting_down = true;
        // Stop every server before any notification/pipe join or HTTP DELETE can wait.
        for server in &self.servers {
            server.client.request_shutdown();
        }
        for server in &self.servers {
            server.client.shutdown_shared();
        }
    }
}

impl Drop for McpManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn tools_digest(catalog: &ToolCatalog) -> [u8; 32] {
    let sorted = catalog.tools.values().collect::<Vec<_>>();
    Sha256::digest(serde_json::to_vec(&sorted).expect("MCP tools serialize")).into()
}

fn bounded_error(mut error: String) -> String {
    const MAX_ERROR_BYTES: usize = 512;
    if error.len() > MAX_ERROR_BYTES {
        let truncate_at = error
            .char_indices()
            .map(|(index, _)| index)
            .take_while(|index| *index <= MAX_ERROR_BYTES)
            .last()
            .unwrap_or(0);
        error.truncate(truncate_at);
        error.push_str("...");
    }
    error
}
