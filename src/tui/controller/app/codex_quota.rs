use crate::auth;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::MissionControlApp;
use crate::auth::CredentialReadiness;
use crate::config::McPaths;
use crate::providers::codex_usage::{
    AccountCodexUsage, CodexAccountIdentity, CodexUsage, load_codex_usage,
};
use crate::tui::TuiEvent;
use crate::tui::state::MissionControlState;
use crate::tui::usage::{UsageLoadResult, usage_report};

const REFRESH_INTERVAL: Duration = Duration::from_secs(300);
const CONNECTION_CHECK_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct CodexQuotaRefresh {
    worker: Option<JoinHandle<QuotaCheck>>,
    account: Option<CodexAccountIdentity>,
    last_attempt: Option<Instant>,
    usage: Option<CodexUsage>,
    last_label_update: Option<Instant>,
    last_check: Option<Instant>,
    modal_requested: bool,
    discard_pending: bool,
}

struct QuotaCheck {
    account: Option<CodexAccountIdentity>,
    result: Option<UsageLoadResult>,
    usage: Option<CodexUsage>,
    attempted_at: Option<Instant>,
}

impl CodexQuotaRefresh {
    pub(super) fn request_modal_refresh(&mut self) {
        self.modal_requested = true;
    }

    pub(super) fn invalidate(&mut self) {
        self.account = None;
        self.last_check = None;
        self.last_attempt = None;
        self.usage = None;
        self.last_label_update = None;
        self.discard_pending = self.worker.is_some();
    }

    pub(super) fn cleanup(&mut self) -> Option<String> {
        let worker = self.worker.take()?;
        // Like decorative startup, this worker owns only cloned paths/data and a
        // wake sender. HTTP has its own timeout; it never owns terminal state.
        match crate::thread_join::join_with_timeout(worker, Duration::from_millis(50)) {
            Ok(Err(_)) => Some("Codex usage worker panicked".into()),
            _ => None,
        }
    }

    fn refresh_due(&self, now: Instant, activity: Option<Instant>) -> bool {
        self.worker.is_none()
            && self.account.is_some()
            && self
                .last_attempt
                .is_none_or(|last| now.duration_since(last) >= REFRESH_INTERVAL)
            && activity.is_some_and(|last| now.duration_since(last) < REFRESH_INTERVAL)
    }
}

impl MissionControlApp {
    pub(super) fn poll_codex_quota(
        &mut self,
        state: &mut MissionControlState,
        now: Instant,
    ) -> bool {
        if state.running_prompt.is_some() {
            state.last_agent_activity = Some(now);
        }
        let mut changed = false;
        if self
            .codex_quota
            .worker
            .as_ref()
            .is_some_and(|worker| worker.is_finished())
        {
            let result = self
                .codex_quota
                .worker
                .take()
                .expect("finished worker")
                .join();
            if self.codex_quota.discard_pending {
                self.codex_quota.discard_pending = false;
            } else {
                let check = result.unwrap_or_else(|_| QuotaCheck {
                    account: self.codex_quota.account,
                    result: Some(UsageLoadResult::Error("Codex usage worker failed".into())),
                    usage: None,
                    attempted_at: Some(now),
                });
                changed = self.apply_codex_quota_check(state, check);
            }
        }
        if self.codex_quota.usage.is_some()
            && self
                .codex_quota
                .last_label_update
                .is_none_or(|last| now.duration_since(last) >= Duration::from_secs(1))
        {
            self.codex_quota.last_label_update = Some(now);
            let label = self
                .codex_quota
                .usage
                .as_ref()
                .and_then(|usage| codex_quota_label(usage, chrono::Utc::now()));
            if label != state.codex_quota_label {
                state.codex_quota_label = label;
                changed = true;
            }
        }
        let refresh_due = self.codex_quota.refresh_due(now, state.last_agent_activity);
        let check_due = self
            .codex_quota
            .last_check
            .is_none_or(|last| now.duration_since(last) >= CONNECTION_CHECK_INTERVAL);
        if self.codex_quota.worker.is_none()
            && (check_due || refresh_due || self.codex_quota.modal_requested)
        {
            let paths = self.config.paths.clone();
            let account = self.codex_quota.account;
            let force = self.codex_quota.modal_requested;
            let sender = self.events.clone();
            self.codex_quota.last_check = Some(now);
            self.codex_quota.worker = Some(std::thread::spawn(move || {
                let check = check_codex_quota(&paths, account, refresh_due || force, force);
                // The join result is authoritative even if this wake is dropped.
                let _ = sender.try_send(TuiEvent::WorkerOutcomeReady);
                check
            }));
        }
        changed
    }

