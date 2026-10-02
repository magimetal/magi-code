use super::*;
use serde_json::json;

#[test]
fn stream_parser_accepts_crlf_framed_events() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk("data: {\"delta\":\"hello\"}\r\n\r\ndata: [DONE]\r\n\r\n")
        .unwrap();

    assert_eq!(
        events,
        vec![
            ProviderEvent::TextDelta("hello".to_string()),
            ProviderEvent::Done
        ]
    );
    assert_eq!(parser.finish().unwrap(), Vec::<ProviderEvent>::new());
}

#[test]
fn stream_parser_accepts_mixed_line_endings() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            "data: {\"delta\":\"one\"}\n\n",
            "data: {\"delta\":\"two\"}\r\n\r\n",
            "data: {\"delta\":\"three\"}\n\r\n",
            "data: [DONE]\r\n\n"
        ))
        .unwrap();

    assert_eq!(
        events,
        vec![
            ProviderEvent::TextDelta("one".to_string()),
            ProviderEvent::TextDelta("two".to_string()),
            ProviderEvent::TextDelta("three".to_string()),
            ProviderEvent::Done
        ]
    );
    assert_eq!(parser.finish().unwrap(), Vec::<ProviderEvent>::new());
}

#[test]
fn stream_parser_reports_malformed_json() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let error = parser
        .push_chunk("data: {bad}\n\n")
        .unwrap_err()
        .to_string();
    assert!(error.contains("malformed provider SSE data JSON"));
}

#[test]
fn stream_parser_reports_incomplete_event_buffer() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    parser.push_chunk("data: {\"type\"").unwrap();
    let error = parser.finish().unwrap_err().to_string();
    assert!(error.contains("incomplete event buffer"));
}

#[test]
fn stream_parser_accepts_done_event() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    assert_eq!(
        parser.push_chunk("data: [DONE]\n\n").unwrap(),
        vec![ProviderEvent::Done]
    );
    assert_eq!(parser.finish().unwrap(), Vec::<ProviderEvent>::new());
}

#[test]
fn stream_parser_errors_on_empty_eof_without_terminal_completion() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let error = parser.finish().unwrap_err().to_string();
    assert!(error.contains("missing provider stream completion"));
}

#[test]
fn stream_parser_errors_on_clean_eof_after_partial_text_without_terminal_completion() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    assert_eq!(
        parser
            .push_chunk("data: {\"delta\":\"partial\"}\n\n")
            .unwrap(),
        vec![ProviderEvent::TextDelta("partial".to_string())]
    );
    let error = parser.finish().unwrap_err().to_string();
    assert!(error.contains("missing provider stream completion"));
}

#[test]
fn stream_parser_emits_done_once_for_response_completed_and_done_sentinel() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            "data: {\"type\":\"response.completed\"}\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| **event == ProviderEvent::Done)
            .count(),
        1
    );
    assert_eq!(parser.finish().unwrap(), Vec::<ProviderEvent>::new());
}

#[test]
fn stream_parser_parses_terminal_response_completed_payload_before_done() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            "data: {\"type\":\"response.completed\",",
            "\"response\":{\"usage\":{\"input_tokens\":2,\"output_tokens\":3,\"total_tokens\":5},",
            "\"output\":[{\"type\":\"function_call\",\"call_id\":\"call_1\",",
            "\"name\":\"read\",\"arguments\":{\"path\":\"src/lib.rs\"}}]}}\n\n"
        ))
        .unwrap();
    assert_eq!(
        events,
        vec![
            ProviderEvent::ResponseItem(json!({
                "type":"function_call",
                "call_id":"call_1",
                "name":"read",
                "arguments":{"path":"src/lib.rs"}
            })),
            ProviderEvent::ToolCall(ToolCall {
                id: "call_1".to_string(),
                name: "read".to_string(),
                arguments: json!({"path":"src/lib.rs"}),
            }),
            ProviderEvent::UsageObserved(UsageObservation {
                usage: Usage {
                    input: 2,
                    output: 3,
                    cache_read: 0,
                    cache_write: 0,
                    total: 5,
                    reasoning_tokens: None,
                },
                presence: UsagePresence {
                    input: true,
                    output: true,
                    total: true,
                    ..UsagePresence::default()
                },
            }),
            ProviderEvent::Done,
        ]
    );
}

#[test]
fn stream_parser_reports_unsafe_tool_call_progress_without_raw_arguments() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let outcome = parser
        .push_chunk_outcome(
            r#"data: {"type":"response.function_call_arguments.delta","item_id":"call_1","delta":"{\"token\":\"SECRET"}

"#,
        )
        .unwrap();

    assert!(outcome.events.is_empty());
    assert!(outcome.semantic_progress);
    assert!(outcome.unsafe_recovery_progress);
}

