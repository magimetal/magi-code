use super::*;

#[test]
fn token_estimator_uses_usage_or_chars_fallback() {
    assert_eq!(estimate_text_tokens("abcd"), 1);
    assert_eq!(estimate_text_tokens("abcde"), 2);
    assert_eq!(
        usage_input_tokens(&Usage {
            input: 42,
            ..Usage::default()
        }),
        42
    );
}

#[test]
fn context_tokenizer_openai_codex_model_uses_tiktoken() {
    let request = ProviderRequest::from_conversation(
        "gpt-5.5",
        vec![ProviderConversationItem::Message(ChatMessage::user(
            "hello world from tokenizer",
        ))],
    );

    let projected =
        project_provider_request_input_tokens(crate::providers::OPENAI_CODEX_PROVIDER, &request);

    assert_eq!(projected.source, ContextUsageSource::TokenizerEstimate);
    assert!(projected.tokens > 0);
    assert_ne!(
        projected.tokens,
        estimate_provider_request_input_tokens(&request)
    );
}

#[test]
fn context_tokenizer_unknown_provider_uses_fallback_estimate() {
    let request = ProviderRequest::from_conversation(
        "unknown-model",
        vec![ProviderConversationItem::Message(ChatMessage::user(
            "hello",
        ))],
    );

    let projected = project_provider_request_input_tokens("local-ai", &request);

    assert_eq!(projected.source, ContextUsageSource::FallbackEstimate);
    assert_eq!(
        projected.tokens,
        estimate_provider_request_input_tokens(&request)
    );
}

#[test]
fn context_tokenizer_counts_request_item_variants_without_panic() {
    let request = ProviderRequest::from_conversation(
        "gpt-5.5",
        vec![
            ProviderConversationItem::Message(ChatMessage::system("system")),
            ProviderConversationItem::ResponseItem(json!({
                "type": "function_call",
                "call_id": "call_1",
                "name": "read",
                "arguments": "{}"
            })),
            ProviderConversationItem::ToolResult(ProviderToolResult {
                call_id: "call_1".to_string(),
                tool_name: "read".to_string(),
                success: true,
                output: "file text".to_string(),
            }),
            ProviderConversationItem::LegacyReplayNote {
                event_type: "legacy".to_string(),
                content: "payload".to_string(),
            },
        ],
    );

    let projected =
        project_provider_request_input_tokens(crate::providers::OPENAI_CODEX_PROVIDER, &request);
    let text_projection = project_text_tokens(
        crate::providers::OPENAI_CODEX_PROVIDER,
        "gpt-5.5",
        "assistant output",
    );

    assert_eq!(projected.source, ContextUsageSource::TokenizerEstimate);
    assert!(projected.tokens > 0);
    assert_eq!(
        text_projection.source,
        ContextUsageSource::TokenizerProjection
    );
    assert!(text_projection.tokens > 0);
}
