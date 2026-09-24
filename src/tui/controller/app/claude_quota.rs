use std::{
    thread::JoinHandle,
    time::{Duration, Instant},
};

use super::MissionControlApp;
use crate::{
    providers::claude_usage::{ClaudeUsage, connected_account, load_claude_usage, quota_label},
    tui::{TuiEvent, state::MissionControlState},
};

const REFRESH_INTERVAL: Duration = Duration::from_secs(300);
const CONNECTION_CHECK_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct ClaudeQuotaRefresh {
    worker: Option<JoinHandle<QuotaCheck>>,
    account: Option<[u8; 32]>,
    last_attempt: Option<Instant>,
    usage: Option<ClaudeUsage>,
    last_label_update: Option<Instant>,
    last_check: Option<Instant>,
    manual_refresh: bool,
}

struct QuotaCheck {
    account: Option<[u8; 32]>,
    usage: Option<ClaudeUsage>,
    attempted_at: Option<Instant>,
}

impl ClaudeQuotaRefresh {
    pub(super) fn request_refresh(&mut self) {
        self.manual_refresh = true;
    }

    pub(super) fn cleanup(&mut self) -> Option<String> {
        let worker = self.worker.take()?;
        let deadline = Instant::now() + Duration::from_millis(50);
        while !worker.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        if worker.is_finished() && worker.join().is_err() {
            return Some("Claude usage worker panicked".into());
        }
        None
    }
}

impl MissionControlApp {
    pub(super) fn poll_claude_quota(
        &mut self,
        state: &mut MissionControlState,
        now: Instant,
    ) -> bool {
        let quota = &mut self.claude_quota;
        let mut changed = false;
        if quota
            .worker
            .as_ref()
            .is_some_and(|worker| worker.is_finished())
        {
            let check = quota
                .worker
                .take()
                .expect("finished worker")
                .join()
                .unwrap_or(QuotaCheck {
                    account: None,
                    usage: None,
                    attempted_at: Some(now),
                });
            let old_label = state.claude_quota_label.clone();
            if quota.account != check.account {
                quota.account = check.account;
                quota.last_attempt = None;
                quota.usage = None;
                state.claude_quota_label = None;
            }
            if let Some(attempted_at) = check.attempted_at {
                quota.last_attempt = Some(attempted_at);
                quota.usage = check.usage;
            }
            state.claude_quota_label = quota
                .usage
                .as_ref()
                .and_then(|usage| quota_label(usage, chrono::Utc::now()));
            quota.last_label_update = Some(now);
            changed = old_label != state.claude_quota_label;
        }
        if quota.usage.is_some()
            && quota
                .last_label_update
                .is_none_or(|last| now.duration_since(last) >= Duration::from_secs(1))
        {
            quota.last_label_update = Some(now);
            let label = quota_label(
                quota.usage.as_ref().expect("checked usage"),
                chrono::Utc::now(),
            );
            if label != state.claude_quota_label {
                state.claude_quota_label = label;
                changed = true;
            }
        }
        let refresh_due = quota.account.is_some()
            && quota
                .last_attempt
                .is_none_or(|last| now.duration_since(last) >= REFRESH_INTERVAL)
            && state
                .last_agent_activity
                .is_some_and(|last| now.duration_since(last) < REFRESH_INTERVAL);
        let check_due = quota
            .last_check
            .is_none_or(|last| now.duration_since(last) >= CONNECTION_CHECK_INTERVAL);
        if quota.worker.is_none() && (check_due || refresh_due || quota.manual_refresh) {
            let previous = quota.account;
            let force = quota.manual_refresh || refresh_due;
            quota.manual_refresh = false;
            quota.last_check = Some(now);
            let sender = self.events.clone();
            quota.worker = Some(std::thread::spawn(move || {
                let account = connected_account();
                let mut check = QuotaCheck {
                    account,
                    usage: None,
                    attempted_at: None,
                };
                if account.is_some() && (force || previous.is_none()) {
                    check.attempted_at = Some(Instant::now());
                    let usage = load_claude_usage();
                    check.account = connected_account();
                    if check.account == account {
                        check.usage = usage.ok();
                    }
                }
                let _ = sender.try_send(TuiEvent::WorkerOutcomeReady);
                check
            }));
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_claude_reset_countdown_updates_prompt_without_fetching_usage() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = crossbeam_channel::bounded(1);
        let mut app = super::super::tests::test_app(&temp, sender);
        let now = Instant::now();
        app.claude_quota.account = Some([1; 32]);
        app.claude_quota.last_attempt = Some(now);
        app.claude_quota.last_check = Some(now);
        app.claude_quota.last_label_update = Some(now - Duration::from_secs(2));
        app.claude_quota.usage = Some(ClaudeUsage {
            five_hour: Some(crate::providers::claude_usage::ClaudeWindow {
                utilization: 94.0,
                resets_at: Some(
                    (chrono::Utc::now()
                        + chrono::Duration::minutes(65)
                        + chrono::Duration::seconds(30))
                    .to_rfc3339(),
                ),
            }),
            seven_day: None,
        });
        let mut state = MissionControlState {
            claude_quota_label: Some("Claude 94/100%(5h)".into()),
            ..Default::default()
        };
        assert!(app.poll_claude_quota(&mut state, now));
        assert_eq!(
            state.claude_quota_label.as_deref(),
            Some("Claude 94/100%(1h6m)")
        );
        assert!(!app.poll_claude_quota(&mut state, now + Duration::from_millis(500)));
        assert!(app.claude_quota.worker.is_none());
    }
}