    fn apply_codex_quota_check(
        &mut self,
        state: &mut MissionControlState,
        check: QuotaCheck,
    ) -> bool {
        let connection_changed = self.codex_quota.account != check.account;
        self.codex_quota.account = check.account;
        if connection_changed {
            self.codex_quota.usage = None;
            if check.account.is_none() {
                self.codex_quota.last_attempt = None;
            }
            state.codex_quota_label = None;
        }
        if let Some(attempted_at) = check.attempted_at {
            self.codex_quota.last_attempt = Some(attempted_at);
        }
        let has_result = check.result.is_some();
        if has_result || check.account.is_none() {
            self.codex_quota.usage = check.usage;
            state.codex_quota_label = self
                .codex_quota
                .usage
                .as_ref()
                .and_then(|usage| codex_quota_label(usage, chrono::Utc::now()));
            self.codex_quota.last_label_update = Some(Instant::now());
        }
        if let Some(result) = check.result
            && self.codex_quota.modal_requested
        {
            self.codex_quota.modal_requested = false;
            if let Some(request_id) = state.pending_usage_request_id {
                let mut drain = super::super::DrainResult::default();
                super::super::apply_tui_event_to_state(
                    state,
                    TuiEvent::UsageLoaded { request_id, result },
                    &mut drain,
                );
            }
        }
        connection_changed || has_result
    }
}

fn connected_account(paths: &McPaths) -> Option<CodexAccountIdentity> {
    let store = auth::read_auth_store(paths).ok()?;
    let provider = crate::providers::OPENAI_CODEX_PROVIDER;
    let readiness = auth::classify_provider_auth_record(
        provider,
        store.auth().providers.get(provider),
        chrono::Utc::now().timestamp(),
    );
    if !matches!(
        readiness,
        CredentialReadiness::Ready | CredentialReadiness::Refreshable
    ) {
        return None;
    }
    let auth::AuthProviderRecord::OAuth {
        access, account_id, ..
    } = store.auth().providers.get(provider)?
    else {
        return None;
    };
    CodexAccountIdentity::from_oauth(access, account_id.as_deref())
}

fn check_codex_quota(
    paths: &McPaths,
    previous_account: Option<CodexAccountIdentity>,
    refresh: bool,
    manual: bool,
) -> QuotaCheck {
    check_codex_quota_with_loader(paths, previous_account, refresh, manual, load_codex_usage)
}

fn check_codex_quota_with_loader(
    paths: &McPaths,
    previous_account: Option<CodexAccountIdentity>,
    refresh: bool,
    manual: bool,
    load: impl FnOnce(&McPaths) -> Result<AccountCodexUsage, String>,
) -> QuotaCheck {
    let account = connected_account(paths);
    let mut check = QuotaCheck {
        account,
        result: None,
        usage: None,
        attempted_at: None,
    };
    if account.is_none() {
        if manual {
            check.result = Some(UsageLoadResult::Error(
                "Connect openai-codex with /login first".into(),
            ));
        }
        return check;
    }
    // A credential rotation must not bypass the five-minute activity gate.
    // Initial connection (or an explicit UI reconnect) has no previous account.
    if !refresh && previous_account.is_some() {
        return check;
    }
    check.attempted_at = Some(Instant::now());
    let usage = load(paths);
    // Compare against the account used by the final request, not the token revision
    // before HTTP: this request may have refreshed its own credentials.
    check.account = connected_account(paths);
    if check.account.is_none()
        || usage
            .as_ref()
            .is_ok_and(|usage| Some(usage.account) != check.account)
    {
        check.result = Some(UsageLoadResult::Error(
            "Codex connection changed; retry /usage".into(),
        ));
        return check;
    }
    check.result = Some(match usage {
        Ok(usage) => {
            check.usage = Some(usage.usage.clone());
            UsageLoadResult::Loaded(usage_report(usage.usage))
        }
        Err(error) => UsageLoadResult::Error(error),
    });
    check
}

