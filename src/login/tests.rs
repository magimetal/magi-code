use super::*;
use tempfile::TempDir;

#[test]
fn custom_provider_reconfiguration_preserves_advanced_fields() {
    let temp = TempDir::new().unwrap();
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("repo"));
    configure_custom_provider(&paths, "local", "Initial", "http://one.test/v1", "KEY", "").unwrap();
    let mut settings = config::read_settings(&paths).unwrap();
    let provider = settings.custom_providers.get_mut("local").unwrap();
    provider.models_dev_provider = Some("models-dev".to_string());
    provider.use_responses_endpoint = false;
    provider.reasoning_protocol = config::CustomReasoningProtocol::AnthropicLike;
    provider.extra_models = vec!["extra-model".to_string()];
    config::write_settings(&paths, &settings).unwrap();

    configure_custom_provider(
        &paths,
        "local",
        "Updated",
        "http://two.test/v1",
        "NEW_KEY",
        " openai ",
    )
    .unwrap();
    let reloaded = config::read_settings(&paths).unwrap();
    let provider = reloaded.custom_providers.get("local").unwrap();
    assert_eq!(provider.label, "Updated");
    assert_eq!(provider.base_url, "http://two.test/v1");
    assert_eq!(provider.api_key_env_var.as_deref(), Some("NEW_KEY"));
    assert_eq!(provider.models_dev_provider.as_deref(), Some("openai"));
    assert!(!provider.use_responses_endpoint);
    assert_eq!(
        provider.reasoning_protocol,
        config::CustomReasoningProtocol::AnthropicLike
    );
    assert_eq!(provider.extra_models, ["extra-model"]);
    let raw = std::fs::read_to_string(&paths.settings_file).unwrap();
    assert!(raw.contains("anthropic-like"));
    configure_custom_provider(
        &paths,
        "local",
        "Updated",
        "http://two.test/v1",
        "NEW_KEY",
        "  ",
    )
    .unwrap();
    assert!(
        config::read_settings(&paths).unwrap().custom_providers["local"]
            .models_dev_provider
            .is_none()
    );
}

#[test]
fn custom_provider_reconfiguration_does_not_copy_project_overrides() {
    let temp = TempDir::new().unwrap();
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("repo"));
    configure_custom_provider(&paths, "local", "Initial", "http://one.test/v1", "KEY", "").unwrap();
    std::fs::create_dir_all(paths.project_settings_file.parent().unwrap()).unwrap();
    std::fs::write(
        &paths.project_settings_file,
        r#"{"custom_providers":{"local":{"label":"Project","base_url":"http://project.test/v1","reasoning_protocol":"anthropic-like","use_responses_endpoint":false,"extra_models":["project-model"]}}}"#,
    )
    .unwrap();
    configure_custom_provider(&paths, "local", "Updated", "http://two.test/v1", "KEY", "").unwrap();
    let provider = serde_json::from_str::<config::Settings>(
        &std::fs::read_to_string(&paths.settings_file).unwrap(),
    )
    .unwrap()
    .custom_providers
    .remove("local")
    .unwrap();
    assert_eq!(
        provider.reasoning_protocol,
        config::CustomReasoningProtocol::GptLike
    );
    assert!(provider.use_responses_endpoint);
    assert!(provider.extra_models.is_empty());
}

#[test]
fn provider_list_includes_custom_provider() {
    let list = providers();
    assert_eq!(list.len(), 5);
    assert_eq!(list[0].id, OPENAI_CODEX_PROVIDER);
    assert_eq!(list[0].label, "OpenAI Codex");
    assert_eq!(list[1].id, ANTHROPIC_PROVIDER);
    assert_eq!(list[1].label, "Anthropic");
    assert_eq!(list[2].id, CLAUDE_SUBSCRIPTION_PROVIDER);
    assert_eq!(list[2].label, "Claude Subscription");
    assert_eq!(list[3].id, OPENAI_PRESET_LOGIN_ID);
    assert_eq!(list[3].label, "OpenAI");
    assert_eq!(list[4].id, CUSTOM_PROVIDER_LOGIN_ID);
    assert_eq!(list[4].label, "Custom Provider");
}

