use super::*;

#[test]
fn cancellation_before_start_skips_provider_request() {
    let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let cancel = Arc::new(AtomicBool::new(true));

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                initial_instructions: &[],
                prompt: "say hi",
                tools: None,
                hooks: None,
                session: None,
                cwd: Path::new("."),
                output_sink: None,
                cancellation: AgentCancellation::new(cancel),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
        )
        .unwrap_err();

    assert!(is_run_canceled(&error));
    assert!(provider.requests().is_empty());
}