fn codex_quota_label(usage: &CodexUsage, now: chrono::DateTime<chrono::Utc>) -> Option<String> {
    let weekly = usage
        .plan
        .as_deref()
        .is_some_and(|plan| plan.eq_ignore_ascii_case("pro"));
    let seconds = if weekly { 604_800 } else { 18_000 };
    let window = usage
        .windows
        .iter()
        .find(|window| window.limit_window_seconds == Some(seconds))
        .or_else(|| usage.windows.first())?;
    let weekly = window.limit_window_seconds == Some(604_800);
    let suffix = match window.limit_window_seconds {
        Some(604_800) => "w",
        Some(18_000) => "5h",
        _ => window.label.as_str(),
    };
    let reset = window
        .reset_at
        .and_then(|timestamp| chrono::DateTime::from_timestamp(timestamp, 0))
        .map(|reset| reset.signed_duration_since(now).num_seconds())
        .filter(|&seconds| seconds > 0)
        .map(|seconds| {
            let minutes = seconds.saturating_add(59) / 60;
            if weekly {
                format!(
                    "{}d{}h{}m",
                    minutes / 1_440,
                    minutes / 60 % 24,
                    minutes % 60
                )
            } else if minutes < 60 {
                format!("{minutes}m")
            } else {
                format!("{}h{}m", minutes / 60, minutes % 60)
            }
        });
    Some(format!(
        "Codex {:.0}/100%({})",
        window.used_percent,
        reset.as_deref().unwrap_or(suffix)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::codex_usage::CodexUsageWindow;

    fn test_account() -> Option<CodexAccountIdentity> {
        CodexAccountIdentity::from_oauth("test-token", Some("test-account"))
    }

    fn store_account(paths: &McPaths, account_id: &str, access: &str) {
        auth::persist_codex_token(
            paths,
            auth::NormalizedToken {
                access: access.into(),
                refresh: Some("test-refresh".into()),
                expires: Some(chrono::Utc::now().timestamp() + 3600),
                account_id: account_id.into(),
            },
        )
        .unwrap();
    }

    #[test]
    fn own_refresh_is_accepted_but_account_switch_or_logout_during_http_is_rejected() {
        for connected in [Some("test-account"), Some("other-account"), None] {
            let temp = tempfile::TempDir::new().unwrap();
            let paths = McPaths::from_root(temp.path().join("mc"));
            store_account(&paths, "test-account", "old-token");
            let check =
                check_codex_quota_with_loader(&paths, test_account(), true, true, |paths| {
                    // The successful request uses this refreshed account.
                    store_account(paths, "test-account", "refreshed-token");
                    let account = connected_account(paths).unwrap();
                    if let Some(connected) = connected {
                        store_account(paths, connected, "another-token");
                    } else {
                        auth::write_auth(paths, &auth::Auth::default()).unwrap();
                    }
                    Ok(AccountCodexUsage {
                        account,
                        usage: CodexUsage {
                            plan: Some("plus".into()),
                            windows: vec![CodexUsageWindow {
                                label: "5h".into(),
                                limit_window_seconds: Some(18_000),
                                used_percent: 12.0,
                                reset_at: None,
                            }],
                        },
                    })
                });
            if connected == Some("test-account") {
                assert!(matches!(check.result, Some(UsageLoadResult::Loaded(_))));
                assert_eq!(
                    check
                        .usage
                        .as_ref()
                        .and_then(|usage| codex_quota_label(usage, chrono::Utc::now()))
                        .as_deref(),
                    Some("Codex 12/100%(5h)")
                );
            } else {
                assert!(matches!(check.result, Some(UsageLoadResult::Error(_))));
                assert!(check.usage.is_none());
            }
        }
    }

    #[test]
    fn same_account_rotation_preserves_quota_without_bypassing_activity_gate() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = crossbeam_channel::bounded(1);
        let mut app = super::super::tests::test_app(&temp, sender);
        store_account(&app.config.paths, "test-account", "old-token");
        let now = Instant::now();
        app.codex_quota.account = connected_account(&app.config.paths);
        store_account(&app.config.paths, "test-account", "rotated-token");
        let check = check_codex_quota(&app.config.paths, app.codex_quota.account, false, false);
        app.codex_quota.last_attempt = Some(now);
        let mut state = MissionControlState {
            codex_quota_label: Some("Codex 9/100%(5h)".into()),
            ..Default::default()
        };
        assert!(!app.apply_codex_quota_check(&mut state, check));
        assert_eq!(state.codex_quota_label.as_deref(), Some("Codex 9/100%(5h)"));
        assert!(!app.codex_quota.refresh_due(now, Some(now)));
        let later = now + REFRESH_INTERVAL;
        assert!(!app.codex_quota.refresh_due(later, None));
        assert!(app.codex_quota.refresh_due(later, Some(later)));
        store_account(&app.config.paths, "other-account", "switched-token");
        let check = check_codex_quota(&app.config.paths, app.codex_quota.account, false, false);
        assert!(app.apply_codex_quota_check(&mut state, check));
        assert!(state.codex_quota_label.is_none());
    }

    #[test]
    fn diagnostics_do_not_count_as_agent_activity_but_live_output_does() {
        use crate::output::OutputEvent;
        let mut state = MissionControlState::default();
        let mut drain = super::super::super::DrainResult::default();
        super::super::super::apply_tui_event_to_state(
            &mut state,
            TuiEvent::Output(OutputEvent::Diagnostic {
                level: "info".into(),
                message: "background notice".into(),
            }),
            &mut drain,
        );
        assert!(state.last_agent_activity.is_none());
        super::super::super::apply_tui_event_to_state(
            &mut state,
            TuiEvent::Output(OutputEvent::AssistantDelta {
                text: "working".into(),
            }),
            &mut drain,
        );
        assert!(state.last_agent_activity.is_some());
    }

    #[test]
    fn failed_refresh_hides_previous_quota_and_completes_waiting_modal() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = crossbeam_channel::bounded(1);
        let mut app = super::super::tests::test_app(&temp, sender);
        let mut state = MissionControlState {
            codex_quota_label: Some("Codex 9/100%(5h)".into()),
            ..Default::default()
        };
        app.open_usage_modal(&mut state);
        app.codex_quota.usage = Some(CodexUsage {
            plan: Some("plus".into()),
            windows: vec![CodexUsageWindow {
                label: "5h".into(),
                limit_window_seconds: Some(18_000),
                used_percent: 9.0,
                reset_at: Some(chrono::Utc::now().timestamp() + 3_600),
            }],
        });
        app.codex_quota.account = test_account();
        let now = Instant::now();
        assert!(app.apply_codex_quota_check(
            &mut state,
            QuotaCheck {
                account: test_account(),
                result: Some(UsageLoadResult::Error("offline".into())),
                usage: None,
                attempted_at: Some(now),
            }
        ));
        assert!(app.codex_quota.usage.is_none());
        assert!(state.codex_quota_label.is_none());
        assert!(state.pending_usage_request_id.is_none());
        assert_eq!(state.status, "failed to load provider usage");
        assert!(!app.codex_quota.modal_requested);
        assert!(!app.codex_quota.refresh_due(now, Some(now)));
    }

    #[test]
    fn disconnected_auth_hides_quota_without_http_and_manual_usage_explains_login() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let check = check_codex_quota(&paths, test_account(), true, false);
        assert!(check.account.is_none());
        assert!(check.attempted_at.is_none());
        let check = check_codex_quota(&paths, None, true, true);
        assert!(matches!(check.result, Some(UsageLoadResult::Error(_))));
        assert!(check.attempted_at.is_none());
    }

    #[test]
    fn in_flight_usage_is_shared_and_retained_without_wake_delivery() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = crossbeam_channel::bounded(1);
        drop(receiver);
        let mut app = super::super::tests::test_app(&temp, sender);
        let mut state = MissionControlState::default();
        let now = Instant::now();
        app.codex_quota.last_check = Some(now);
        app.codex_quota.worker = Some(std::thread::spawn(move || {
            let usage = CodexUsage {
                plan: None,
                windows: vec![CodexUsageWindow {
                    label: "5h".into(),
                    limit_window_seconds: Some(18_000),
                    used_percent: 12.0,
                    reset_at: None,
                }],
            };
            QuotaCheck {
                account: test_account(),
                result: Some(UsageLoadResult::Loaded(usage_report(usage.clone()))),
                usage: Some(usage),
                attempted_at: Some(now),
            }
        }));
        app.open_usage_modal(&mut state);
        app.open_usage_modal(&mut state);
        while !app.codex_quota.worker.as_ref().unwrap().is_finished() {
            assert!(now.elapsed() < Duration::from_secs(2));
            std::thread::yield_now();
        }
        assert!(app.poll_codex_quota(&mut state, now));
        assert_eq!(
            state.codex_quota_label.as_deref(),
            Some("Codex 12/100%(5h)")
        );
        assert!(state.pending_usage_request_id.is_none());
        assert!(app.codex_quota.worker.is_none());
    }

    #[test]
    fn quota_uses_plan_and_duration_not_position_or_label() {
        let mut usage = CodexUsage {
            plan: Some("pro".into()),
            windows: vec![
                CodexUsageWindow {
                    label: "misleading".into(),
                    limit_window_seconds: Some(604_800),
                    used_percent: 72.0,
                    reset_at: None,
                },
                CodexUsageWindow {
                    label: "Weekly".into(),
                    limit_window_seconds: Some(18_000),
                    used_percent: 13.0,
                    reset_at: None,
                },
            ],
        };
        assert_eq!(
            codex_quota_label(&usage, chrono::Utc::now()).as_deref(),
            Some("Codex 72/100%(w)")
        );
        for plan in [Some("plus"), Some("free"), Some("unknown"), None] {
            usage.plan = plan.map(str::to_owned);
            assert_eq!(
                codex_quota_label(&usage, chrono::Utc::now()).as_deref(),
                Some("Codex 13/100%(5h)")
            );
        }
        usage.windows.pop();
        assert_eq!(
            codex_quota_label(&usage, chrono::Utc::now()).as_deref(),
            Some("Codex 72/100%(w)")
        );
        usage.plan = Some("pro".into());
        usage.windows[0].limit_window_seconds = Some(18_000);
        assert_eq!(
            codex_quota_label(&usage, chrono::Utc::now()).as_deref(),
            Some("Codex 72/100%(5h)")
        );
        usage.windows[0].limit_window_seconds = None;
        usage.windows[0].label = "Primary".into();
        assert_eq!(
            codex_quota_label(&usage, chrono::Utc::now()).as_deref(),
            Some("Codex 72/100%(Primary)")
        );
        usage.windows.clear();
        assert_eq!(codex_quota_label(&usage, chrono::Utc::now()), None);
    }

    #[test]
    fn quota_shows_five_hour_and_weekly_reset_countdowns() {
        let now = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let mut usage = CodexUsage {
            plan: Some("plus".into()),
            windows: vec![
                CodexUsageWindow {
                    label: "Weekly".into(),
                    limit_window_seconds: Some(604_800),
                    used_percent: 72.0,
                    reset_at: Some(now.timestamp() + 2 * 86_400 + 14 * 3_600 + 12 * 60),
                },
                CodexUsageWindow {
                    label: "5h".into(),
                    limit_window_seconds: Some(18_000),
                    used_percent: 38.0,
                    reset_at: Some(now.timestamp() + 2 * 3_600 + 12 * 60),
                },
            ],
        };
        assert_eq!(
            codex_quota_label(&usage, now).as_deref(),
            Some("Codex 38/100%(2h12m)")
        );
        usage.plan = Some("pro".into());
        assert_eq!(
            codex_quota_label(&usage, now).as_deref(),
            Some("Codex 72/100%(2d14h12m)")
        );
        assert_eq!(
            codex_quota_label(&usage, now + chrono::Duration::minutes(1)).as_deref(),
            Some("Codex 72/100%(2d14h11m)")
        );
        usage.windows[0].reset_at = Some(now.timestamp() - 1);
        assert_eq!(
            codex_quota_label(&usage, now).as_deref(),
            Some("Codex 72/100%(w)")
        );
        usage.plan = Some("plus".into());
        usage.windows[1].reset_at = None;
        assert_eq!(
            codex_quota_label(&usage, now).as_deref(),
            Some("Codex 38/100%(5h)")
        );
    }

    #[test]
    fn cached_codex_reset_countdown_updates_prompt_without_fetching_usage() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = crossbeam_channel::bounded(1);
        let mut app = super::super::tests::test_app(&temp, sender);
        let now = Instant::now();
        app.codex_quota.account = test_account();
        app.codex_quota.last_attempt = Some(now);
        app.codex_quota.last_check = Some(now);
        app.codex_quota.last_label_update = Some(now - Duration::from_secs(2));
        app.codex_quota.usage = Some(CodexUsage {
            plan: Some("pro".into()),
            windows: vec![CodexUsageWindow {
                label: "Weekly".into(),
                limit_window_seconds: Some(604_800),
                used_percent: 38.0,
                reset_at: Some(
                    (chrono::Utc::now()
                        + chrono::Duration::days(2)
                        + chrono::Duration::hours(14)
                        + chrono::Duration::minutes(12)
                        + chrono::Duration::seconds(30))
                    .timestamp(),
                ),
            }],
        });
        let mut state = MissionControlState {
            codex_quota_label: Some("Codex 38/100%(w)".into()),
            ..Default::default()
        };
        assert!(app.poll_codex_quota(&mut state, now));
        assert_eq!(
            state.codex_quota_label.as_deref(),
            Some("Codex 38/100%(2d14h13m)")
        );
        assert!(!app.poll_codex_quota(&mut state, now + Duration::from_millis(500)));
        assert!(app.codex_quota.worker.is_none());
    }

    #[test]
    fn refresh_requires_recent_agent_activity_and_five_minutes_without_inflight_work() {
        let start = Instant::now();
        let mut refresh = CodexQuotaRefresh {
            account: test_account(),
            last_attempt: Some(start),
            ..Default::default()
        };
        let due = start + REFRESH_INTERVAL;
        assert!(!refresh.refresh_due(start + Duration::from_secs(299), Some(start)));
        assert!(!refresh.refresh_due(due, None));
        assert!(!refresh.refresh_due(due, Some(start)));
        assert!(refresh.refresh_due(due, Some(due)));
        refresh.worker = Some(std::thread::spawn(|| QuotaCheck {
            account: None,
            result: None,
            usage: None,
            attempted_at: None,
        }));
        assert!(!refresh.refresh_due(due, Some(due)));
        refresh.worker.take().unwrap().join().unwrap();
        refresh.invalidate();
        assert!(!refresh.refresh_due(due, Some(due)));
    }
}
