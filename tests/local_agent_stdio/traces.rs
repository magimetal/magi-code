//! Optional capture of passing synthetic workflows for independent consumers.
use super::*;

pub(super) fn save(name: &str, frames: &[Value]) {
    let Some(directory) = std::env::var_os("LOCAL_AGENT_TRACE_DIRECTORY") else {
        return;
    };
    let revision =
        std::env::var("LOCAL_AGENT_TESTED_REVISION").expect("capture requires exact tested commit");
    assert_eq!(revision.len(), 40);
    assert!(revision.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let trace = json!({
        "synthetic":true,
        "fixture_version":1,
        "protocol":"magi-code.local-agent",
        "protocol_version":1,
        "package_version":env!("CARGO_PKG_VERSION"),
        "tested_revision":revision,
        "platform":std::env::consts::OS,
        "scenario":name,
        "frames":frames,
    });
    let directory = std::path::PathBuf::from(directory);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join(format!("{name}.json")),
        serde_json::to_vec_pretty(&trace).unwrap(),
    )
    .unwrap();
}
