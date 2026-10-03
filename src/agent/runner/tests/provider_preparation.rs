use super::*;

#[test]
fn cached_context_window_applies_only_for_supported_catalog_providers() {
    let temp = tempfile::TempDir::new().unwrap();
    let mut config = base_config(
        McPaths::from_root(temp.path().join("mc")),
        OPENAI_CODEX_PROVIDER,
        "gpt-test",
    );
    let mut entry = ModelCatalogEntry::new_codex("gpt-test");
    entry.context_window = Some(196_000);
    crate::model_catalog::write_catalog_cache(&config.paths, OPENAI_CODEX_PROVIDER, &[entry])
        .unwrap();
    let selection = ProviderSelection {
        provider: OPENAI_CODEX_PROVIDER.to_string(),
        model: "gpt-test".to_string(),
    };
    let mut budget = ContextBudget {
        max_tokens: 10,
        ..ContextBudget::default()
    };

    apply_cached_context_window_if_eligible(&mut budget, &config, &selection, None);
    assert_eq!(budget.max_tokens, 196_000);

    config.provider = Some("unsupported".to_string());
    let unsupported = ProviderSelection {
        provider: "unsupported".to_string(),
        model: "gpt-test".to_string(),
    };
    let mut budget = ContextBudget {
        max_tokens: 10,
        ..ContextBudget::default()
    };
    apply_cached_context_window_if_eligible(&mut budget, &config, &unsupported, None);
    assert_eq!(budget.max_tokens, 10);
}

#[test]
fn claude_subscription_uses_cached_context_window_and_model_override() {
    let temp = tempfile::TempDir::new().unwrap();
    let config = base_config(
        McPaths::from_root(temp.path().join("mc")),
        crate::providers::CLAUDE_SUBSCRIPTION_PROVIDER,
        "claude-sonnet-4-6",
    );
    let mut entry = ModelCatalogEntry::new(
        crate::providers::CLAUDE_SUBSCRIPTION_PROVIDER,
        "claude-sonnet-4-6",
    );
    entry.context_window = Some(200_000);
    crate::model_catalog::write_catalog_cache(
        &config.paths,
        crate::providers::CLAUDE_SUBSCRIPTION_PROVIDER,
        &[entry],
    )
    .unwrap();
    let selection = ProviderSelection {
        provider: crate::providers::CLAUDE_SUBSCRIPTION_PROVIDER.to_string(),
        model: "claude-sonnet-4-6".to_string(),
    };
    let mut budget = ContextBudget::default();

    apply_cached_context_window_if_eligible(&mut budget, &config, &selection, None);
    assert_eq!(budget.max_tokens, 202_000);

    budget.model_overrides.insert(
        "claude-subscription/claude-sonnet-4-6".to_string(),
        ContextBudgetOverride {
            max_tokens: Some(180_000),
            ..Default::default()
        },
    );
    apply_cached_context_window_if_eligible(&mut budget, &config, &selection, None);
    assert_eq!(budget.max_tokens, 180_000);
}

#[test]
fn claude_subscription_limits_cached_and_overridden_context_but_not_anthropic() {
    let temp = tempfile::TempDir::new().unwrap();
    for provider in [
        crate::providers::CLAUDE_SUBSCRIPTION_PROVIDER,
        crate::providers::ANTHROPIC_PROVIDER,
    ] {
        let config = base_config(
            McPaths::from_root(temp.path().join(provider)),
            provider,
            "claude-opus-5-5",
        );
        let mut entry = ModelCatalogEntry::new(provider, "claude-opus-5-5");
        entry.context_window = Some(1_000_000);
        crate::model_catalog::write_catalog_cache(&config.paths, provider, &[entry]).unwrap();
        let selection = ProviderSelection::from_config_without_auth(&config);
        for override_tokens in [None, Some(2_000_000), Some(100_000)] {
            let mut settings = Settings::default();
            let mut budget = ContextBudget {
                enabled: false,
                ..ContextBudget::default()
            };
            if let Some(max_tokens) = override_tokens {
                budget.model_overrides.insert(
                    format!("{provider}/claude-opus-5-5"),
                    ContextBudgetOverride {
                        max_tokens: Some(max_tokens),
                        ..Default::default()
                    },
                );
            }
            settings.context = Some(budget);
            let resolved = context_budget_for_selection(&config, &settings, &selection);
            let subscription = provider == crate::providers::CLAUDE_SUBSCRIPTION_PROVIDER;
            let expected = override_tokens.unwrap_or(1_000_000);
            assert_eq!(
                resolved.max_tokens,
                if subscription {
                    expected.min(202_000).saturating_sub(16_384)
                } else {
                    expected
                }
            );
            assert_eq!(resolved.enabled, subscription);
            assert_eq!(
                resolved.reserve_tokens,
                if subscription { 0 } else { 16_384 }
            );
        }
    }
}