#[test]
fn service_tier_only_event_is_not_semantic_progress() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let outcome = parser
        .push_chunk_outcome("data: {\"service_tier\":\"priority\"}\n\n")
        .unwrap();

    assert_eq!(
        outcome.events,
        vec![ProviderEvent::ServiceTier("priority".into())]
    );
    assert!(!outcome.semantic_progress);
}

#[test]
fn prompt_cache_usage_parser_reads_response_and_chat_cached_tokens() {
    let response_usage = parse_usage(&json!({
        "usage": {
            "input_tokens": 10,
            "output_tokens": 4,
            "input_tokens_details": {"cached_tokens": 6},
            "cache_write_tokens": 2,
            "total_tokens": 14,
            "output_tokens_details": {"reasoning_tokens": 23}
        }
    }))
    .unwrap();
    assert_eq!(
        response_usage.usage,
        Usage {
            input: 10,
            output: 4,
            cache_read: 6,
            cache_write: 2,
            total: 14,
            reasoning_tokens: Some(23),
        }
    );
    assert_eq!(response_usage.input_tokens, Some(10));
    assert_eq!(response_usage.reasoning_tokens, Some(23));

    let chat_usage = parse_usage(&json!({
        "usage": {
            "prompt_tokens": 11,
            "completion_tokens": 5,
            "prompt_tokens_details": {"cached_tokens": 7},
            "cache_write_tokens": 4,
            "input_tokens_details": {"cache_write_tokens": 5},
            "total_tokens": 16
        }
    }))
    .unwrap();
    assert_eq!(
        chat_usage.usage,
        Usage {
            input: 11,
            output: 5,
            cache_read: 7,
            cache_write: 4,
            total: 16,
            reasoning_tokens: None,
        }
    );
    assert_eq!(chat_usage.input_tokens, Some(11));

    let both = parse_usage(&json!({
        "usage": {
            "input_tokens": 8,
            "output_tokens": 1,
            "input_tokens_details": {"cached_tokens": 3},
            "prompt_tokens_details": {"cached_tokens": 9}
        }
    }))
    .unwrap();
    assert_eq!(both.usage.cache_read, 3);
    let explicit_zero = parse_usage(&json!({
        "usage": {"prompt_tokens": 1, "completion_tokens": 1,
            "prompt_tokens_details": {"cached_tokens": 0}}
    }))
    .unwrap();
    assert_eq!(explicit_zero.usage.cache_read, 0);
    assert!(explicit_zero.presence.cache_read);
    let missing = parse_usage(&json!({
        "usage": {"prompt_tokens": 1, "completion_tokens": 1}
    }))
    .unwrap();
    assert!(!missing.presence.cache_read);
    let nested_response_usage = parse_usage(&json!({
        "response": {
            "usage": {
                "input_tokens": 12,
                "output_tokens": 6,
                "total_tokens": 18,
                "output_tokens_details": {"reasoning_tokens": 5},
                "input_tokens_details": {"cache_write_tokens": 3},
                "prompt_tokens_details": {"cache_write_tokens": 4},
            }
        }
    }))
    .unwrap();
    assert_eq!(nested_response_usage.usage.reasoning_tokens, Some(5));
    assert_eq!(nested_response_usage.usage.cache_write, 3);
    let root_wins = parse_usage(&json!({
        "usage": {
            "input_tokens": 1,
            "cache_write_tokens": 7,
            "input_tokens_details": {"cache_write_tokens": 8},
            "prompt_tokens_details": {"cache_write_tokens": 9}
        }
    }))
    .unwrap();
    assert_eq!(root_wins.usage.cache_write, 7);
}

#[test]
fn parse_usage_ignores_unknown_counters_but_preserves_zero() {
    let mut parser = StreamParser::default();
    for usage in [json!(null), json!([]), json!("usage"), json!(42), json!({})] {
        let frame = json!({"usage": usage});
        assert_eq!(parse_usage(&frame), None, "{frame}");
        assert!(
            parser
                .push_chunk(&format!("data: {frame}\n\n"))
                .unwrap()
                .is_empty()
        );
    }
    assert_eq!(parse_usage(&json!({})), None);
    for counter in [
        json!(null),
        json!("0"),
        json!(-1),
        json!(1.5),
        json!(true),
        json!([]),
        json!({}),
    ] {
        let mut frame = json!({"usage": {
            "input_tokens": counter,
            "output_tokens": counter,
            "total_tokens": counter,
            "input_tokens_details": {"cached_tokens": counter},
            "cache_write_tokens": counter,
            "output_tokens_details": {"reasoning_tokens": counter}
        }});
        assert_eq!(parse_usage(&frame), None, "{frame}");
        frame["usage"]["output_tokens"] = json!(0);
        let parsed = parse_usage(&frame).unwrap();
        assert_eq!(parsed.input_tokens, None);
        assert_eq!(parsed.usage.output, 0);
        assert_eq!(
            parsed.presence,
            UsagePresence {
                output: true,
                ..Default::default()
            }
        );
    }
}

