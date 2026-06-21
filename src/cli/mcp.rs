use crate::{
    config::{McPaths, McpServerConfig, McpServersSettings, read_settings},
    mcp::{
        McpClient,
        manager::{McpManager, McpServerStatus},
    },
};
use anyhow::Result;
use std::io::Write;

pub(crate) fn run_list(stdout: &mut impl Write, stderr: &mut impl Write) -> Result<()> {
    let paths = McPaths::resolve()?;
    let settings = read_settings(&paths)?;
    writeln!(stdout, "MCP servers")?;
    if settings.mcp_servers.is_empty() {
        writeln!(stdout, "  none configured")?;
        return Ok(());
    }

    let manager = McpManager::from_settings(&settings.mcp_servers);
    for (name, config) in &settings.mcp_servers {
        let server_type = match config {
            McpServerConfig::Stdio(_) => "stdio",
        };
        if !config.enabled() {
            writeln!(stdout, "  {name} ({server_type}): disabled")?;
            continue;
        }
        match manager.statuses().get(name) {
            Some(McpServerStatus::Connected { tool_count, .. }) => {
                writeln!(
                    stdout,
                    "  {name} ({server_type}): connected ({tool_count} tools)"
                )?;
            }
            Some(McpServerStatus::Failed { phase, error }) => {
                writeln!(stdout, "  {name} ({server_type}): failed during {phase}")?;
                writeln!(stderr, "mcp {name}: {phase} failed: {error}")?;
            }
            None => {
                writeln!(stdout, "  {name} ({server_type}): failed during startup")?;
                writeln!(stderr, "mcp {name}: startup failed without status")?;
            }
        }
    }
    Ok(())
}

pub(crate) fn run_test(
    server: &str,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> Result<()> {
    let paths = McPaths::resolve()?;
    let settings = read_settings(&paths)?;
    let config = settings
        .mcp_servers
        .get(server)
        .ok_or_else(|| anyhow::anyhow!("MCP server '{server}' is not configured"))?;
    if !config.enabled() {
        anyhow::bail!("MCP server '{server}' is disabled");
    }

    writeln!(stdout, "Testing MCP server: {server}")?;
    let mut client = connect_selected(server, &settings.mcp_servers, stderr)?;
    let init = client.initialize().map_err(|error| {
        let _ = writeln!(stderr, "mcp {server}: initialize failed: {error}");
        anyhow::anyhow!(error)
    })?;
    let tools = client.list_tools().map_err(|error| {
        let _ = writeln!(stderr, "mcp {server}: tools/list failed: {error}");
        anyhow::anyhow!(error)
    })?;

    writeln!(stdout, "Connected")?;
    writeln!(stdout, "  server: {}", init.server_info.name)?;
    writeln!(stdout, "  version: {}", init.server_info.version)?;
    writeln!(stdout, "  protocol: {}", init.protocol_version)?;
    writeln!(stdout, "  tools: {}", tools.len())?;
    for tool in tools {
        let description = tool.description.as_deref().unwrap_or("");
        if description.is_empty() {
            writeln!(stdout, "    - {}", tool.name)?;
        } else {
            writeln!(stdout, "    - {}: {description}", tool.name)?;
        }
    }
    client.shutdown();
    Ok(())
}

fn connect_selected(
    server: &str,
    settings: &McpServersSettings,
    stderr: &mut impl Write,
) -> Result<McpClient> {
    let config = settings
        .get(server)
        .expect("server presence validated before connect");
    McpClient::connect(config).map_err(|error| {
        let _ = writeln!(stderr, "mcp {server}: spawn failed: {error}");
        anyhow::anyhow!(error)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_with_empty_settings_is_human_readable() {
        let temp = tempfile::TempDir::new().unwrap();
        let _lock = crate::test_support::env::env_lock();
        crate::test_support::env::set_env_var("MC_HOME", temp.path());
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();

        run_list(&mut stdout, &mut stderr).unwrap();

        assert!(
            String::from_utf8(stdout)
                .unwrap()
                .contains("none configured")
        );
        assert!(stderr.is_empty());
        crate::test_support::env::remove_env_var("MC_HOME");
    }
}
