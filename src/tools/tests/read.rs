use super::*;
use crate::skills::{SkillDiscovery, load_skill_descriptor};
use std::collections::BTreeMap;

#[test]
fn read_supports_line_selectors_and_rejects_escape() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "one\ntwo\nthree\nfour\n").unwrap();
    let result = runtime.dispatch("read", json!({"paths":["a.txt:2-3"]}));
    assert!(result.success);
    assert!(
        result.content.contains("--- FILE: a.txt:2-3 ---\n["),
        "{}",
        result.content
    );
    assert!(
        result.content.contains("\n2:two\n3:three"),
        "{}",
        result.content
    );
    assert_eq!(result.metadata["truncated"], true);

    let escaped = runtime.dispatch("read", json!({"paths":["../nope"]}));
    assert!(!escaped.success);
}

#[test]
fn read_without_selector_defaults_to_400_lines() {
    let (temp, runtime) = runtime();
    let content = (1..=FILE_READ_DEFAULT_LINES + 1)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    fs::write(temp.path().join("long.txt"), content).unwrap();

    let result = runtime.dispatch("read", json!({"path":"long.txt"}));

    assert!(result.success, "{}", result.content);
    assert!(result.metadata["total_lines"].is_null());
    assert!(
        result.content.contains("400:line 400"),
        "{}",
        result.content
    );
    assert!(
        !result.content.contains("401:line 401"),
        "{}",
        result.content
    );
    assert_eq!(result.metadata["truncated"], true);
}

#[test]
fn read_selector_suffix_variants_apply_to_files() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("lines.txt"), "one\ntwo\nthree\nfour\n").unwrap();

    for (target, expected) in [
        ("lines.txt:2", "\n2:two"),
        ("lines.txt:2-3", "\n2:two\n3:three"),
        ("lines.txt:-2", "\n1:one\n2:two"),
        ("lines.txt:3+", "\n3:three\n4:four"),
        ("lines.txt:3+1", "\n3:three"),
    ] {
        let result = runtime.dispatch("read", json!({"path": target}));
        assert!(result.success, "{}", result.content);
        assert!(
            result.content.starts_with("["),
            "{target}: {}",
            result.content
        );
        assert!(
            result.content.contains(expected),
            "{target}: {}",
            result.content
        );
    }
    let raw = runtime.dispatch("read", json!({"path": "lines.txt:raw:2-3"}));
    assert!(raw.success, "{}", raw.content);
    assert_eq!(raw.content, "two\nthree");
}

#[test]
fn read_existing_colon_filename_wins_over_selector() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("name:2"), "whole\nfile\n").unwrap();

    let result = runtime.dispatch("read", json!({"path":"name:2"}));

    assert!(result.success, "{}", result.content);
    assert!(result.content.starts_with("["), "{}", result.content);
    assert!(
        result.content.contains("\n1:whole\n2:file"),
        "{}",
        result.content
    );
}

#[test]
fn read_stops_after_requested_selector_and_reports_total_lines() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("mixed.txt"), "one\ntwo\nthree\n").unwrap();

    let result = runtime.dispatch("read", json!({"path":"mixed.txt:1-2"}));

    assert!(result.success, "{}", result.content);
    assert!(result.content.starts_with("["), "{}", result.content);
    assert!(
        result.content.contains("\n1:one\n2:two"),
        "{}",
        result.content
    );
    assert!(!result.content.contains("three"));
    assert_eq!(result.metadata["truncated"], true);
    assert_eq!(result.metadata["total_lines"], 3);
}

#[test]
fn read_reports_exact_total_lines_when_slice_reaches_eof() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("short.txt"), "one\ntwo\n").unwrap();

    let result = runtime.dispatch("read", json!({"path":"short.txt:1-10"}));

    assert!(result.success, "{}", result.content);
    assert_eq!(result.metadata["truncated"], false);
    assert_eq!(result.metadata["total_lines"], 2);
}

#[test]
fn read_supports_multiple_paths_in_order_and_independent_selectors() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "a1\na2\na3\n").unwrap();
    fs::write(temp.path().join("b.txt"), "b1\nb2\nb3\n").unwrap();

    let result = runtime.dispatch("read", json!({"paths":["a.txt:2", "b.txt:3"]}));

    assert!(result.success, "{}", result.content);
    assert!(
        result.content.contains("--- FILE: a.txt:2 ---\n["),
        "{}",
        result.content
    );
    assert!(result.content.contains("\n2:a2"), "{}", result.content);
    assert!(
        result.content.contains("--- FILE: b.txt:3 ---\n["),
        "{}",
        result.content
    );
    assert!(result.content.contains("\n3:b3"), "{}", result.content);
    assert!(result.content.find("a.txt").unwrap() < result.content.find("b.txt").unwrap());
    assert_eq!(result.metadata["files"], 2);
    assert_eq!(result.metadata["succeeded"], 2);
    assert_eq!(result.metadata["failed"], 0);
    assert!(result.metadata.get("offset").is_none());
    assert!(result.metadata.get("limit").is_none());
}