#[test]
fn parse_usage_chat_reasoning_falls_back_to_valid_numeric_counters() {
    for primary in [json!(null), json!("invalid"), json!(0), json!(3)] {
        let parsed = parse_usage(&json!({"usage": {
            "input_tokens": null, "prompt_tokens": 0,
            "output_tokens": null, "completion_tokens": 8,
            "output_tokens_details": {"reasoning_tokens": primary},
            "completion_tokens_details": {"reasoning_tokens": 5}
        }}))
        .unwrap();
        assert_eq!(parsed.input_tokens, Some(0));
        assert_eq!(parsed.usage.output, 8);
        assert_eq!(parsed.reasoning_tokens, primary.as_u64().or(Some(5)));
        assert!(parsed.presence.input && parsed.presence.output && parsed.presence.reasoning);
    }
    let mut parser = StreamParser::default();
    let events = parser
        .push_chunk(
            "data: {\"usage\":{\"completion_tokens_details\":{\"reasoning_tokens\":0}}}\n\n",
        )
        .unwrap();
    assert!(matches!(
        events.as_slice(),
        [ProviderEvent::UsageObserved(UsageObservation {
            usage: Usage {
                reasoning_tokens: Some(0),
                ..
            },
            presence: UsagePresence {
                reasoning: true,
                input: false,
                ..
            }
        })]
    ));
}

#[test]
fn parse_usage_saturates_missing_total_tokens_fallback() {
    let parsed = parse_usage(&json!({
        "usage": {
            "input_tokens": u64::MAX,
            "output_tokens": 1
        }
    }))
    .unwrap();

    assert_eq!(parsed.usage.input, u64::MAX);
    assert_eq!(parsed.usage.output, 1);
    assert_eq!(parsed.usage.total, u64::MAX);
}

#[test]
fn parse_usage_missing_input_tokens_is_partial_not_exact() {
    let parsed = parse_usage(&json!({
        "usage": {
            "output_tokens": 4,
            "total_tokens": 4,
            "output_tokens_details": {"reasoning_tokens": 2}
        }
    }))
    .unwrap();

    assert_eq!(parsed.input_tokens, None);
    assert_eq!(parsed.usage.input, 0);
    assert_eq!(parsed.reasoning_tokens, Some(2));

    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            "data: {\"usage\":{\"output_tokens\":4,",
            "\"output_tokens_details\":{\"reasoning_tokens\":2}}}\n\n"
        ))
        .unwrap();
    assert!(matches!(
        events.as_slice(),
        [ProviderEvent::UsageObserved(UsageObservation {
            usage: Usage {
                input: 0,
                reasoning_tokens: Some(2),
                ..
            },
            ..
        })]
    ));
}

#[test]
fn parse_usage_explicit_zero_input_tokens_is_known() {
    let parsed = parse_usage(&json!({
        "usage": {
            "input_tokens": 0,
            "output_tokens": 4,
            "total_tokens": 4
        }
    }))
    .unwrap();

    assert_eq!(parsed.input_tokens, Some(0));
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk("data: {\"usage\":{\"input_tokens\":0,\"output_tokens\":4}}\n\n")
        .unwrap();
    assert!(matches!(
        events.as_slice(),
        [ProviderEvent::UsageObserved(UsageObservation {
            usage: Usage {
                input: 0,
                output: 4,
                ..
            },
            ..
        })]
    ));
}

#[test]
fn reasoning_summary_events_are_distinct_and_deduplicated() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"type":"response.reasoning_summary_text.delta","delta":"thinking"}"#,
            "\n\n",
            r#"data: {"type":"response.output_item.done","item":{"id":"rs_1","type":"reasoning","summary":[{"type":"summary_text","text":"thinking"}],"encrypted_content":"opaque"}}"#,
            "\n\n",
            r#"data: {"type":"response.completed","response":{"output":[{"id":"rs_1","type":"reasoning","summary":[{"type":"summary_text","text":"thinking"}],"encrypted_content":"opaque"}]}}"#,
            "\n\n"
        ))
        .unwrap();

    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, ProviderEvent::ReasoningSummaryCompleteIdentified(_)))
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::ReasoningSummaryDelta(text) => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>(),
        "thinking"
    );
    assert!(events.iter().any(|event| matches!(
        event,
        ProviderEvent::ReasoningSummaryCompleteIdentified(ReasoningSummary {
            text,
            item_id: Some(item_id),
            ..
        }) if text == "thinking" && item_id == "rs_1"
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        ProviderEvent::ResponseItem(item)
            if item.get("encrypted_content").and_then(Value::as_str) == Some("opaque")
    )));
    assert!(events.contains(&ProviderEvent::Done));
}

