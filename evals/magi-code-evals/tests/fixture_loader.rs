use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::sync::{Mutex, OnceLock};

use magi_code_evals::PromptFixtureLoader;

fn cwd_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

#[test]
fn fixture_loader_caches_by_provider() {
    let temp = tempfile::tempdir().expect("tempdir");
    let counter_path = temp.path().join("count");
    fs::write(&counter_path, "0").expect("counter init");
    let script_path = temp.path().join("magi-code-fake");
    fs::write(
        &script_path,
        format!(
            r#"#!/bin/sh
count=$(cat "{counter}")
count=$((count + 1))
printf "%s" "$count" > "{counter}"
printf '{{"system_prompt":"fake prompt","tools":[{{"name":"read"}}]}}'
"#,
            counter = counter_path.display()
        ),
    )
    .expect("script write");
    #[cfg(unix)]
    fs::set_permissions(&script_path, fs::Permissions::from_mode(0o755)).expect("chmod");

    let mut loader = PromptFixtureLoader::with_magi_code_bin(&script_path);
    let first = loader.load_provider("anthropic").expect("first load");
    let second = loader.load_provider("anthropic").expect("cached load");

    assert_eq!(first, second);
    assert_eq!(loader.cached_provider_count(), 1);
    assert_eq!(fs::read_to_string(counter_path).expect("counter read"), "1");
}

#[test]
fn fixture_loader_works_against_real_magi_code_binary_from_non_repo_cwd() {
    let _guard = cwd_lock().lock().expect("cwd lock");
    let original_cwd = std::env::current_dir().expect("current cwd");
    let temp = tempfile::tempdir().expect("tempdir");
    std::env::set_current_dir(temp.path()).expect("change cwd");

    let mut loader = PromptFixtureLoader::new().expect("loader");
    let fixture = loader
        .load_provider("anthropic")
        .expect("real prompt fixture");

    std::env::set_current_dir(original_cwd).expect("restore cwd");

    assert!(!fixture.system_prompt.trim().is_empty());
    assert!(
        fixture
            .tool_schemas
            .as_array()
            .is_some_and(|tools| !tools.is_empty())
    );
}
