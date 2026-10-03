use super::*;

#[test]
fn read_auth_missing_file_returns_default() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    assert_eq!(read_auth(&paths).unwrap(), Auth::default());
}

#[cfg(unix)]
#[test]
fn read_auth_rejects_group_or_world_accessible_file_on_unix() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(&paths.auth_file, r#"{"api_key":"secret"}"#).unwrap();
    set_mode(&paths.auth_file, 0o644);

    let error = read_auth(&paths).unwrap_err().to_string();
    assert!(error.contains("auth.json"), "{error}");
    assert!(error.contains("private/owner-only"), "{error}");
}

#[cfg(unix)]
#[test]
fn read_auth_rejects_insecure_invalid_json_before_parse_on_unix() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(&paths.auth_file, "not json").unwrap();
    set_mode(&paths.auth_file, 0o664);

    let error = read_auth(&paths).unwrap_err().to_string();
    assert!(error.contains("private/owner-only"), "{error}");
    assert!(!error.contains("expected"), "{error}");
}

#[cfg(unix)]
#[test]
fn read_auth_rejects_symlink_on_unix() {
    use std::os::unix::fs::symlink;

    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    let target = temp.path().join("target-auth.json");
    fs::write(&target, r#"{"api_key":"secret"}"#).unwrap();
    set_mode(&target, 0o600);
    symlink(&target, &paths.auth_file).unwrap();

    let error = read_auth(&paths).unwrap_err().to_string();
    assert!(error.contains("auth.json"), "{error}");
    assert!(error.contains("symlink"), "{error}");
}

#[cfg(unix)]
#[test]
fn write_auth_uses_private_permissions_on_unix() {
    use std::os::unix::fs::PermissionsExt;

    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    write_auth(&paths, &Auth::default()).unwrap();
    let mode = fs::metadata(&paths.auth_file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn remove_provider_auth_removes_only_selected_provider() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    write_auth_fixture(
        &paths.auth_file,
        r#"{
  "api_key":"legacy-key",
  "openai-codex":{"type":"oauth","access":"codex-access","refresh":"codex-refresh","accountId":"acct"},
  "other":{"type":"api_key","key":"other-key"}
}"#,
    );

    let removal = remove_provider_auth(&paths, crate::providers::OPENAI_CODEX_PROVIDER).unwrap();
    let saved = read_auth(&paths).unwrap();

    assert!(removal.removed);
    assert!(
        !saved
            .providers
            .contains_key(crate::providers::OPENAI_CODEX_PROVIDER)
    );
    assert!(saved.providers.contains_key("other"));
    assert_eq!(saved.api_key.as_deref(), Some("legacy-key"));
}

#[test]
fn remove_missing_provider_invalidates_pending_login_without_changing_credentials() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    write_auth_fixture(&paths.auth_file, r#"{"api_key":"legacy-key"}"#);
    let before = read_auth_store(&paths).unwrap();

    let removal = remove_provider_auth(&paths, crate::providers::OPENAI_CODEX_PROVIDER).unwrap();
    let after = read_auth_store(&paths).unwrap();

    assert!(!removal.removed);
    assert_eq!(
        after.provider_generation(crate::providers::OPENAI_CODEX_PROVIDER),
        before.provider_generation(crate::providers::OPENAI_CODEX_PROVIDER) + 1
    );
    assert_eq!(before.auth(), after.auth());
    assert_eq!(
        read_auth(&paths).unwrap().api_key.as_deref(),
        Some("legacy-key")
    );
}

#[test]
fn remove_provider_auth_respects_mc_home_paths() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("custom-mc-home"));
    fs::create_dir_all(&paths.root).unwrap();
    write_auth_fixture(
        &paths.auth_file,
        r#"{"openai-codex":{"type":"oauth","access":"codex-access","accountId":"acct"}}"#,
    );

    remove_provider_auth(&paths, crate::providers::OPENAI_CODEX_PROVIDER).unwrap();

    assert!(paths.auth_file.exists());
    assert!(
        !read_auth(&paths)
            .unwrap()
            .providers
            .contains_key(crate::providers::OPENAI_CODEX_PROVIDER)
    );
}

#[test]
fn remove_provider_auth_malformed_auth_fails_without_write() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    write_auth_fixture(&paths.auth_file, "not json");

    let error = remove_provider_auth(&paths, crate::providers::OPENAI_CODEX_PROVIDER)
        .unwrap_err()
        .to_string();

    assert!(
        error.contains("expected") || error.contains("key"),
        "{error}"
    );
    assert_eq!(fs::read_to_string(&paths.auth_file).unwrap(), "not json");
}