#[test]
fn reasoning_summary_done_after_delta_completes_without_duplicate_delta() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"type":"response.reasoning_summary_text.delta","delta":"thinking"}"#,
            "\n\n",
            r#"data: {"type":"response.reasoning_summary_text.done","text":"thinking"}"#,
            "\n\n"
        ))
        .unwrap();

    assert_eq!(
        events,
        vec![
            ProviderEvent::ReasoningSummaryDelta("thinking".to_string()),
            ProviderEvent::ReasoningSummaryCompleteIdentified(ReasoningSummary {
                text: "thinking".to_string(),
                item_id: None,
                turn_id: None,
                provider_summary: true,
            }),
        ]
    );
}

#[test]
fn reasoning_summary_done_item_id_reconciles_output_item_completion() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"type":"response.reasoning_summary_text.done","text":"final","item_id":"rs_1"}"#,
            "\n\n",
            r#"data: {"type":"response.output_item.done","item":{"id":"rs_1","type":"reasoning","summary":[{"type":"summary_text","text":"final"}]}}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(
                event,
                ProviderEvent::ReasoningSummaryCompleteIdentified(ReasoningSummary {
                    item_id: Some(item_id), ..
                }) if item_id == "rs_1"
            ))
            .count(),
        1
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, ProviderEvent::ReasoningSummaryComplete(_)))
    );
}

#[test]
fn reasoning_summary_delta_without_done_completes_at_stream_done() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"type":"response.reasoning_summary_text.delta","delta":"thinking"}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    assert_eq!(
        events,
        vec![
            ProviderEvent::ReasoningSummaryDelta("thinking".to_string()),
            ProviderEvent::ReasoningSummaryCompleteIdentified(ReasoningSummary {
                text: "thinking".to_string(),
                item_id: None,
                turn_id: None,
                provider_summary: true,
            }),
            ProviderEvent::Done,
        ]
    );
}

#[test]
fn multiple_reasoning_summary_deltas_build_one_coherent_summary() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"type":"response.reasoning_summary_text.delta","delta":"think"}"#,
            "\n\n",
            r#"data: {"type":"response.reasoning_summary_text.delta","delta":"ing"}"#,
            "\n\n",
            r#"data: {"type":"response.reasoning_summary_text.done","text":"thinking"}"#,
            "\n\n"
        ))
        .unwrap();

    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::ReasoningSummaryDelta(text) => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>(),
        "thinking"
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, ProviderEvent::ReasoningSummaryCompleteIdentified(_)))
            .count(),
        1
    );
}

#[test]
fn reasoning_item_without_summary_emits_no_visible_summary() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(
            r#"data: {"type":"response.output_item.done","item":{"id":"rs_2","type":"reasoning","encrypted_content":"opaque"}}

"#,
        )
        .unwrap();

    assert!(!events.iter().any(|event| matches!(
        event,
        ProviderEvent::ReasoningSummaryDelta(_)
            | ProviderEvent::ReasoningSummaryComplete(_)
            | ProviderEvent::ReasoningSummaryCompleteIdentified(_)
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        ProviderEvent::ResponseItem(item)
            if item.get("encrypted_content").and_then(Value::as_str) == Some("opaque")
    )));
}

#[test]
fn stream_parser_accepts_response_status_completed_as_terminal() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk("data: {\"response\":{\"status\":\"completed\"}}\n\n")
        .unwrap();
    assert_eq!(events, vec![ProviderEvent::Done]);
    assert_eq!(parser.finish().unwrap(), Vec::<ProviderEvent>::new());
}

#[test]
fn stream_parser_rejects_item_level_done_as_terminal_completion() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    parser
        .push_chunk("data: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"message\",\"status\":\"completed\"}}\n\n")
        .unwrap();
    let error = parser.finish().unwrap_err().to_string();
    assert!(error.contains("missing provider stream completion"));
}

#[test]
fn stream_parser_errors_on_failed_or_incomplete_response_events() {
    for event_type in ["response.failed", "response.incomplete"] {
        let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
        let error = parser
            .push_chunk(&format!("data: {{\"type\":\"{event_type}\"}}\n\n"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("failed or incomplete response"));
    }

    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let error = parser
        .push_chunk("data: {\"response\":{\"status\":\"failed\"}}\n\n")
        .unwrap_err()
        .to_string();
    assert!(error.contains("failed or incomplete response"));
}

#[test]
fn stream_parser_failure_detail_survives_raw_diagnostic_truncation() {
    let payload = format!(
        r#"{{"type":"response.failed","response":{{"metadata":"{}","error":{{"code":"server_error","message":"upstream unavailable"}}}}}}"#,
        "x".repeat(300)
    );
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let error = parser
        .push_chunk(&format!("data: {payload}\n\n"))
        .unwrap_err()
        .to_string();

    assert!(error.contains("code=server_error"), "{error}");
    assert!(
        error.contains(r#"message="upstream unavailable""#),
        "{error}"
    );
}

#[test]
fn stream_parser_reports_incomplete_tool_call_arguments() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    parser
        .push_chunk("data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"call_1\",\"delta\":\"{bad\"}\n\n")
        .unwrap();
    let error = parser.finish().unwrap_err().to_string();
    assert!(error.contains("incomplete tool call arguments"));
}

#[test]
fn stream_parser_marks_chat_tool_argument_delta_unsafe_for_recovery() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let outcome = parser
        .push_chunk_outcome(concat!(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_hidden","function":{"name":"read","arguments":"{\"path\":"}}]}}]}"#,
            "\n\n"
        ))
        .unwrap();

    assert!(outcome.semantic_progress);
    assert!(outcome.unsafe_recovery_progress);
    assert!(outcome.events.is_empty());
}

