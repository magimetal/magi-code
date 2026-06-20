use eval_core::Agent;
use magi_code_evals::MagiCodeAgent;

#[test]
#[ignore = "requires ANTHROPIC_API_KEY and live Anthropic access"]
fn live_anthropic_read_cases_smoke() {
    if std::env::var_os("ANTHROPIC_API_KEY").is_none() {
        eprintln!("skipping live Anthropic read smoke: ANTHROPIC_API_KEY not set");
        return;
    }
    let model =
        std::env::var("ANTHROPIC_MODEL").unwrap_or_else(|_| "claude-sonnet-4-20250514".to_owned());
    let agent = MagiCodeAgent::anthropic(model).expect("live Anthropic agent");
    let artifacts = agent
        .run("Read README.md using the read tool with paths [\"README.md\"].")
        .expect("live Anthropic run");

    assert!(
        artifacts.tool_calls.iter().any(|call| call.name == "read"),
        "expected live model to call read, got {:?}",
        artifacts.tool_calls
    );
}