#[test]
fn read_multi_file_preserves_successes_and_reports_file_errors() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("ok.txt"), "ok").unwrap();

    let result = runtime.dispatch("read", json!({"paths":["ok.txt", "missing.txt"]}));

    assert!(
        result.success,
        "partial read should succeed: {}",
        result.content
    );
    assert!(
        result.content.contains("--- FILE: ok.txt ---\n["),
        "{}",
        result.content
    );
    assert!(result.content.contains("\n1:ok"), "{}", result.content);
    assert!(result.content.contains("--- FILE: missing.txt ---\nERROR:"));
    assert_eq!(result.metadata["succeeded"], 1);
    assert_eq!(result.metadata["failed"], 1);
}

#[test]
fn read_multi_file_uses_existing_absolute_path_policy_per_file() {
    let (temp, _runtime) = runtime();
    let outside = TempDir::new().unwrap();
    let outside_file = outside.path().join("outside.txt");
    fs::write(&outside_file, "outside").unwrap();

    let restricted = ToolRuntime::new_with_settings(
        temp.path(),
        ToolSettings {
            read: ReadToolSettings {
                absolute_paths: false,
            },
            ..ToolSettings::default()
        },
    )
    .unwrap();
    let result = restricted.dispatch("read", json!({"paths":[outside_file]}));

    assert!(!result.success);
    assert!(result.content.contains("ERROR:"), "{}", result.content);
    assert!(result.content.contains("escapes cwd"), "{}", result.content);
}

#[test]
fn read_multi_file_reports_oversized_file_without_hiding_other_files() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("ok.txt"), "ok").unwrap();
    fs::write(
        temp.path().join("big.txt"),
        vec![b'a'; FILE_READ_MAX_BYTES as usize + 1],
    )
    .unwrap();

    let result = runtime.dispatch("read", json!({"paths":["ok.txt", "big.txt"]}));

    assert!(result.success, "{}", result.content);
    assert!(
        result.content.contains("--- FILE: ok.txt ---\n["),
        "{}",
        result.content
    );
    assert!(result.content.contains("\n1:ok"), "{}", result.content);
    assert!(result.content.contains("--- FILE: big.txt ---\nERROR:"));
    assert!(result.content.contains("read limit"));
}

#[test]
fn read_multi_file_fails_only_when_all_resources_fail() {
    let (_temp, runtime) = runtime();

    let result = runtime.dispatch("read", json!({"paths":["missing-a.txt", "missing-b.txt"]}));

    assert!(!result.success);
    assert_eq!(result.metadata["succeeded"], 0);
    assert_eq!(result.metadata["failed"], 2);
    assert_eq!(result.metadata["results"].as_array().map(Vec::len), Some(2));
    assert!(
        result
            .content
            .contains("--- FILE: missing-a.txt ---\nERROR:")
    );
    assert!(
        result
            .content
            .contains("--- FILE: missing-b.txt ---\nERROR:")
    );
}

#[test]
fn read_multi_file_aggregate_truncation_preserves_prior_success() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("large.txt"), "line\n".repeat(209_700)).unwrap();
    fs::write(temp.path().join("later.txt"), "later\n").unwrap();

    let result = runtime.dispatch("read", json!({"paths":["large.txt:raw", "later.txt"]}));

    assert!(result.success, "{}", result.content);
    assert_eq!(result.metadata["succeeded"], 1);
    assert_eq!(result.metadata["failed"], 0);
    assert_eq!(result.metadata["omitted"], 1);
    assert_eq!(result.metadata["aggregate_truncated"], true);
    assert_eq!(result.metadata["truncated"], true);
    assert_eq!(result.metadata["results"].as_array().map(Vec::len), Some(2));
    assert_eq!(result.metadata["results"][0]["success"], true);
    assert_eq!(result.metadata["results"][0]["truncated"], true);
    assert_eq!(result.metadata["results"][1]["success"], false);
    assert_eq!(result.metadata["results"][1]["omitted"], true);
    assert!(!result.content.contains("later\n"), "{}", result.content);
    assert!(
        result
            .content
            .contains("--- READ TRUNCATED ---\nERROR: aggregate read output limit"),
        "{}",
        result.content
    );
    assert!(result.content.ends_with("remaining resources were omitted"));
    assert!(result.content.len() <= FILE_READ_MAX_BYTES as usize);
}