#[test]
fn chat_completion_streamed_tool_calls_preserve_provider_index_order() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"tool_calls":["#,
            r#"{"index":1,"id":"call_a","function":{"name":"read","arguments":"{\"path\":\"a.txt\"}"}},"#,
            r#"{"index":0,"id":"call_z","function":{"name":"read","arguments":"{\"path\":\"z.txt\"}"}}"#,
            r#"]}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"finish_reason":"tool_calls"}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    let tool_ids = events
        .iter()
        .filter_map(|event| match event {
            ProviderEvent::ToolCall(call) => Some(call.id.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(tool_ids, vec!["call_z", "call_a"]);
    let response_item = events
        .iter()
        .find_map(|event| match event {
            ProviderEvent::ResponseItem(item) if item.get("tool_calls").is_some() => Some(item),
            _ => None,
        })
        .expect("chat tool-call response item");
    let response_ids = response_item["tool_calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|call| call["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(response_ids, vec!["call_z", "call_a"]);
}

#[test]
fn chat_completion_streamed_tool_calls_emit_on_stop_finish_reason() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_stop","function":{"name":"read","arguments":"{\"path\":\"stop.txt\"}"}}]}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"finish_reason":"stop"}]}"#,
            "\n\n"
        ))
        .unwrap();

    assert!(events.iter().any(|event| matches!(
        event,
        ProviderEvent::ResponseItem(item) if item.get("tool_calls").is_some()
    )));
    assert!(events.contains(&ProviderEvent::ToolCall(ToolCall {
        id: "call_stop".to_string(),
        name: "read".to_string(),
        arguments: json!({"path":"stop.txt"}),
    })));
    assert!(events.contains(&ProviderEvent::Done));
    assert_eq!(parser.finish().unwrap(), Vec::<ProviderEvent>::new());
}

#[test]
fn chat_completion_streamed_tool_calls_emit_on_done_without_finish_reason() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_done","function":{"name":"read","arguments":"{\"path\":\"done.txt\"}"}}]}}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    assert!(events.iter().any(|event| matches!(
        event,
        ProviderEvent::ResponseItem(item) if item.get("tool_calls").is_some()
    )));
    assert!(events.contains(&ProviderEvent::ToolCall(ToolCall {
        id: "call_done".to_string(),
        name: "read".to_string(),
        arguments: json!({"path":"done.txt"}),
    })));
    assert!(events.contains(&ProviderEvent::Done));
    assert_eq!(parser.finish().unwrap(), Vec::<ProviderEvent>::new());
}

#[test]
fn chat_completion_streamed_tool_calls_error_on_done_with_malformed_arguments() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let error = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_bad","function":{"name":"read","arguments":"{bad"}}]}}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap_err()
        .to_string();

    assert!(error.contains("malformed non-empty provider tool call arguments"));
}

#[test]
fn chat_completion_streamed_tool_calls_do_not_execute_on_unsafe_finish_reason_then_done() {
    for finish_reason in ["length", "content_filter", "unknown_finish"] {
        let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
        let events = parser
            .push_chunk(&format!(
                "data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{{\"index\":0,\"id\":\"call_truncated\",\"function\":{{\"name\":\"read\",\"arguments\":\"{{\\\"path\\\":\\\"truncated.txt\\\"}}\"}}}}]}}}}]}}\n\ndata: {{\"choices\":[{{\"finish_reason\":\"{finish_reason}\"}}]}}\n\ndata: [DONE]\n\n"
            ))
            .unwrap();

        assert!(
            !events
                .iter()
                .any(|event| matches!(event, ProviderEvent::ToolCall(_))),
            "unsafe finish reason emitted tool call: {finish_reason}"
        );
        assert!(events.contains(&ProviderEvent::Done));
        assert_eq!(parser.finish().unwrap(), Vec::<ProviderEvent>::new());
    }
}

#[test]
fn chat_completion_legacy_function_call_stream_parses_tool_call() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"function_call":{"name":"read","arguments":"{\"path\":"}}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"delta":{"function_call":{"arguments":"\"legacy.txt\"}"}}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"finish_reason":"stop"}]}"#,
            "\n\n"
        ))
        .unwrap();

    assert!(events.contains(&ProviderEvent::ToolCall(ToolCall {
        id: "call_legacy_function_call".to_string(),
        name: "read".to_string(),
        arguments: json!({"path":"legacy.txt"}),
    })));
}

