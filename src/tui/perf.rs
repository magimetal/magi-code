#[cfg(any(test, debug_assertions))]
mod active {
    use std::{
        cell::{Cell, RefCell},
        env,
        time::Instant,
    };

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub(crate) struct TuiPerfSnapshot {
        pub(crate) frame: u64,
        pub(crate) last_drain_us: u64,
        pub(crate) max_drain_us: u64,
        pub(crate) last_draw_us: u64,
        pub(crate) max_draw_us: u64,
        pub(crate) last_prompt_edit_to_draw_us: u64,
        /// Mouse-scroll batches applied since the previous successful draw.
        pub(crate) scroll_batches: u64,
        pub(crate) scroll_input_backlog: usize,
        /// Earliest applied batch through successful terminal draw; not display latency.
        pub(crate) scroll_apply_to_draw_us: Option<u64>,
        pub(crate) projected_cards: usize,
        pub(crate) backlog_before_drain: usize,
        pub(crate) backlog_after_drain: usize,
        pub(crate) backlog_before_draw: usize,
    }

    #[derive(Debug, Default)]
    pub(crate) struct TuiPerfCounters {
        enabled: Cell<bool>,
        frame: Cell<u64>,
        last_drain_us: Cell<u64>,
        max_drain_us: Cell<u64>,
        last_draw_us: Cell<u64>,
        max_draw_us: Cell<u64>,
        last_prompt_edit_to_draw_us: Cell<u64>,
        pending_scroll_started: Cell<Option<Instant>>,
        pending_scroll_batches: Cell<u64>,
        pending_scroll_input_backlog: Cell<usize>,
        projected_cards: Cell<usize>,
        backlog_before_drain: Cell<usize>,
        backlog_after_drain: Cell<usize>,
        backlog_before_draw: Cell<usize>,
        latest_snapshot: RefCell<Option<TuiPerfSnapshot>>,
    }

    impl TuiPerfCounters {
        pub(crate) fn from_env() -> Self {
            Self::with_enabled(env_enabled())
        }

        pub(crate) fn with_enabled(enabled: bool) -> Self {
            Self {
                enabled: Cell::new(enabled),
                ..Default::default()
            }
        }

        pub(crate) fn enabled(&self) -> bool {
            self.enabled.get()
        }

        pub(crate) fn set_backlog_before_drain(&self, backlog: usize) {
            if self.enabled() {
                self.backlog_before_drain.set(backlog);
            }
        }

        pub(crate) fn set_backlog_after_drain(&self, backlog: usize) {
            if self.enabled() {
                self.backlog_after_drain.set(backlog);
            }
        }

        pub(crate) fn set_backlog_before_draw(&self, backlog: usize) {
            if self.enabled() {
                self.backlog_before_draw.set(backlog);
            }
        }

        pub(crate) fn record_drain_us(&self, elapsed_us: u64) {
            if !self.enabled() {
                return;
            }
            self.last_drain_us.set(elapsed_us);
            self.max_drain_us
                .set(self.max_drain_us.get().max(elapsed_us));
        }

        pub(crate) fn reset_projected_cards(&self) {
            if self.enabled() {
                self.projected_cards.set(0);
            }
        }

        pub(crate) fn increment_projected_cards(&self) {
            if self.enabled() {
                self.projected_cards
                    .set(self.projected_cards.get().saturating_add(1));
            }
        }

        /// Called only for changed mouse-scroll commands. Input events have no capture
        /// timestamp, so queue depth is recorded rather than claiming queue latency.
        pub(crate) fn record_scroll_applied(&self, started: Instant, input_backlog: usize) {
            if !self.enabled() {
                return;
            }
            self.pending_scroll_started.set(Some(
                self.pending_scroll_started
                    .get()
                    .map_or(started, |first| first.min(started)),
            ));
            self.pending_scroll_batches
                .set(self.pending_scroll_batches.get().saturating_add(1));
            self.pending_scroll_input_backlog
                .set(self.pending_scroll_input_backlog.get().max(input_backlog));
        }

        pub(crate) fn record_draw_us(&self, elapsed_us: u64) {
            if !self.enabled() {
                return;
            }
            self.last_draw_us.set(elapsed_us);
            self.max_draw_us.set(self.max_draw_us.get().max(elapsed_us));
            self.frame.set(self.frame.get().saturating_add(1));
            let snapshot = TuiPerfSnapshot {
                frame: self.frame.get(),
                last_drain_us: self.last_drain_us.get(),
                max_drain_us: self.max_drain_us.get(),
                last_draw_us: self.last_draw_us.get(),
                max_draw_us: self.max_draw_us.get(),
                last_prompt_edit_to_draw_us: self.last_prompt_edit_to_draw_us.get(),
                scroll_batches: self.pending_scroll_batches.replace(0),
                scroll_input_backlog: self.pending_scroll_input_backlog.replace(0),
                scroll_apply_to_draw_us: self
                    .pending_scroll_started
                    .take()
                    .map(|started| started.elapsed().as_micros().min(u64::MAX as u128) as u64),
                projected_cards: self.projected_cards.get(),
                backlog_before_drain: self.backlog_before_drain.get(),
                backlog_after_drain: self.backlog_after_drain.get(),
                backlog_before_draw: self.backlog_before_draw.get(),
            };
            *self.latest_snapshot.borrow_mut() = Some(snapshot);
        }
        pub(crate) fn record_prompt_edit_to_draw_us(&self, elapsed_us: u64) {
            if !self.enabled() {
                return;
            }
            self.last_prompt_edit_to_draw_us.set(elapsed_us);
            if let Some(snapshot) = self.latest_snapshot.borrow_mut().as_mut() {
                snapshot.last_prompt_edit_to_draw_us = elapsed_us;
            }
        }

