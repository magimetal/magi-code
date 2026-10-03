use super::*;
use serde_json::json;
use std::time::{Duration, Instant};

fn execute(source: &str, limits: &CodeModeLimits, calls: &mut usize) -> anyhow::Result<Value> {
    QuickJsEngine.execute(source, limits, &AgentCancellation::default(), &mut |_| {
        *calls += 1;
        Ok(json!({"success":true,"content":{"text":"mechanical data"}}))
    })
}

#[test]
fn sandbox_supports_mechanical_batches_without_ambient_authority() {
    let mut calls = 0;
    let value = execute(r#"
        const results = [];
        for (let i = 0; i < 3; i++) results.push(tools.call('read', {paths:['example']}));
        return {count:results.length, text:results[0].content.text,
            ambient:[typeof process,typeof require,typeof fetch,typeof std,typeof os,typeof __bridge]};
    "#, &CodeModeLimits::default(), &mut calls).unwrap();
    assert_eq!(calls, 3);
    assert_eq!(value["count"], 3);
    assert_eq!(value["ambient"], json!(vec!["undefined"; 6]));
}

#[test]
fn sandbox_rejects_invalid_unicode_names_without_host_dispatch() {
    let mut calls = 0;
    assert!(
        execute(
            r#"try { tools.describe('\ud800'); } catch (_) {} tools.call('write', {});"#,
            &CodeModeLimits::default(),
            &mut calls
        )
        .is_err()
    );
    assert_eq!(calls, 0);
}

#[test]
fn sandbox_limits_cannot_be_caught_to_allow_more_dispatch() {
    for (source, limits) in [
        (
            "tools.call('write', {});",
            CodeModeLimits {
                max_source_bytes: 1,
                ..Default::default()
            },
        ),
        (
            "while(true) {}",
            CodeModeLimits {
                max_runtime_ms: 25,
                ..Default::default()
            },
        ),
        (
            "try { const x = []; while(true) x.push('x'.repeat(10000)); } catch(_) {} tools.call('write', {}); return 'ok';",
            CodeModeLimits {
                max_memory_bytes: 1024 * 1024,
                ..Default::default()
            },
        ),
        (
            "try { tools.list(); } catch(_) {} tools.call('write', {});",
            CodeModeLimits {
                max_inner_result_bytes: 1,
                ..Default::default()
            },
        ),
        (
            "try { tools.list(); } catch(_) {} tools.call('write', {});",
            CodeModeLimits {
                max_total_result_bytes: 1,
                ..Default::default()
            },
        ),
        (
            "return 'x'.repeat(1000);",
            CodeModeLimits {
                max_return_bytes: 1,
                ..Default::default()
            },
        ),
        (
            "return {toJSON(){while(true){}}};",
            CodeModeLimits {
                max_runtime_ms: 25,
                ..Default::default()
            },
        ),
        (
            "try { tools.call('write', {items:Array(10000).fill(0)}); } catch (_) {} tools.call('write', {});",
            CodeModeLimits {
                max_memory_bytes: 1024 * 1024,
                ..Default::default()
            },
        ),
        (
            "return Array(10000).fill(0);",
            CodeModeLimits {
                max_memory_bytes: 1024 * 1024,
                ..Default::default()
            },
        ),
    ] {
        let start = Instant::now();
        let mut calls = 0;
        let error = execute(source, &limits, &mut calls).unwrap_err();
        assert!(
            error.downcast_ref::<ResourceLimitExceeded>().is_some(),
            "{source}: {error:#}"
        );
        assert!(start.elapsed() < Duration::from_secs(3), "{source}");
        assert!(calls <= 1, "{source}: {calls}");
    }
}

#[test]
fn sandbox_cancellation_interrupts_computation() {
    let (token, handle) = AgentCancellation::default().child_token();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            std::thread::sleep(Duration::from_millis(25));
            handle.cancel();
        });
        let start = Instant::now();
        assert!(
            QuickJsEngine
                .execute(
                    "for(;;){}",
                    &CodeModeLimits::default(),
                    &token,
                    &mut |_| unreachable!()
                )
                .is_err()
        );
        assert!(start.elapsed() < Duration::from_secs(3));
    });
}

#[test]
fn sandbox_accounts_for_native_sdk_results_before_javascript_conversion() {
    let mut calls = 0;
    let result = QuickJsEngine.execute(
        "try { tools.call('large_result', {}); } catch (_) {} tools.call('write', {});",
        &CodeModeLimits {
            max_memory_bytes: 1024 * 1024,
            ..Default::default()
        },
        &AgentCancellation::default(),
        &mut |_| {
            calls += 1;
            Ok(serde_json::json!({"items": vec![0; 10_000]}))
        },
    );
    assert!(format!("{:#}", result.unwrap_err()).contains("memory limit exceeded"));
    assert_eq!(calls, 1, "Memory exhaustion must block subsequent effects");
}

#[test]
fn sandbox_reports_bounded_redacted_script_errors_without_running_error_getters() {
    for (source, expected) in [
        ("const broken = ;", "unexpected token"),
        ("const ok = 1;\nconst broken = ;", "(line 2, column"),
        (
            "const ok = 1;\nthrow new Error('late');",
            "late (line 2, column",
        ),
        (
            "throw new Error('missing expected file');",
            "missing expected file",
        ),
        ("throw 'missing data';", "missing data"),
        (
            "return Promise.resolve(1);",
            "requires synchronous JavaScript",
        ),
        (
            "throw new Error('token=sentinelCodeModeSecret123');",
            "<redacted>",
        ),
        ("throw new Error('é'.repeat(10000));", "é"),
        (
            r#"throw new Error('\ud800');"#,
            "Exception generated by QuickJS",
        ),
        (
            "const e = new Error(); Object.defineProperty(e, 'message', {get(){tools.call('write', {}); return 'unsafe';}}); throw e;",
            "Exception generated by QuickJS",
        ),
        (
            "const e = new Error(); Object.defineProperty(e, 'message', {get(){return 'unsafe';}}); Object.defineProperty(Object.prototype, 'value', {get(){tools.call('write', {}); return 'unsafe';}}); throw e;",
            "Exception generated by QuickJS",
        ),
    ] {
        let mut calls = 0;
        let error = execute(source, &CodeModeLimits::default(), &mut calls)
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{source}: {error}");
        assert!(!error.contains("sentinelCodeModeSecret123"));
        assert!(error.chars().count() < 2200);
        assert_eq!(calls, 0, "Error reporting must not execute tool calls");
    }
}