#[test]
fn model_context_override_wins_after_cached_window_for_provider_runs() {
    let temp = tempfile::TempDir::new().unwrap();
    let config = base_config(
        McPaths::from_root(temp.path().join("mc")),
        OPENAI_CODEX_PROVIDER,
        "gpt-test",
    );
    let mut entry = ModelCatalogEntry::new_codex("gpt-test");
    entry.context_window = Some(196_000);
    crate::model_catalog::write_catalog_cache(&config.paths, OPENAI_CODEX_PROVIDER, &[entry])
        .unwrap();
    let selection = ProviderSelection {
        provider: OPENAI_CODEX_PROVIDER.to_string(),
        model: "gpt-test".to_string(),
    };
    let mut budget = ContextBudget {
        max_tokens: 10,
        reserve_tokens: 2,
        keep_recent_tokens: 3,
        model_overrides: BTreeMap::from([(
            "openai-codex/gpt-test".to_string(),
            ContextBudgetOverride {
                max_tokens: Some(400_000),
                reserve_tokens: Some(32_000),
                keep_recent_tokens: Some(50_000),
            },
        )]),
        ..ContextBudget::default()
    };

    apply_cached_context_window_if_eligible(&mut budget, &config, &selection, None);

    assert_eq!(budget.max_tokens, 400_000);
    assert_eq!(budget.reserve_tokens, 32_000);
    assert_eq!(budget.keep_recent_tokens, 50_000);
}

#[test]
fn model_context_override_requires_exact_provider_model_match() {
    let temp = tempfile::TempDir::new().unwrap();
    let config = base_config(
        McPaths::from_root(temp.path().join("mc")),
        OPENAI_CODEX_PROVIDER,
        "gpt-other",
    );
    let selection = ProviderSelection {
        provider: OPENAI_CODEX_PROVIDER.to_string(),
        model: "gpt-other".to_string(),
    };
    let mut budget = ContextBudget {
        max_tokens: 10,
        model_overrides: BTreeMap::from([(
            "openai-codex/gpt-test".to_string(),
            ContextBudgetOverride {
                max_tokens: Some(400_000),
                ..ContextBudgetOverride::default()
            },
        )]),
        ..ContextBudget::default()
    };

    apply_cached_context_window_if_eligible(&mut budget, &config, &selection, None);

    assert_eq!(budget.max_tokens, 10);
}

#[test]
fn provider_from_selection_uses_supplied_fast_mode_snapshot() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let mut entry = ModelCatalogEntry::new_codex("gpt-5.5");
    entry.service_tiers = Some(vec![crate::model_catalog::ModelCatalogServiceTier {
        id: "priority".to_string(),
        name: "fast".to_string(),
        description: None,
    }]);
    crate::model_catalog::write_catalog_cache(&paths, OPENAI_CODEX_PROVIDER, &[entry]).unwrap();
    crate::config::set_fast_mode(&paths, false).unwrap();
    crate::auth::write_auth(
        &paths,
        &crate::auth::Auth {
            providers: BTreeMap::from([(
                OPENAI_CODEX_PROVIDER.to_string(),
                crate::auth::AuthProviderRecord::OAuth {
                    access: "test-token".to_string(),
                    refresh: Some("test-refresh".to_string()),
                    expires: Some(4102444800),
                    account_id: Some("acct".to_string()),
                },
            )]),
            ..crate::auth::Auth::default()
        },
    )
    .unwrap();
    let config = base_config(paths.clone(), OPENAI_CODEX_PROVIDER, "gpt-5.5");
    let selection = ProviderSelection {
        provider: OPENAI_CODEX_PROVIDER.to_string(),
        model: "gpt-5.5".to_string(),
    };

    let mut settings = Settings::default();
    settings.fast.enabled = true;
    let provider =
        provider_from_selection_with_settings(&config, &selection, temp.path(), &settings).unwrap();
    assert_eq!(provider.requested_service_tier(), Some("priority"));

    crate::config::set_fast_mode(&paths, true).unwrap();
    settings.fast.enabled = false;
    let provider =
        provider_from_selection_with_settings(&config, &selection, temp.path(), &settings).unwrap();
    assert_eq!(provider.requested_service_tier(), None);

    let unsupported = ModelCatalogEntry::new_codex("gpt-5.3");
    crate::model_catalog::write_catalog_cache(&paths, OPENAI_CODEX_PROVIDER, &[unsupported])
        .unwrap();
    let unsupported_selection = ProviderSelection {
        provider: OPENAI_CODEX_PROVIDER.to_string(),
        model: "gpt-5.3".to_string(),
    };
    settings.fast.enabled = true;
    let provider = provider_from_selection_with_settings(
        &config,
        &unsupported_selection,
        temp.path(),
        &settings,
    )
    .unwrap();
    assert_eq!(provider.requested_service_tier(), None);
}