#[test]
fn login_provider_status_label_preserves_provider_specific_vocabulary() {
    let env = crate::test_support::env::env_lock();
    let _saved_key = env.save("ANTHROPIC_API_KEY");
    env.remove_var("ANTHROPIC_API_KEY");
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));

    assert_eq!(
        login_provider_status_label(&paths, ANTHROPIC_PROVIDER).unwrap(),
        "needs API key"
    );
    assert_eq!(
        login_provider_status_label(&paths, OPENAI_CODEX_PROVIDER).unwrap(),
        "missing"
    );
    assert_eq!(
        login_provider_status_label(&paths, CUSTOM_PROVIDER_LOGIN_ID).unwrap(),
        "configure with prompts"
    );
}
#[test]
fn callback_stream_read_timeout_is_bounded() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let client = TcpStream::connect(addr).unwrap();
    let (mut server, _) = listener.accept().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();

    let handle = std::thread::spawn(move || {
        let result = handle_callback_stream(
            &mut server,
            "expected",
            Instant::now() + Duration::from_secs(1),
            &AtomicBool::new(false),
        );
        tx.send(result.map(|code| code.is_empty())).unwrap();
    });

    let timed_out = match rx.recv_timeout(Duration::from_millis(250)) {
        Ok(result) => {
            let error = result.unwrap_err().to_string();
            assert!(!error.contains("expected"), "{error}");
            false
        }
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => true,
        Err(error) => panic!("callback timeout test channel failed: {error}"),
    };

    drop(client);
    handle.join().unwrap();
    assert!(
        !timed_out,
        "silent OAuth callback client blocked beyond bounded read timeout"
    );
}

#[test]
fn manual_fallback_disconnect_returns_promptly_when_loopback_unavailable() {
    let _held_callback_port = TcpListener::bind(CALLBACK_ADDR).unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    drop(tx);
    let cancel = AtomicBool::new(false);

    let started = Instant::now();
    let error = capture_loopback_or_manual_code(
        "expected-state",
        Duration::from_secs(30),
        &cancel,
        Some(&rx),
    )
    .unwrap_err()
    .to_string();

    assert!(started.elapsed() < Duration::from_millis(200), "{error}");
    assert!(
        error.contains("manual OAuth fallback input closed"),
        "{error}"
    );
    assert!(!error.contains("expected-state"), "{error}");
}

#[test]
fn authorization_url_contains_codex_oauth_parameters() {
    let attempt = OAuthAttempt {
        verifier: "verifier".into(),
        state: "state value".into(),
        challenge: "challenge".into(),
    };
    let url = attempt.authorization_url();
    assert!(url.starts_with(AUTHORIZE_URL));
    assert!(url.contains("client_id=app_EMoamEEZ73f0CkXaXp7hrann"));
    assert!(url.contains("redirect_uri=http%3A%2F%2Flocalhost%3A1455%2Fauth%2Fcallback"));
    assert!(url.contains("scope=openid%20profile%20email%20offline_access"));
    assert!(url.contains("code_challenge=challenge"));
    assert!(url.contains("code_challenge_method=S256"));
    assert!(url.contains("state=state%20value"));
    assert!(url.contains("id_token_add_organizations=true"));
    assert!(url.contains("codex_cli_simplified_flow=true"));
    assert!(url.contains("originator=pi"));
}

#[test]
fn callback_parser_validates_state_and_redacts_failures() {
    let code_key = "code";
    assert_eq!(
        parse_callback_request_line(
            &format!("GET /auth/callback?{code_key}=placeholder&state=s HTTP/1.1"),
            "s",
        )
        .unwrap(),
        "placeholder"
    );
    assert_eq!(
        parse_callback_request_line(
            "GET /auth/callback?code=hello+world%21&state=s HTTP/1.1",
            "s"
        )
        .unwrap(),
        "hello world!"
    );
    let err = parse_callback_request_line(
        &format!("GET /auth/callback?{code_key}=placeholder&state=wrong HTTP/1.1"),
        "s",
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("state did not match"));
    assert!(!err.contains("placeholder"));
}