#[cfg(unix)]
#[test]
fn remove_provider_auth_unsafe_auth_file_fails_without_mutation() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    let original =
        r#"{"openai-codex":{"type":"oauth","access":"codex-access","accountId":"acct"}}"#;
    fs::write(&paths.auth_file, original).unwrap();
    set_mode(&paths.auth_file, 0o644);

    let error = remove_provider_auth(&paths, crate::providers::OPENAI_CODEX_PROVIDER)
        .unwrap_err()
        .to_string();

    assert!(error.contains("private/owner-only"), "{error}");
    assert_eq!(fs::read_to_string(&paths.auth_file).unwrap(), original);
}

#[test]
fn anthropic_env_api_key_resolves_for_anthropic_provider() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    env.set_var("ANTHROPIC_API_KEY", "anthropic-env-key");

    let config = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some(crate::providers::ANTHROPIC_PROVIDER.to_string()),
            model: Some(crate::providers::DEFAULT_ANTHROPIC_MODEL.to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();

    assert!(
        matches!(config.auth, Some(ProviderCredential::ApiKey { ref key }) if key == "anthropic-env-key")
    );
    assert!(config.auth_state().is_ready());
}

#[test]
fn anthropic_runtime_auth_tracks_logout_and_preserves_env_key() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    write_auth_fixture(
        &paths.auth_file,
        r#"{"anthropic":{"type":"api_key","key":"stored-key"}}"#,
    );
    let config = EffectiveConfig::load(
        paths.clone(),
        CliConfigOverrides {
            provider: Some(crate::providers::ANTHROPIC_PROVIDER.to_string()),
            model: Some(crate::providers::DEFAULT_ANTHROPIC_MODEL.to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();
    assert_eq!(
        config.resolve_provider_auth_for_runtime().unwrap(),
        ProviderCredential::ApiKey {
            key: "stored-key".into()
        }
    );

    remove_provider_auth(&paths, crate::providers::ANTHROPIC_PROVIDER).unwrap();
    assert!(config.resolve_provider_auth_for_runtime().is_err());

    env.set_var("ANTHROPIC_API_KEY", "env-key");
    assert_eq!(
        config.resolve_provider_auth_for_runtime().unwrap(),
        ProviderCredential::ApiKey {
            key: "env-key".into()
        }
    );
}

#[test]
fn anthropic_auth_precedence_is_explicit() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    write_auth_fixture(
        &paths.auth_file,
        r#"{"anthropic":{"type":"api_key","key":"stored-key"}}"#,
    );
    env.set_var("ANTHROPIC_API_KEY", "env-key");
    env.set_var("MC_API_KEY", "ignored-mc");

    let config = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some(crate::providers::ANTHROPIC_PROVIDER.to_string()),
            model: Some(crate::providers::DEFAULT_ANTHROPIC_MODEL.to_string()),
            api_key: Some("ignored-cli".to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();

    assert!(matches!(config.auth, Some(ProviderCredential::ApiKey { key }) if key == "env-key"));
}

#[test]
fn anthropic_does_not_use_openai_api_key() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    env.set_var("OPENAI_API_KEY", "ignored-openai");
    env.set_var("MC_API_KEY", "ignored-mc");

    let config = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some(crate::providers::ANTHROPIC_PROVIDER.to_string()),
            model: Some(crate::providers::DEFAULT_ANTHROPIC_MODEL.to_string()),
            api_key: Some("ignored-cli".to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();

    assert!(config.auth.is_none());
    let error = config.require_auth().unwrap_err().to_string();
    assert!(error.contains("ANTHROPIC_API_KEY"), "{error}");
    assert!(!error.contains("ignored"), "{error}");
}

#[test]
fn anthropic_rejects_oauth_and_no_auth() {
    assert!(
        !AuthState::for_provider(
            crate::providers::ANTHROPIC_PROVIDER,
            Some(&ProviderCredential::OAuth {
                access: "oauth".to_string(),
                account_id: None,
            }),
        )
        .is_ready()
    );
    assert!(
        !AuthState::for_provider(
            crate::providers::ANTHROPIC_PROVIDER,
            Some(&ProviderCredential::NoAuth),
        )
        .is_ready()
    );
}

#[test]
fn anthropic_stored_api_key_resolves_without_other_provider_keys() {
    let _env = isolate_env();
    let auth = Auth {
        providers: BTreeMap::from([(
            crate::providers::ANTHROPIC_PROVIDER.to_string(),
            AuthProviderRecord::ApiKey {
                key: "stored-anthropic-key".to_string(),
            },
        )]),
        ..Auth::default()
    };

    let credential = resolve_provider_credential(
        crate::providers::ANTHROPIC_PROVIDER,
        &auth,
        Some("ignored-cli-key".to_string()),
        &BTreeMap::new(),
    )
    .unwrap();

    assert_eq!(
        credential,
        Some(ProviderCredential::ApiKey {
            key: "stored-anthropic-key".to_string()
        })
    );
    assert!(
        AuthState::for_provider(crate::providers::ANTHROPIC_PROVIDER, credential.as_ref())
            .is_ready()
    );
}

#[test]
fn custom_provider_auth_readiness_matches_named_env_and_no_auth_modes() {
    let env = isolate_env();
    let named = make_custom_provider_config(
        "Local AI",
        "http://localhost:8080/v1",
        "CUSTOM_PROVIDER_API_KEY",
    )
    .unwrap();
    let custom_providers = BTreeMap::from([("local-ai".to_string(), named.clone())]);
    let auth = Auth::default();

    assert_eq!(
        custom_provider_auth_readiness(&named),
        CredentialReadiness::Missing
    );
    assert_eq!(
        resolve_provider_credential("local-ai", &auth, None, &custom_providers).unwrap(),
        None
    );

    env.set_var("CUSTOM_PROVIDER_API_KEY", "custom-provider-key");
    assert_eq!(
        custom_provider_auth_readiness(&named),
        CredentialReadiness::Ready
    );
    let credential =
        resolve_provider_credential("local-ai", &auth, None, &custom_providers).unwrap();
    assert_eq!(
        credential,
        Some(ProviderCredential::ApiKey {
            key: "custom-provider-key".to_string()
        })
    );
    assert!(
        AuthState::for_provider_with_custom("local-ai", credential.as_ref(), &custom_providers)
            .is_ready()
    );

    let no_auth =
        make_custom_provider_config("Local No Auth", "http://localhost:8081/v1", "").unwrap();
    let no_auth_providers = BTreeMap::from([("local-no-auth".to_string(), no_auth.clone())]);
    assert_eq!(
        custom_provider_auth_readiness(&no_auth),
        CredentialReadiness::Ready
    );
    let credential =
        resolve_provider_credential("local-no-auth", &auth, None, &no_auth_providers).unwrap();
    assert_eq!(credential, Some(ProviderCredential::NoAuth));
    assert!(
        AuthState::for_provider_with_custom(
            "local-no-auth",
            credential.as_ref(),
            &no_auth_providers
        )
        .is_ready()
    );
}

#[test]
fn provider_auth_readiness_enforces_provider_specific_credential_matrix() {
    let now = 1_000;
    let ready_codex = AuthProviderRecord::OAuth {
        access: "access".to_string(),
        refresh: None,
        expires: Some(now + 3_600),
        account_id: Some("account".to_string()),
    };
    let refreshable_codex = AuthProviderRecord::OAuth {
        access: String::new(),
        refresh: Some("refresh".to_string()),
        expires: Some(now - 1),
        account_id: Some("account".to_string()),
    };
    let expired_without_refresh = AuthProviderRecord::OAuth {
        access: "expired".to_string(),
        refresh: None,
        expires: Some(now - 1),
        account_id: Some("account".to_string()),
    };
    let missing_account = AuthProviderRecord::OAuth {
        access: "access".to_string(),
        refresh: Some("refresh".to_string()),
        expires: Some(now + 3_600),
        account_id: None,
    };

    assert_eq!(
        classify_codex_oauth_record("access", None, Some(now + 3_600), Some("account"), now,),
        CredentialReadiness::Ready
    );
    assert_eq!(
        classify_provider_auth_record(
            crate::providers::OPENAI_CODEX_PROVIDER,
            Some(&ready_codex),
            now,
        ),
        CredentialReadiness::Ready
    );
    assert_eq!(
        classify_codex_oauth_record("", Some("refresh"), Some(now - 1), Some("account"), now,),
        CredentialReadiness::Refreshable
    );
    assert_eq!(
        classify_provider_auth_record(
            crate::providers::OPENAI_CODEX_PROVIDER,
            Some(&refreshable_codex),
            now,
        ),
        CredentialReadiness::Refreshable
    );
    assert_eq!(
        classify_provider_auth_record(
            crate::providers::OPENAI_CODEX_PROVIDER,
            Some(&expired_without_refresh),
            now,
        ),
        CredentialReadiness::Invalid
    );
    assert_eq!(
        classify_provider_auth_record(
            crate::providers::OPENAI_CODEX_PROVIDER,
            Some(&missing_account),
            now,
        ),
        CredentialReadiness::Refreshable
    );
    assert_eq!(
        classify_provider_auth_record(
            crate::providers::OPENAI_CODEX_PROVIDER,
            Some(&AuthProviderRecord::ApiKey {
                key: "not-oauth".to_string(),
            }),
            now,
        ),
        CredentialReadiness::Invalid
    );
    assert_eq!(
        classify_provider_auth_record(crate::providers::OPENAI_CODEX_PROVIDER, None, now,),
        CredentialReadiness::Missing
    );

    assert_eq!(
        classify_provider_auth_record(
            crate::providers::ANTHROPIC_PROVIDER,
            Some(&AuthProviderRecord::ApiKey {
                key: "anthropic-key".to_string(),
            }),
            now,
        ),
        CredentialReadiness::Ready
    );
    assert_eq!(
        classify_provider_auth_record(
            crate::providers::ANTHROPIC_PROVIDER,
            Some(&AuthProviderRecord::ApiKey { key: String::new() }),
            now,
        ),
        CredentialReadiness::Invalid
    );
    assert_eq!(
        classify_provider_auth_record(
            crate::providers::ANTHROPIC_PROVIDER,
            Some(&ready_codex),
            now,
        ),
        CredentialReadiness::Invalid
    );
}

#[test]
fn refreshable_codex_oauth_is_hidden_from_public_auth_state_until_runtime_refresh() {
    let mut auth = Auth::default();
    auth.providers.insert(
        crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
        AuthProviderRecord::OAuth {
            access: String::new(),
            refresh: Some("refresh".to_string()),
            expires: Some(1),
            account_id: None,
        },
    );

    let credential = resolve_provider_credential(
        crate::providers::OPENAI_CODEX_PROVIDER,
        &auth,
        None,
        &BTreeMap::new(),
    )
    .unwrap();

    assert_eq!(credential, None);
    assert!(
        !AuthState::for_provider(crate::providers::OPENAI_CODEX_PROVIDER, credential.as_ref())
            .is_ready()
    );
}

#[test]
fn manually_constructed_empty_codex_oauth_is_not_auth_ready() {
    let credential = ProviderCredential::OAuth {
        access: String::new(),
        account_id: Some("account".to_string()),
    };
    let state = AuthState::for_provider(crate::providers::OPENAI_CODEX_PROVIDER, Some(&credential));

    assert_eq!(
        state,
        AuthState::Missing {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
        }
    );
}

#[test]
fn openai_env_and_legacy_api_keys_do_not_create_builtin_auth() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    write_auth_fixture(
        &paths.auth_file,
        r#"{"api_key":"legacy-key","openai":{"type":"api_key","key":"provider-key"}}"#,
    );
    env.set_var("OPENAI_API_KEY", "env-openai-key");

    let config = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some("openai".to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();

    assert!(config.auth_state().credential().is_none());
    env.remove_var("OPENAI_API_KEY");
}

#[test]
fn legacy_flat_api_key_is_openai_compatibility_only() {
    let _env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    write_auth_fixture(&paths.auth_file, r#"{"api_key":"legacy-key"}"#);

    let openai = EffectiveConfig::load(
        paths.clone(),
        CliConfigOverrides {
            provider: Some("openai".to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();
    let codex = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some("openai-codex".to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();

    assert!(openai.auth_state().credential().is_none());
    assert!(codex.auth.is_none());
}

#[test]
fn openai_codex_resolves_oauth_and_ignores_openai_api_key_env() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    write_auth_fixture(
        &paths.auth_file,
        r#"{"openai-codex":{"type":"oauth","access":"codex-access","refresh":"refresh","expires":4102444800,"accountId":"acct"}}"#,
    );
    env.set_var("OPENAI_API_KEY", "must-not-use");

    let config = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some("openai-codex".to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();

    assert_eq!(
        config.auth,
        Some(ProviderCredential::OAuth {
            access: "codex-access".to_string(),
            account_id: Some("acct".to_string())
        })
    );
    env.remove_var("OPENAI_API_KEY");
}

#[test]
fn codex_api_key_is_not_auth_ready() {
    let state = AuthState::for_provider(
        crate::providers::OPENAI_CODEX_PROVIDER,
        Some(&ProviderCredential::ApiKey {
            key: "not-for-codex".to_string(),
        }),
    );

    assert_eq!(
        state,
        AuthState::Missing {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string()
        }
    );
}

#[test]
fn codex_oauth_is_auth_ready() {
    assert!(
        AuthState::for_provider(
            crate::providers::OPENAI_CODEX_PROVIDER,
            Some(&ProviderCredential::OAuth {
                access: "codex-access".to_string(),
                account_id: Some("acct".to_string()),
            }),
        )
        .is_ready()
    );
}

#[test]
fn effective_config_expired_codex_without_refresh_is_not_ready() {
    let _env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    write_auth_fixture(
        &paths.auth_file,
        &format!(
            r#"{{"openai-codex":{{"type":"oauth","access":"expired-access","expires":{},"accountId":"acct"}}}}"#,
            chrono::Utc::now().timestamp() - 60
        ),
    );

    let config = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
            model: Some(crate::providers::DEFAULT_CODEX_MODEL.to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();

    assert!(!config.auth_state().is_ready());
    assert!(
        config
            .require_auth()
            .unwrap_err()
            .to_string()
            .contains("re-login")
    );
}

#[test]
fn jwt_account_id_helpers_share_claim_parsing_without_secret_leakage() {
    let standard =
        fake_account_jwt(r#"{"https://api.openai.com/auth.chatgpt_account_id":"acct_standard"}"#);
    let nested =
        fake_account_jwt(r#"{"https://api.openai.com/auth":{"chatgpt_account_id":"acct_nested"}}"#);
    let login_alias = fake_account_jwt(r#"{"accountId":"acct_login"}"#);
    let missing = fake_account_jwt(r#"{"sub":"user"}"#);

    assert_eq!(
        extract_chatgpt_account_id_from_jwt(&standard).unwrap(),
        "acct_standard"
    );
    assert_eq!(
        extract_chatgpt_account_id_from_jwt(&nested).unwrap(),
        "acct_nested"
    );
    assert_eq!(
        extract_oauth_account_id_from_jwt(&login_alias).as_deref(),
        Some("acct_login")
    );
    let error = extract_chatgpt_account_id_from_jwt(&missing)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("missing ChatGPT account id claim"),
        "{error}"
    );
    assert!(!error.contains("acct_"));
}

#[test]
fn missing_auth_diagnostic_uses_loaded_custom_provider_without_global_settings() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let global_root = temp.path().join("global-mc-home");
    fs::create_dir_all(&global_root).unwrap();
    fs::write(global_root.join("settings.json"), r#"{}"#).unwrap();
    env.set_var("MC_HOME", &global_root);

    let config = EffectiveConfig {
        provider: Some("local-ai".to_string()),
        model: Some("model-a".to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: BTreeMap::from([(
            "local-ai".to_string(),
            CustomProviderConfig {
                label: "Local AI".to_string(),
                base_url: "http://localhost:8080/v1".to_string(),
                fast_mode: None,
                api_key_env_var: Some("LOCAL_AI_REQUIRED_KEY".to_string()),
                models_dev_provider: None,
                use_responses_endpoint: false,
                supports_text_verbosity: false,
                reasoning_protocol: CustomReasoningProtocol::default(),
                extra_models: Vec::new(),
                request_headers: BTreeMap::new(),
            },
        )]),
        thinking_level: ThinkingLevel::Default,
        auth: None,
        paths: McPaths::from_root(temp.path().join("local-config")),
    };

    let error = config.require_auth().unwrap_err().to_string();

    assert!(error.contains("custom provider 'local-ai'"), "{error}");
    assert!(error.contains("LOCAL_AI_REQUIRED_KEY"), "{error}");
}

#[test]
fn missing_auth_and_selection_errors_use_resolved_mc_home_paths() {
    let _env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("custom-mc-home"));
    fs::create_dir_all(&paths.root).unwrap();

    let config = EffectiveConfig::load(
        paths.clone(),
        CliConfigOverrides {
            provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
            model: Some(crate::providers::DEFAULT_CODEX_MODEL.to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();
    let auth_error = config.require_auth().unwrap_err().to_string();
    assert!(
        auth_error.contains(&paths.auth_file.display().to_string()),
        "{auth_error}"
    );

    let missing_provider = EffectiveConfig {
        provider: Some(String::new()),
        model: Some(String::new()),
        no_color: true,
        file_autocomplete_respects_gitignore: true,
        custom_providers: BTreeMap::new(),
        thinking_level: ThinkingLevel::Default,
        auth: None,
        paths: paths.clone(),
    }
    .validate_provider_ready()
    .unwrap_err()
    .to_string();
    assert!(
        missing_provider.contains(&paths.settings_file.display().to_string()),
        "{missing_provider}"
    );

    let missing_model = EffectiveConfig {
        provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
        model: Some(String::new()),
        no_color: true,
        file_autocomplete_respects_gitignore: true,
        custom_providers: BTreeMap::new(),
        thinking_level: ThinkingLevel::Default,
        auth: None,
        paths: paths.clone(),
    }
    .validate_provider_ready()
    .unwrap_err()
    .to_string();
    assert!(
        missing_model.contains(&paths.settings_file.display().to_string()),
        "{missing_model}"
    );
}

#[test]
fn unknown_provider_missing_auth_message_is_actionable() {
    let error = ConfigError::missing_auth("openai").to_string();
    assert!(error.contains("missing auth for provider 'openai'"));
    assert!(error.contains("configure"));
}

#[test]
fn codex_missing_oauth_message_is_actionable() {
    let error = ConfigError::missing_auth(crate::providers::OPENAI_CODEX_PROVIDER).to_string();
    assert!(error.contains("missing OAuth auth"));
    assert!(error.contains("accountId"));
}

#[test]
fn codex_rejects_cli_api_key_with_actionable_diagnostic() {
    let _env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();

    let config = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
            model: Some(crate::providers::DEFAULT_CODEX_MODEL.to_string()),
            api_key: Some("sk-cli-secret".to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();
    let error = config.require_auth().unwrap_err().to_string();

    assert!(!config.auth_state().is_ready());
    assert!(error.contains("--api-key"));
    assert!(error.contains("unsupported for openai-codex"));
    assert!(error.contains("OAuth"));
    assert!(!error.contains("sk-cli-secret"));
}

#[test]
fn credential_debug_output_is_redacted() {
    let auth = Auth {
        api_key: Some("sk-flat-secret".to_string()),
        providers: BTreeMap::from([
            (
                "openai".to_string(),
                AuthProviderRecord::ApiKey {
                    key: "sk-provider-secret".to_string(),
                },
            ),
            (
                "openai-codex".to_string(),
                AuthProviderRecord::OAuth {
                    access: "access-secret".to_string(),
                    refresh: Some("refresh-secret".to_string()),
                    expires: Some(123),
                    account_id: Some("acct-secret".to_string()),
                },
            ),
        ]),
    };
    let temp = TempDir::new().unwrap();
    let config = EffectiveConfig {
        provider: Some("openai-codex".to_string()),
        model: Some("model".to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: std::collections::BTreeMap::new(),
        thinking_level: crate::thinking::ThinkingLevel::Default,
        auth: Some(ProviderCredential::OAuth {
            access: "effective-access-secret".to_string(),
            account_id: Some("effective-acct-secret".to_string()),
        }),
        paths: McPaths::from_root(temp.path().join("mc")),
    };
    let debug = format!(
        "{auth:?} {:?} {:?} {config:?}",
        config.auth.as_ref().unwrap(),
        AuthState::for_provider(
            crate::providers::OPENAI_CODEX_PROVIDER,
            config.auth.as_ref()
        )
    );

    for secret in [
        "sk-flat-secret",
        "sk-provider-secret",
        "access-secret",
        "refresh-secret",
        "acct-secret",
        "effective-access-secret",
        "effective-acct-secret",
    ] {
        assert!(!debug.contains(secret), "debug leaked {secret}: {debug}");
    }
    assert!(debug.contains("<redacted>"));
}

#[test]
fn openai_oauth_is_not_auth_ready() {
    let state = AuthState::for_provider(
        "openai",
        Some(&ProviderCredential::OAuth {
            access: "codex-access".to_string(),
            account_id: Some("acct".to_string()),
        }),
    );

    assert_eq!(
        state,
        AuthState::Missing {
            provider: "openai".to_string()
        }
    );
}