#[test]
fn provider_from_selection_constructs_anthropic_provider() {
    let temp = tempfile::TempDir::new().unwrap();
    let config = EffectiveConfig {
        provider: Some(crate::providers::ANTHROPIC_PROVIDER.to_string()),
        model: Some(crate::providers::DEFAULT_ANTHROPIC_MODEL.to_string()),
        no_color: false,
        file_autocomplete_respects_gitignore: true,
        custom_providers: BTreeMap::new(),
        thinking_level: crate::thinking::ThinkingLevel::Default,
        auth: Some(ProviderCredential::ApiKey {
            key: "anthropic-key".to_string(),
        }),
        paths: McPaths::from_root(temp.path().join("mc")),
    };
    let mut auth = crate::auth::Auth::default();
    auth.providers.insert(
        crate::providers::ANTHROPIC_PROVIDER.to_string(),
        crate::auth::AuthProviderRecord::ApiKey {
            key: "anthropic-key".to_string(),
        },
    );
    crate::auth::write_auth(&config.paths, &auth).unwrap();
    let selection = ProviderSelection::from_config(&config).unwrap();

    let _provider = provider_from_selection_with_settings(
        &config,
        &selection,
        temp.path(),
        &Settings::default(),
    )
    .unwrap();
}

#[test]
fn codex_runtime_refresh_completes_before_provider_construction() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let mut auth = crate::auth::Auth::default();
    auth.providers.insert(
        OPENAI_CODEX_PROVIDER.to_string(),
        crate::auth::AuthProviderRecord::OAuth {
            access: "current-access".into(),
            refresh: Some("stored-refresh".into()),
            expires: Some(chrono::Utc::now().timestamp() + 3600),
            account_id: None,
        },
    );
    crate::auth::write_auth(&paths, &auth).unwrap();

    let mut config = base_config(paths, OPENAI_CODEX_PROVIDER, "gpt-5.5");
    config.auth = None;
    assert!(!config.auth_state().is_ready());
    let selection = ProviderSelection {
        provider: OPENAI_CODEX_PROVIDER.to_string(),
        model: "gpt-5.5".to_string(),
    };
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let calls_for_exchange = std::sync::Arc::clone(&calls);
    let provider = provider_from_selection_with_settings_with_codex_exchange(
        &config,
        &selection,
        temp.path(),
        &Settings::default(),
        |refresh| {
            calls_for_exchange.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            assert_eq!(refresh, "stored-refresh");
            Ok(crate::auth::NormalizedToken {
                access: "refreshed-access".into(),
                refresh: None,
                expires: Some(4102444800),
                account_id: "refreshed-account".into(),
            })
        },
    )
    .unwrap();
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(provider.requested_service_tier().is_none());

    let stored = crate::auth::read_auth(&config.paths).unwrap();
    let Some(crate::auth::AuthProviderRecord::OAuth {
        access, account_id, ..
    }) = stored.providers.get(OPENAI_CODEX_PROVIDER)
    else {
        panic!("missing codex oauth record")
    };
    assert_eq!(access, "refreshed-access");
    assert_eq!(account_id.as_deref(), Some("refreshed-account"));

    let request = crate::providers::ProviderRequest::new(
        "gpt-5.5",
        vec![crate::providers::ChatMessage::user("hello")],
    );
    let http =
        OpenAiCodexProvider::new("gpt-5.5", access.clone(), account_id.clone(), NoopTransport)
            .build_http_request(&request)
            .unwrap();
    assert_eq!(
        http.headers.get("chatgpt-account-id").map(String::as_str),
        Some("refreshed-account")
    );

    let pending_temp = tempfile::TempDir::new().unwrap();
    let pending_config = base_config(
        McPaths::from_root(pending_temp.path().join("mc")),
        OPENAI_CODEX_PROVIDER,
        "gpt-5.5",
    );
    let mut pending_config = pending_config;
    pending_config.auth = Some(ProviderCredential::OAuth {
        access: "unrefreshed-access".into(),
        account_id: None,
    });
    let error = match provider_from_selection_with_settings(
        &pending_config,
        &selection,
        pending_temp.path(),
        &Settings::default(),
    ) {
        Ok(_) => panic!("provider construction accepted an unrefreshed OAuth credential"),
        Err(error) => error.to_string(),
    };
    assert!(
        error.contains("missing OAuth auth for provider 'openai-codex'"),
        "{error}"
    );
    assert!(
        OpenAiCodexProvider::new("gpt-5.5", "unrefreshed-access", None, NoopTransport)
            .build_http_request(&request)
            .is_err()
    );
}