#[test]
fn chat_completion_reasoning_content_emits_reasoning_summary() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"reasoning_content":"think"}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"message":{"reasoning_content":"ing"}}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::ReasoningSummaryDelta(text) => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>(),
        "thinking"
    );
    assert!(events.contains(&ProviderEvent::ReasoningSummaryComplete(
        "thinking".to_string()
    )));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, ProviderEvent::TextDelta(_)))
    );
}

#[test]
fn chat_completion_tool_call_with_vllm_id_prefix_emits_call() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"chatcmpl-tool-b5bc025ebe71fde9","type":"function","function":{"name":"read","arguments":""}}]}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"chatcmpl-tool-b5bc025ebe71fde9","type":"function","function":{"name":null,"arguments":"{\"path\": \"/tmp/test.txt\"}"}}]}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"finish_reason":"tool_calls"}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    let calls = events
        .iter()
        .filter_map(|event| match event {
            ProviderEvent::ToolCall(call) => Some(call),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].id, "chatcmpl-tool-b5bc025ebe71fde9");
    assert_eq!(calls[0].name, "read");
    assert_eq!(calls[0].arguments, json!({"path":"/tmp/test.txt"}));
}

#[test]
fn chat_completion_inline_think_tags_routed_to_reasoning_summary() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"content":"reason"}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"delta":{"content":"ing"}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"delta":{"content":"</thi"}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"delta":{"content":"nk>visible answer"}}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::ReasoningSummaryDelta(text) => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>(),
        "reasoning"
    );
    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::TextDelta(text) => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>(),
        "visible answer"
    );
    assert!(!events.iter().any(|event| match event {
        ProviderEvent::TextDelta(text) => text.contains("<think>") || text.contains("</think>"),
        _ => false,
    }));
}

#[test]
fn chat_completion_long_non_ascii_reasoning_finds_split_close_marker() {
    let mut parser = StreamParser::default();
    let reasoning = "界".repeat(4_096);
    let mut events = Vec::new();
    for character in reasoning.chars() {
        let frame = json!({"choices": [{"delta": {"content": character.to_string()}}]});
        events.extend(parser.push_chunk(&format!("data: {frame}\n\n")).unwrap());
    }
    for delta in ["</thi", "nk>答", "案"] {
        let frame = json!({"choices": [{"delta": {"content": delta}}]});
        events.extend(parser.push_chunk(&format!("data: {frame}\n\n")).unwrap());
    }
    events.extend(parser.push_chunk("data: [DONE]\n\n").unwrap());

    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::ReasoningSummaryDelta(text) => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>(),
        reasoning
    );
    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::TextDelta(text) => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>(),
        "答案"
    );
    assert!(matches!(events.last(), Some(ProviderEvent::Done)));
}

#[test]
fn chat_completion_content_without_think_tags_passes_through_unchanged() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"content":"hello "}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"delta":{"content":"world"}}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::TextDelta(text) => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>(),
        "hello world"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, ProviderEvent::ReasoningSummaryDelta(_)))
    );
}

#[test]
fn gemma_inline_tool_call_parser_defaults_off() {
    let mut parser = StreamParser::default();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"content":"<|tool_call>call:find{query:<|\"|>smoke_test<|\"|>}<tool_call|>"}}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    assert!(events.iter().any(|event| match event {
        ProviderEvent::TextDelta(text) => text.contains("<|tool_call>"),
        _ => false,
    }));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, ProviderEvent::ToolCall(_)))
    );
}

#[test]
fn gemma_inline_tool_call_capability_requires_vllm_gemma_profile() {
    assert!(gemma_inline_tool_calls_enabled(
        "foundry-vllm",
        "nvidia/diffusiongemma-26B-A4B-it-NVFP4"
    ));
    assert!(!gemma_inline_tool_calls_enabled("openai", "gpt-4.1"));
    assert!(!gemma_inline_tool_calls_enabled(
        "foundry-vllm",
        "qwen/qwen3"
    ));
}

#[test]
fn gemma_inline_tool_call_parsed_from_content_delta() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"content":"<|tool_call>call:find{query:<|\"|>smoke_test<|\"|>}<tool_call|>"}}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    let calls = events
        .iter()
        .filter_map(|event| match event {
            ProviderEvent::ToolCall(call) => Some(call),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].name, "find");
    assert_eq!(calls[0].arguments, json!({"query": "smoke_test"}));
    assert!(calls[0].id.starts_with("gemma_inline_"));
    assert!(!events.iter().any(|event| match event {
        ProviderEvent::TextDelta(text) => text.contains("<|tool_call>"),
        _ => false,
    }));
}