        pub(crate) fn latest_snapshot(&self) -> Option<TuiPerfSnapshot> {
            *self.latest_snapshot.borrow()
        }

        pub(crate) fn footer_text(&self) -> Option<String> {
            let snapshot = self.latest_snapshot()?;
            // Keep scroll measurements visible even when the debug footer is clipped.
            let scroll = snapshot
                .scroll_apply_to_draw_us
                .map_or_else(String::new, |us| {
                    format!(
                        "scroll->draw {:.1}ms batches {} input-backlog {} | ",
                        micros_to_millis(us),
                        snapshot.scroll_batches,
                        snapshot.scroll_input_backlog,
                    )
                });
            Some(format!(
                "{scroll}perf drain {:.1}/{:.1}ms draw {:.1}/{:.1}ms cards {} backlog {}/{}/{} edit->draw {:.1}ms",
                micros_to_millis(snapshot.last_drain_us),
                micros_to_millis(snapshot.max_drain_us),
                micros_to_millis(snapshot.last_draw_us),
                micros_to_millis(snapshot.max_draw_us),
                snapshot.projected_cards,
                snapshot.backlog_before_drain,
                snapshot.backlog_after_drain,
                snapshot.backlog_before_draw,
                micros_to_millis(snapshot.last_prompt_edit_to_draw_us),
            ))
        }
    }

    fn micros_to_millis(value: u64) -> f64 {
        value as f64 / 1000.0
    }

    fn env_enabled() -> bool {
        env_flag_enabled("MAGI_TUI_PERF") || env_flag_enabled("MC_TUI_PERF")
    }

    fn env_flag_enabled(name: &str) -> bool {
        env::var_os(name).is_some_and(|value| value == "1")
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn tui_perf_disabled_does_not_update_counters() {
            let perf = TuiPerfCounters::default();
            perf.set_backlog_before_drain(9);
            perf.record_drain_us(100);
            perf.reset_projected_cards();
            perf.increment_projected_cards();
            perf.set_backlog_after_drain(3);
            perf.set_backlog_before_draw(2);
            perf.record_draw_us(200);
            perf.record_prompt_edit_to_draw_us(300);
            perf.record_scroll_applied(Instant::now(), 10);

            assert_eq!(perf.latest_snapshot(), None);
            assert_eq!(perf.footer_text(), None);
        }

        #[test]
        fn tui_perf_enabled_records_drain_draw_cards_backlog_and_prompt_latency() {
            let perf = TuiPerfCounters::with_enabled(true);
            perf.set_backlog_before_drain(5);
            perf.record_drain_us(400);
            perf.increment_projected_cards();
            perf.increment_projected_cards();
            perf.set_backlog_after_drain(2);
            perf.set_backlog_before_draw(1);
            perf.record_draw_us(2100);
            perf.record_prompt_edit_to_draw_us(15_700);

            let snapshot = perf.latest_snapshot().unwrap();
            assert_eq!(snapshot.frame, 1);
            assert_eq!(snapshot.last_drain_us, 400);
            assert_eq!(snapshot.max_drain_us, 400);
            assert_eq!(snapshot.last_draw_us, 2100);
            assert_eq!(snapshot.max_draw_us, 2100);
            assert_eq!(snapshot.last_prompt_edit_to_draw_us, 15_700);
            assert_eq!(snapshot.projected_cards, 2);
            assert_eq!(snapshot.backlog_before_drain, 5);
            assert_eq!(snapshot.backlog_after_drain, 2);
            assert_eq!(snapshot.backlog_before_draw, 1);
            assert!(perf.footer_text().unwrap().contains(
                "perf drain 0.4/0.4ms draw 2.1/2.1ms cards 2 backlog 5/2/1 edit->draw 15.7ms"
            ));
        }

        #[test]
        fn scroll_batches_are_combined_until_draw_and_not_repeated_on_idle_frames() {
            let perf = TuiPerfCounters::with_enabled(true);
            let first = Instant::now() - std::time::Duration::from_millis(10);
            perf.record_scroll_applied(first, 8);
            perf.record_scroll_applied(Instant::now(), 2);
            assert_eq!(perf.latest_snapshot(), None);
            perf.record_draw_us(100);
            let snapshot = perf.latest_snapshot().unwrap();
            assert_eq!(snapshot.scroll_batches, 2);
            assert_eq!(snapshot.scroll_input_backlog, 8);
            assert!(snapshot.scroll_apply_to_draw_us.unwrap() >= 10_000);
            perf.record_draw_us(100);
            let snapshot = perf.latest_snapshot().unwrap();
            assert_eq!(snapshot.scroll_batches, 0);
            assert_eq!(snapshot.scroll_input_backlog, 0);
            assert_eq!(snapshot.scroll_apply_to_draw_us, None);
        }

        #[test]
        fn tui_perf_env_reads_supported_flags() {
            let env = crate::test_support::env::env_lock();
            env.remove_var("MAGI_TUI_PERF");
            env.remove_var("MC_TUI_PERF");
            assert!(!TuiPerfCounters::from_env().enabled());
            env.set_var("MC_TUI_PERF", "1");
            assert!(TuiPerfCounters::from_env().enabled());
            env.remove_var("MC_TUI_PERF");
            env.set_var("MAGI_TUI_PERF", "1");
            assert!(TuiPerfCounters::from_env().enabled());
            env.remove_var("MAGI_TUI_PERF");
        }
    }
}

#[cfg(not(any(test, debug_assertions)))]
mod release {
    #[inline(always)]
    pub(crate) fn increment_projected_cards() {}
}

#[cfg(any(test, debug_assertions))]
pub(crate) use active::*;
#[cfg(not(any(test, debug_assertions)))]
pub(crate) use release::*;