#[test]
fn codex_runtime_refresh_does_not_trust_cached_config_auth() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let mut auth = crate::auth::Auth::default();
    auth.providers.insert(
        OPENAI_CODEX_PROVIDER.to_string(),
        crate::auth::AuthProviderRecord::OAuth {
            access: "expired-stored-access".into(),
            refresh: Some("stored-refresh".into()),
            expires: Some(1),
            account_id: Some("stored-account".into()),
        },
    );
    crate::auth::write_auth(&paths, &auth).unwrap();

    let mut config = base_config(paths.clone(), OPENAI_CODEX_PROVIDER, "gpt-5.5");
    config.auth = Some(ProviderCredential::OAuth {
        access: "cached-access".into(),
        account_id: Some("cached-account".into()),
    });
    assert!(config.auth_state().is_ready());
    let selection = ProviderSelection {
        provider: OPENAI_CODEX_PROVIDER.to_string(),
        model: "gpt-5.5".to_string(),
    };
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let calls_for_exchange = std::sync::Arc::clone(&calls);
    let provider = provider_from_selection_with_settings_with_codex_exchange(
        &config,
        &selection,
        temp.path(),
        &Settings::default(),
        |refresh| {
            calls_for_exchange.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            assert_eq!(refresh, "stored-refresh");
            Ok(crate::auth::NormalizedToken {
                access: "refreshed-access".into(),
                refresh: None,
                expires: Some(4102444800),
                account_id: "refreshed-account".into(),
            })
        },
    )
    .unwrap();

    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(provider.requested_service_tier().is_none());
    let stored = crate::auth::read_auth(&paths).unwrap();
    let Some(crate::auth::AuthProviderRecord::OAuth {
        access, account_id, ..
    }) = stored.providers.get(OPENAI_CODEX_PROVIDER)
    else {
        panic!("missing codex oauth record")
    };
    assert_eq!(access, "refreshed-access");
    assert_eq!(account_id.as_deref(), Some("refreshed-account"));
}