#[test]
fn gemma_inline_tool_call_multi_param_parsed() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"content":"<|tool_call>call:bash{command:<|\"|>ls -la<|\"|>,cwd:<|\"|>/tmp<|\"|>}<tool_call|>"}}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    let calls = events
        .iter()
        .filter_map(|event| match event {
            ProviderEvent::ToolCall(call) => Some(call),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].name, "bash");
    assert_eq!(
        calls[0].arguments,
        json!({"command": "ls -la", "cwd": "/tmp"})
    );
}

#[test]
fn gemma_inline_tool_call_split_across_chunks() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"content":"<|tool_call>"}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"delta":{"content":"call:find{query:<|\"|>test<|\"|>"}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"delta":{"content":"}<tool_call|>"}}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    let calls = events
        .iter()
        .filter_map(|event| match event {
            ProviderEvent::ToolCall(call) => Some(call),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].name, "find");
    assert_eq!(calls[0].arguments, json!({"query": "test"}));
}

#[test]
fn normal_text_without_gemma_markers_passes_through() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"content":"Here is my answer: 42"}}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::TextDelta(text) => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>(),
        "Here is my answer: 42"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, ProviderEvent::ToolCall(_)))
    );
}

#[test]
fn gemma_inline_tool_call_with_double_quoted_array_value_parsed() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"content":"<|tool_call>call:read{paths:[<|\"|>\"smoke_test.log\"<|\"|>]}<tool_call|>"}}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    let calls = events
        .iter()
        .filter_map(|event| match event {
            ProviderEvent::ToolCall(call) => Some(call),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].name, "read");
    assert_eq!(calls[0].arguments, json!({"paths": ["smoke_test.log"]}));
}

#[test]
fn structured_tool_call_extra_quoted_values_are_unwrapped() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"chatcmpl-tool-extra-quotes","type":"function","function":{"name":"write","arguments":"{\"path\":\"\\\"smoke_test.log\\\"\",\"content\":\"\\\"status: active\\\"\"}"}}]}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"finish_reason":"tool_calls"}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    let calls = events
        .iter()
        .filter_map(|event| match event {
            ProviderEvent::ToolCall(call) => Some(call),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].name, "write");
    assert_eq!(
        calls[0].arguments,
        json!({"path": "smoke_test.log", "content": "status: active"})
    );
}

#[test]
fn structured_tool_call_ignores_trailing_empty_object_argument_chunk() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"chatcmpl-tool-trailing-empty","type":"function","function":{"name":"grep","arguments":"{\"query\": \"\\\"rust reqwest blocking example\\\"\"}"}}]}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"chatcmpl-tool-trailing-empty","type":"function","function":{"name":null,"arguments":"{}"}}]}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"finish_reason":"tool_calls"}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    let calls = events
        .iter()
        .filter_map(|event| match event {
            ProviderEvent::ToolCall(call) => Some(call),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].name, "grep");
    assert_eq!(
        calls[0].arguments,
        json!({"query": "rust reqwest blocking example"})
    );
}

#[test]
fn normal_text_with_quoted_gemma_marker_does_not_execute_tool() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let text = r#"The model format is <|tool_call>call:find{query:<|\"|>test<|\"|>}<tool_call|>."#;
    let event = format!(
        r#"data: {{"choices":[{{"delta":{{"content":{}}}}}]}}"#,
        json!(text)
    );
    let events = parser
        .push_chunk(&format!("{event}\n\ndata: [DONE]\n\n"))
        .unwrap();

    assert!(events.iter().any(
        |event| matches!(event, ProviderEvent::TextDelta(text) if text.contains("<|tool_call>"))
    ));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, ProviderEvent::ToolCall(_)))
    );
}

#[test]
fn chat_completion_streamed_tool_call_chunks_merge_index_to_call_id() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"path\":\""}}]}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_z","function":{"name":"read","arguments":"a.txt\"}"}}]}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"finish_reason":"tool_calls"}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    let calls = events
        .iter()
        .filter_map(|event| match event {
            ProviderEvent::ToolCall(call) => Some(call),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].id, "call_z");
    assert_eq!(calls[0].name, "read");
    assert_eq!(calls[0].arguments, json!({"path":"a.txt"}));
}