#[test]
fn read_multi_file_aggregate_output_includes_headers_in_byte_cap() {
    let (temp, runtime) = runtime();
    fs::write(
        temp.path().join("big.txt"),
        "x\n".repeat(FILE_READ_MAX_BYTES as usize / 2),
    )
    .unwrap();
    fs::write(temp.path().join("small.txt"), "small").unwrap();

    let result = runtime.dispatch("read", json!({"paths":["big.txt", "small.txt"]}));

    assert!(result.success, "{}", result.content);
    assert!(result.content.len() <= FILE_READ_MAX_BYTES as usize);
    assert!(result.content.contains("--- FILE: big.txt ---\n["));
    assert!(result.content.contains("--- FILE: small.txt ---\n["));
    assert_eq!(result.metadata["truncated"], true);
    assert_eq!(result.metadata["aggregate_truncated"], false);
}

#[test]
fn read_allows_absolute_paths_by_default_and_can_disable_them() {
    let (temp, runtime) = runtime();
    let outside = TempDir::new().unwrap();
    let outside_file = outside.path().join("outside.txt");
    fs::write(&outside_file, "outside").unwrap();

    let allowed = runtime.dispatch("read", json!({"paths": [outside_file]}));
    assert!(allowed.success, "{}", allowed.content);
    assert!(allowed.content.contains("--- FILE:"));
    assert!(allowed.content.contains("outside"));

    let restricted = ToolRuntime::new_with_settings(
        temp.path(),
        ToolSettings {
            read: ReadToolSettings {
                absolute_paths: false,
            },
            ..ToolSettings::default()
        },
    )
    .unwrap();
    let blocked = restricted.dispatch(
        "read",
        json!({"paths": [outside.path().join("outside.txt")]}),
    );
    assert!(!blocked.success);
    assert!(
        blocked.content.contains("escapes cwd"),
        "{}",
        blocked.content
    );
}

#[test]
fn read_rejects_oversized_files() {
    let (temp, runtime) = runtime();
    fs::write(
        temp.path().join("big.txt"),
        vec![b'a'; FILE_READ_MAX_BYTES as usize + 1],
    )
    .unwrap();
    let result = runtime.dispatch("read", json!({"path":"big.txt"}));
    assert!(!result.success);
    assert!(result.content.contains("read limit"), "{}", result.content);
}

fn runtime_with_skill(temp: &TempDir, name: &str, content: &str) -> ToolRuntime {
    let skill_dir = temp.path().join("skills").join(name);
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(skill_dir.join("SKILL.md"), content).unwrap();
    let skill = load_skill_descriptor(&skill_dir.join("SKILL.md")).unwrap();
    let mut skills = BTreeMap::new();
    skills.insert(name.to_string(), skill);
    ToolRuntime::new(temp.path())
        .unwrap()
        .with_skills(&SkillDiscovery {
            skills,
            diagnostics: Vec::new(),
        })
}

#[test]
fn read_skill_scheme_always_loads_skill_markdown_in_full() {
    let temp = TempDir::new().unwrap();
    let runtime = runtime_with_skill(&temp, "demo", "one\ntwo\nthree\n");

    let result = runtime.dispatch("read", json!({"path":"skill://demo"}));

    assert!(result.success, "{}", result.content);
    assert_eq!(result.content, "one\ntwo\nthree\n");
    assert_eq!(result.metadata["kind"], "skill");
    assert_eq!(result.metadata["skill"], "demo");
    assert_eq!(result.metadata["reference"], serde_json::Value::Null);
}

#[test]
fn read_skill_scheme_always_loads_reference_in_full() {
    let temp = TempDir::new().unwrap();
    let runtime = runtime_with_skill(&temp, "demo", "# Skill\n");
    let reference = temp.path().join("skills/demo/refs/example.md");
    fs::create_dir_all(reference.parent().unwrap()).unwrap();
    fs::write(&reference, "alpha\nbeta\ngamma\n").unwrap();

    let result = runtime.dispatch("read", json!({"path":"skill://demo/refs/example.md"}));

    assert!(result.success, "{}", result.content);
    assert_eq!(result.content, "alpha\nbeta\ngamma\n");
    assert_eq!(result.metadata["kind"], "reference");
    assert_eq!(result.metadata["skill"], "demo");
    assert_eq!(result.metadata["reference"], "refs/example.md");
    assert_eq!(result.metadata["bytes"], "alpha\nbeta\ngamma\n".len());
}

