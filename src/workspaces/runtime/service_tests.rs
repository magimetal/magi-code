use super::*;
use crate::{
    cancellation::AgentCancellation,
    config::{LspServerConfig, McPaths, Settings},
    tools::ToolRuntime,
};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

// Real JSON-RPC child records initialize/document routing and graceful exit.
const SERVER: &str = r#"
import json, os, sys
log = open('lsp-events.jsonl', 'a', buffering=1)
def read():
    length = 0
    while True:
        line = sys.stdin.buffer.readline()
        if not line: return None
        if line == b'\r\n': break
        if line.lower().startswith(b'content-length:'): length = int(line.split(b':', 1)[1])
    return json.loads(sys.stdin.buffer.read(length))
def send(value):
    body = json.dumps(value).encode()
    sys.stdout.buffer.write(b'Content-Length: ' + str(len(body)).encode() + b'\r\n\r\n' + body)
    sys.stdout.buffer.flush()
while True:
    msg = read()
    if msg is None: break
    method = msg.get('method')
    log.write(json.dumps({'cwd': os.getcwd(), 'message': msg}) + '\n')
    if method == 'initialize':
        send({'jsonrpc': '2.0', 'id': msg['id'], 'result': {'capabilities': {'textDocumentSync': 1}}})
    elif method in ['textDocument/didOpen', 'textDocument/didChange']:
        td = msg['params']['textDocument']
        send({'jsonrpc': '2.0', 'method': 'textDocument/publishDiagnostics', 'params': {
            'uri': td['uri'], 'version': td['version'], 'diagnostics': [{
                'range': {'start': {'line': 0, 'character': 0}, 'end': {'line': 0, 'character': 1}},
                'severity': 1, 'message': os.getcwd()}]}})
    elif method == 'shutdown':
        send({'jsonrpc': '2.0', 'id': msg['id'], 'result': None})
    elif method == 'exit': break
log.close()
"#;

#[test]
fn mapped_lsp_roots_and_subagent_clones_keep_service_context_and_join_children() {
    let temp = tempfile::tempdir().unwrap();
    let sources = [temp.path().join("alpha"), temp.path().join("beta")];
    for source in &sources {
        std::fs::create_dir(source).unwrap();
        std::fs::write(source.join("main.rs"), "fn main() {}\n").unwrap();
    }
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("config"), temp.path().to_owned());
    let store = WorkspaceStore::for_config_root(&paths.root);
    let workspace = store.create_workspace("multi", &sources).unwrap();
    let cancel = AgentCancellation::default();
    let first = store
        .create_isolated_instance(&workspace.id, "first", &cancel)
        .unwrap();
    let second = store
        .create_isolated_instance(&workspace.id, "second", &cancel)
        .unwrap();
    let contexts = [
        store.instance_context(&first).unwrap(),
        store.instance_context(&second).unwrap(),
    ];
    let mut runtimes = Vec::new();
    for context in &contexts {
        let mut settings = Settings::default();
        settings.jev.enabled = false;
        settings.lsp.enabled = true;
        settings.lsp.servers.insert(
            "rust-analyzer".into(),
            LspServerConfig {
                command: "python3".into(),
                args: vec!["-u".into(), "-c".into(), SERVER.into()],
                enabled: true,
            },
        );
        let runtime = ToolRuntime::new_with_full_settings_and_mcp_with_disabled_tools(
            context.cwd.clone(),
            paths.clone().with_instance(context.clone()),
            settings,
            None,
            Arc::new(Mutex::new(HashSet::new())),
        )
        .unwrap();
        let clone = runtime
            .clone_for_cwd_with_subagent_depth(&context.roots[0].copy, 1)
            .unwrap();
        for root in &context.roots {
            let path = root.copy.join("main.rs");
            assert!(
                clone
                    .dispatch(
                        "write",
                        serde_json::json!({"path":path, "content":"fn main() { todo!() }\n"})
                    )
                    .success
            );
            let diagnostics = clone
                .lsp_manager_for_path(&path)
                .unwrap()
                .sync_and_wait_diagnostics(
                    crate::lsp::EditDiagnosticsRequest {
                        path: &path,
                        content: "fn main() { todo!() }\n".into(),
                    },
                    Instant::now() + Duration::from_secs(3),
                    &cancel,
                )
                .unwrap();
            assert!(
                diagnostics.contains(root.copy.to_str().unwrap()),
                "{diagnostics}"
            );
            let other = contexts
                .iter()
                .find(|other| other.instance_id != context.instance_id)
                .unwrap();
            assert!(
                clone
                    .lsp_manager_for_path(&other.roots[0].copy.join("main.rs"))
                    .is_none()
            );
        }
        drop(clone);
        runtimes.push(runtime);
    }
    drop(runtimes);
    for context in &contexts {
        for root in &context.roots {
            let events = std::fs::read_to_string(root.copy.join("lsp-events.jsonl")).unwrap();
            let events = events
                .lines()
                .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                .collect::<Vec<_>>();
            assert!(
                events
                    .iter()
                    .all(|event| event["cwd"] == root.copy.to_string_lossy().as_ref())
            );
            let initialize = events
                .iter()
                .find(|event| event["message"]["method"] == "initialize")
                .unwrap();
            assert_eq!(
                initialize["message"]["params"]["rootUri"],
                format!("file://{}", root.copy.display())
            );
            assert_eq!(events.last().unwrap()["message"]["method"], "exit");
        }
    }
}