#[test]
fn preparation_reuses_refreshed_credential_when_expiry_is_unknown() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let mut auth = crate::auth::Auth::default();
    auth.providers.insert(
        OPENAI_CODEX_PROVIDER.to_string(),
        crate::auth::AuthProviderRecord::OAuth {
            access: "expired-access".into(),
            refresh: Some("stored-refresh".into()),
            expires: Some(1),
            account_id: Some("stored-account".into()),
        },
    );
    crate::auth::write_auth(&paths, &auth).unwrap();

    let mut config = base_config(paths.clone(), OPENAI_CODEX_PROVIDER, "gpt-5.5");
    config.auth = None;
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let calls_for_exchange = std::sync::Arc::clone(&calls);
    let mut options = ProviderRunOptions {
        subagent_controls: None,
        settings: Some(Settings::default()),
        prompt: "hello",
        session: None,
        cwd: temp.path(),
        output_sink: None,
        selected_primary_agent: None,
        cancellation: None,
        session_title_notifier: None,
        herdr_reporter: None,
        invocation_mode: InvocationMode::Print,
        disabled_tools: None,
        disabled_subagent_profiles: None,
        subagent_profile_discovery: None,
        mcp: None,
    };
    let prepared = preparation::prepare_with_codex_exchange(
        &config,
        &[],
        &SkillDiscovery::default(),
        &mut options,
        crate::cancellation::AgentCancellation::default(),
        |refresh| {
            calls_for_exchange.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            assert_eq!(refresh, "stored-refresh");
            Ok(crate::auth::NormalizedToken {
                access: "refreshed-access".into(),
                refresh: None,
                expires: None,
                account_id: "refreshed-account".into(),
            })
        },
    )
    .unwrap();

    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(
        prepared.active_config.auth,
        Some(ProviderCredential::OAuth {
            access: "refreshed-access".into(),
            account_id: Some("refreshed-account".into()),
        })
    );
    assert!(prepared.provider.requested_service_tier().is_none());
    let stored = crate::auth::read_auth(&paths).unwrap();
    let Some(crate::auth::AuthProviderRecord::OAuth {
        access,
        refresh,
        expires,
        account_id,
    }) = stored.providers.get(OPENAI_CODEX_PROVIDER)
    else {
        panic!("missing codex oauth record")
    };
    assert_eq!(access, "refreshed-access");
    assert_eq!(refresh.as_deref(), Some("stored-refresh"));
    assert_eq!(*expires, None);
    assert_eq!(account_id.as_deref(), Some("refreshed-account"));
}

#[test]
fn prepared_agent_leaves_existing_disk_context_cache_untouched() {
    struct ReplyProvider;
    impl crate::providers::Provider for ReplyProvider {
        fn stream_cancellable(
            &self,
            _request: crate::providers::ProviderRequest,
            _cancellation: &crate::cancellation::AgentCancellation,
            on_event: &mut dyn FnMut(crate::providers::ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            on_event(crate::providers::ProviderEvent::TextDelta("reply".into()))?;
            on_event(crate::providers::ProviderEvent::Done)
        }
    }

    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let mut auth = crate::auth::Auth::default();
    auth.providers.insert(
        OPENAI_CODEX_PROVIDER.to_string(),
        crate::auth::AuthProviderRecord::OAuth {
            access: "test-access".into(),
            refresh: None,
            expires: Some(4102444800),
            account_id: Some("test-account".into()),
        },
    );
    crate::auth::write_auth(&paths, &auth).unwrap();
    std::fs::create_dir_all(&paths.cache).unwrap();
    let legacy_snapshot = paths.cache.join(format!("{}.json", "a".repeat(64)));
    let original = b"legacy diagnostic snapshot: leave unchanged";
    std::fs::write(&legacy_snapshot, original).unwrap();
    let config = base_config(paths.clone(), OPENAI_CODEX_PROVIDER, "gpt-5.5");
    let session = crate::sessions::SessionManager::new(paths.sessions.clone())
        .create()
        .unwrap();
    let mut options = ProviderRunOptions {
        subagent_controls: None,
        settings: Some(Settings::default()),
        prompt: "first",
        session: Some(&session),
        cwd: temp.path(),
        output_sink: None,
        selected_primary_agent: None,
        cancellation: None,
        session_title_notifier: None,
        herdr_reporter: None,
        invocation_mode: InvocationMode::Print,
        disabled_tools: None,
        disabled_subagent_profiles: None,
        subagent_profile_discovery: None,
        mcp: None,
    };
    let prepared = preparation::prepare(
        &config,
        &[],
        &SkillDiscovery::default(),
        &mut options,
        crate::cancellation::AgentCancellation::default(),
    )
    .unwrap();
    for prompt in ["first", "second with more history"] {
        prepared
            .parent_agent_for_provider
            .run_print_with_tools(&ReplyProvider, prompt, None, Some(&session), temp.path())
            .unwrap();
    }
    let events = session.read_events().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "user_input")
            .count(),
        2
    );
    assert!(
        !events
            .iter()
            .any(|event| event.event_type == "context_cache")
    );
    assert_eq!(std::fs::read(&legacy_snapshot).unwrap(), original);
    let cache_files = std::fs::read_dir(&paths.cache)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(cache_files, vec![legacy_snapshot]);
}