#[test]
fn read_skill_scheme_rejects_line_selectors() {
    let temp = TempDir::new().unwrap();
    let runtime = runtime_with_skill(&temp, "demo", "one\ntwo\nthree\n");
    let reference = temp.path().join("skills/demo/reference.md");
    fs::write(reference, "alpha\nbeta\ngamma\n").unwrap();

    for path in ["skill://demo:2", "skill://demo/reference.md:2-3"] {
        let result = runtime.dispatch("read", json!({"path": path}));
        assert!(!result.success, "accepted {path}");
        assert!(
            result.content.contains("do not support line selectors"),
            "{path}: {}",
            result.content
        );
    }
}

#[test]
fn read_skill_scheme_rejects_disabled_unknown_and_bad_references() {
    let temp = TempDir::new().unwrap();
    let runtime = runtime_with_skill(&temp, "enabled", "# Skill\n");
    fs::create_dir_all(temp.path().join("skills/enabled/dir")).unwrap();

    for (path, expected) in [
        ("skill://disabled", "unknown skill 'disabled'"),
        ("skill://enabled/missing.md", "was not found"),
        ("skill://enabled/../other.md", "must not contain '..'"),
        ("skill://enabled//absolute.md", "must be relative"),
        ("skill://enabled/dir", "not a directory"),
    ] {
        let result = runtime.dispatch("read", json!({"path": path}));
        assert!(!result.success, "accepted {path}");
        assert!(
            result.content.contains(expected),
            "expected {expected:?} for {path:?}, got {}",
            result.content
        );
    }
}

#[test]
fn read_skill_scheme_rejects_oversized_and_non_utf8_references() {
    let temp = TempDir::new().unwrap();
    let runtime = runtime_with_skill(&temp, "demo", "# Skill\n");
    let skill_dir = temp.path().join("skills/demo");
    fs::write(
        skill_dir.join("big.txt"),
        vec![b'x'; FILE_READ_MAX_BYTES as usize + 1],
    )
    .unwrap();
    fs::write(skill_dir.join("bad.bin"), [0xff]).unwrap();

    let oversized = runtime.dispatch("read", json!({"path":"skill://demo/big.txt"}));
    assert!(!oversized.success);
    assert!(oversized.content.contains("skill read limit"));

    let non_utf8 = runtime.dispatch("read", json!({"path":"skill://demo/bad.bin"}));
    assert!(!non_utf8.success);
    assert!(non_utf8.content.contains("UTF-8"));
}

#[cfg(unix)]
#[test]
fn read_skill_scheme_rejects_symlink_reference_escape() {
    use std::os::unix::fs::symlink;

    let temp = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    fs::write(outside.path().join("secret.md"), "secret").unwrap();
    let runtime = runtime_with_skill(&temp, "demo", "# Skill\n");
    symlink(
        outside.path().join("secret.md"),
        temp.path().join("skills/demo/link.md"),
    )
    .unwrap();

    let result = runtime.dispatch("read", json!({"path":"skill://demo/link.md"}));

    assert!(!result.success);
    assert!(
        result
            .content
            .contains("escapes the selected skill directory"),
        "{}",
        result.content
    );
}

#[test]
fn read_rejects_removed_resource_schemes_and_preserves_local_success() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("local.txt"), "local content\n").unwrap();
    let result = runtime.dispatch(
        "read",
        json!({"paths": ["session://safe_ID-123:2", "issue://239", "pr://7:raw", "local.txt"]}),
    );

    assert!(result.success, "{}", result.content);
    assert_eq!(result.metadata["succeeded"], 1);
    assert_eq!(result.metadata["failed"], 3);
    for entry in &result.metadata["results"].as_array().unwrap()[..3] {
        assert_eq!(entry["success"], false);
        assert!(
            entry["error"]
                .as_str()
                .unwrap()
                .contains("only local files and skill://")
        );
    }
    assert!(
        result.content.contains("1:local content"),
        "{}",
        result.content
    );
}

#[test]
fn read_rejects_legacy_offset_and_limit_parameters() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("local.txt"), "one\ntwo\n").unwrap();
    for target in [
        json!({"paths": ["local.txt"]}),
        json!({"path": "local.txt:2"}),
    ] {
        for field in ["offset", "limit"] {
            let mut args = target.clone();
            args[field] = json!(1);
            let result = runtime.dispatch("read", args);
            assert!(!result.success, "{}", result.content);
            assert!(
                result.content.contains(&format!("unknown field `{field}`")),
                "{}",
                result.content
            );
        }
    }
}

#[test]
fn read_rejects_http_urls_and_recommends_web_open() {
    let (_temp, runtime) = runtime();
    for url in [
        "http://127.0.0.1/",
        "https://example.com/page",
        "http://127.0.0.1:8080",
        "https://example.com/page:raw:1-2",
    ] {
        let result = runtime.dispatch("read", json!({"paths":[url]}));
        assert!(!result.success);
        assert!(
            result.content.contains("use web open"),
            "{}",
            result.content
        );
    }
}