#[test]
fn chat_completion_streamed_tool_calls_tie_break_duplicate_indexes_by_first_seen() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_b","function":{"name":"read","arguments":"{}"}}]}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_a","function":{"name":"read","arguments":"{}"}}]}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"finish_reason":"tool_calls"}]}"#,
            "\n\n",
            "data: [DONE]\n\n"
        ))
        .unwrap();

    let tool_ids = events
        .iter()
        .filter_map(|event| match event {
            ProviderEvent::ToolCall(call) => Some(call.id.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(tool_ids, vec!["call_b", "call_a"]);
}

#[test]
fn stream_parser_rejects_malformed_non_empty_tool_arguments() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let error = parser
        .push_chunk(concat!(
            "data: {\"type\":\"response.output_item.done\",",
            "\"item\":{\"type\":\"function_call\",\"call_id\":\"call_1\",",
            "\"name\":\"read\",\"arguments\":\"{bad\"}}\n\n"
        ))
        .unwrap_err()
        .to_string();
    assert!(error.contains("malformed non-empty provider tool call arguments"));
    assert!(error.contains("{bad"));
}

#[test]
fn stream_parser_keeps_empty_tool_arguments_as_object() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let events = parser
        .push_chunk(concat!(
            "data: {\"type\":\"response.output_item.done\",",
            "\"item\":{\"type\":\"function_call\",\"call_id\":\"call_1\",",
            "\"name\":\"read\",\"arguments\":\"   \"}}\n\n"
        ))
        .unwrap();
    assert_eq!(
        events,
        vec![
            ProviderEvent::ResponseItem(json!({
                "type":"function_call",
                "call_id":"call_1",
                "name":"read",
                "arguments":"   "
            })),
            ProviderEvent::ToolCall(ToolCall {
                id: "call_1".to_string(),
                name: "read".to_string(),
                arguments: json!({}),
            })
        ]
    );
}

#[test]
fn stream_parser_rejects_oversized_incomplete_event_buffer() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let leak_marker = "plain-buffer-leak-marker";
    let chunk = format!(
        "data: {leak_marker}{}",
        "x".repeat(MAX_SSE_EVENT_BUFFER_BYTES)
    );

    let error = parser.push_chunk(&chunk).unwrap_err().to_string();

    assert!(error.contains("maximum buffered size"), "{error}");
    assert!(!error.contains(leak_marker), "{error}");
    assert!(error.len() < 256, "{error}");
}

#[test]
fn stream_parser_rejects_oversized_tool_arguments_delta() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let leak_marker = "plain-tool-argument-leak-marker";
    let first_delta = format!(
        "{leak_marker}{}",
        "x".repeat((MAX_TOOL_ARGUMENT_BYTES / 2) - leak_marker.len())
    );
    let second_delta = "y".repeat((MAX_TOOL_ARGUMENT_BYTES / 2) + 1);
    let first_event = json!({
        "type":"response.function_call_arguments.delta",
        "item_id":"call_1",
        "delta": first_delta,
    });
    let second_event = json!({
        "type":"response.function_call_arguments.delta",
        "item_id":"call_1",
        "delta": second_delta,
    });

    parser
        .push_chunk(&format!("data: {first_event}\n\n"))
        .unwrap();
    let error = parser
        .push_chunk(&format!("data: {second_event}\n\n"))
        .unwrap_err()
        .to_string();

    assert!(error.contains("tool call arguments"), "{error}");
    assert!(error.contains("maximum size"), "{error}");
    assert!(!error.contains(leak_marker), "{error}");
    assert!(error.len() < 256, "{error}");
}

#[test]
fn stream_parser_rejects_oversized_complete_tool_arguments() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let arguments = format!(
        "{{\"payload\":\"{}\"}}",
        "x".repeat(MAX_TOOL_ARGUMENT_BYTES)
    );
    let event = json!({
        "type":"response.output_item.done",
        "item":{
            "type":"function_call",
            "call_id":"call_1",
            "name":"read",
            "arguments": arguments,
        }
    });

    let error = parser
        .push_chunk(&format!("data: {event}\n\n"))
        .unwrap_err()
        .to_string();

    assert!(error.contains("tool call arguments"), "{error}");
    assert!(error.contains("maximum size"), "{error}");
}

#[test]
fn stream_parser_rejects_conflicting_duplicate_call_ids() {
    let mut parser = StreamParser::default().with_gemma_inline_tool_calls_enabled();
    let error = parser
        .push_chunk(concat!(
            "data: {\"type\":\"response.output_item.done\",",
            "\"item\":{\"id\":\"item_1\",\"type\":\"function_call\",",
            "\"call_id\":\"call_1\",\"name\":\"read\",\"arguments\":{}}}\n\n",
            "data: {\"type\":\"response.output_item.done\",",
            "\"item\":{\"id\":\"item_1\",\"type\":\"function_call\",",
            "\"call_id\":\"call_2\",\"name\":\"read\",\"arguments\":{}}}\n\n"
        ))
        .unwrap_err()
        .to_string();
    assert!(error.contains("conflicting duplicate provider tool call id"));
}
#[test]
fn response_identity_model_is_retained_without_raw_event() {
    let mut parser = StreamParser::default();
    parser
        .push_chunk(
            "data: {\"type\":\"response.created\",\"response\":{\"model\":\"gpt-test\"}}\n\n",
        )
        .unwrap();
    assert_eq!(parser.response_model().as_deref(), Some("gpt-test"));
}