#[test]
fn callback_parser_rejects_malformed_percent_encoding() {
    for target in [
        "GET /auth/callback?code=abc%&state=s HTTP/1.1",
        "GET /auth/callback?code=abc%G0&state=s HTTP/1.1",
        "GET /auth/callback?code=abc%é&state=s HTTP/1.1",
    ] {
        let error = parse_callback_request_line(target, "s")
            .unwrap_err()
            .to_string();
        assert!(error.contains("malformed percent"), "{error}");
        assert!(!error.contains("abc"), "{error}");
    }
}

#[test]
fn callback_parser_rejects_invalid_utf8_query_values() {
    let error = parse_callback_request_line("GET /auth/callback?code=%FF&state=s HTTP/1.1", "s")
        .unwrap_err()
        .to_string();

    assert!(error.contains("invalid UTF-8"), "{error}");
    assert!(!error.contains("%FF"), "{error}");
}

#[test]
fn manual_fallback_parses_redirect_url_and_validates_state() {
    assert_eq!(
        parse_manual_fallback_input(
            "http://localhost:1455/auth/callback?code=manual-code&state=expected",
            "expected",
        )
        .unwrap(),
        "manual-code"
    );
    assert_eq!(
        parse_manual_fallback_input(
            "http://127.0.0.1:1455/auth/callback?code=manual-code&state=expected",
            "expected",
        )
        .unwrap(),
        "manual-code"
    );
    let err = parse_manual_fallback_input(
        "http://127.0.0.1:1455/auth/callback?code=manual-code&state=wrong",
        "expected",
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("state did not match"));
    assert!(!err.contains("manual-code"));
    assert_eq!(
        parse_manual_fallback_input("raw-code", "expected").unwrap(),
        "raw-code"
    );
}

#[test]
fn provider_status_expired_without_refresh_needs_relogin() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let mut auth = config::Auth::default();
    auth.providers.insert(
        OPENAI_CODEX_PROVIDER.to_string(),
        AuthProviderRecord::OAuth {
            access: "expired-access".into(),
            refresh: None,
            expires: Some(Utc::now().timestamp() - 60),
            account_id: Some("acct".into()),
        },
    );
    config::write_auth(&paths, &auth).unwrap();

    assert_eq!(
        provider_status(&paths, OPENAI_CODEX_PROVIDER).unwrap(),
        LoginProviderStatus::NeedsRelogin
    );
}

#[test]
fn provider_status_reports_refreshable_codex_as_configured() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let mut auth = config::Auth::default();
    auth.providers.insert(
        OPENAI_CODEX_PROVIDER.to_string(),
        AuthProviderRecord::OAuth {
            access: String::new(),
            refresh: Some("refresh".into()),
            expires: Some(Utc::now().timestamp() - 60),
            account_id: Some("acct".into()),
        },
    );
    config::write_auth(&paths, &auth).unwrap();

    assert_eq!(
        provider_status(&paths, OPENAI_CODEX_PROVIDER).unwrap(),
        LoginProviderStatus::Configured
    );
}

#[test]
fn provider_status_reports_auth_store_errors_distinctly() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    std::fs::create_dir_all(&paths.root).unwrap();
    std::fs::write(&paths.auth_file, "not json").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&paths.auth_file).unwrap().permissions();
        permissions.set_mode(0o600);
        std::fs::set_permissions(&paths.auth_file, permissions).unwrap();
    }

    let error = provider_status(&paths, OPENAI_CODEX_PROVIDER)
        .unwrap_err()
        .to_string();

    assert!(error.contains("could not read auth store"), "{error}");
    assert!(
        error.contains("expected") || error.contains("key"),
        "{error}"
    );
}

#[test]
fn provider_status_missing_and_needs_relogin_remain_distinct() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));

    assert_eq!(
        provider_status(&paths, OPENAI_CODEX_PROVIDER).unwrap(),
        LoginProviderStatus::Missing
    );

    let mut auth = config::Auth::default();
    auth.providers.insert(
        OPENAI_CODEX_PROVIDER.to_string(),
        AuthProviderRecord::OAuth {
            access: "access-without-account".into(),
            refresh: None,
            expires: Some(Utc::now().timestamp() + 3600),
            account_id: None,
        },
    );
    config::write_auth(&paths, &auth).unwrap();

    assert_eq!(
        provider_status(&paths, OPENAI_CODEX_PROVIDER).unwrap(),
        LoginProviderStatus::NeedsRelogin
    );
}

#[test]
fn logout_list_excludes_unconfigured_setup_presets() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let text = logout_provider_list_text(&paths).unwrap();
    assert!(text.contains("OpenAI Codex (openai-codex)"));
    assert!(text.contains("Anthropic (anthropic)"));
    assert!(!text.contains("OpenAI (openai)"));
    assert!(!text.contains("Custom Provider (custom-provider)"));
    assert!(validate_logout_provider(OPENAI_PRESET_LOGIN_ID).is_err());
    assert!(validate_logout_provider(CUSTOM_PROVIDER_LOGIN_ID).is_err());
}

#[test]
fn logout_anthropic_status_uses_api_key_semantics() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let mut auth = config::Auth::default();
    auth.providers.insert(
        ANTHROPIC_PROVIDER.to_string(),
        AuthProviderRecord::ApiKey {
            key: "anthropic-key".to_string(),
        },
    );
    config::write_auth(&paths, &auth).unwrap();

    assert_eq!(
        logout_provider_status(&paths, ANTHROPIC_PROVIDER).unwrap(),
        LogoutProviderStatus::Configured
    );

    auth.providers.insert(
        ANTHROPIC_PROVIDER.to_string(),
        AuthProviderRecord::ApiKey { key: String::new() },
    );
    config::write_auth(&paths, &auth).unwrap();
    assert_eq!(
        logout_provider_status(&paths, ANTHROPIC_PROVIDER).unwrap(),
        LogoutProviderStatus::NeedsApiKey
    );

    auth.providers.insert(
        ANTHROPIC_PROVIDER.to_string(),
        AuthProviderRecord::OAuth {
            access: String::new(),
            refresh: None,
            expires: None,
            account_id: None,
        },
    );
    config::write_auth(&paths, &auth).unwrap();
    assert_eq!(
        logout_provider_status(&paths, ANTHROPIC_PROVIDER).unwrap(),
        LogoutProviderStatus::NeedsApiKey
    );

    let list = logout_provider_list_text(&paths).unwrap();
    assert!(
        list.contains("- Anthropic (anthropic) [needs API key]"),
        "{list}"
    );
    assert!(list.contains("/logout anthropic"), "{list}");
    let error = validate_logout_provider("unsupported")
        .unwrap_err()
        .to_string();
    assert!(error.contains("/logout anthropic"), "{error}");
}

#[test]
fn logout_provider_status_labels_are_secret_free() {
    let labels = [
        LogoutProviderStatus::Missing.label(),
        LogoutProviderStatus::Configured.label(),
        LogoutProviderStatus::NeedsRelogin.label(),
        LogoutProviderStatus::NeedsApiKey.label(),
    ];
    for label in labels {
        assert!(!label.contains("access"));
        assert!(!label.contains("refresh"));
        assert!(!label.contains("acct"));
    }
}

#[test]
fn logout_provider_status_propagates_auth_read_errors() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    std::fs::create_dir_all(&paths.root).unwrap();
    std::fs::write(&paths.auth_file, "not json").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&paths.auth_file).unwrap().permissions();
        permissions.set_mode(0o600);
        std::fs::set_permissions(&paths.auth_file, permissions).unwrap();
    }

    let error = logout_provider_status(&paths, OPENAI_CODEX_PROVIDER)
        .unwrap_err()
        .to_string();

    assert!(
        error.contains("expected") || error.contains("key"),
        "{error}"
    );
}

#[test]
fn debug_redacts_attempt_secrets() {
    let text = format!(
        "{:?}",
        OAuthAttempt {
            verifier: "verifier-secret".into(),
            state: "state-secret".into(),
            challenge: "challenge-secret".into()
        }
    );
    assert!(!text.contains("verifier-secret"));
    assert!(!text.contains("state-secret"));
    assert!(!text.contains("challenge-secret"));
}
