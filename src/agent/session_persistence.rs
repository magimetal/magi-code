use super::{AgentOutputSink, util::safe_error_message};
use crate::{
    output::OutputEvent,
    sessions::{
        Session, SessionAppendOutcome, SessionEventKind, SessionReadDiagnostic, TurnStatus,
        TurnStatusPayload, record_session_event,
    },
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::Path;

pub(super) struct SessionPersistence<'a> {
    session: Option<&'a Session>,
    cwd: &'a Path,
    warning_emitted: bool,
    metadata_warning_emitted: bool,
    incomplete_marker_attempted: bool,
    terminal_status_recorded: bool,
    task_scope: Option<std::sync::Arc<std::sync::Mutex<crate::sessions::task_scope::TaskScope>>>,
    pub(super) code_mode_parent: Option<String>,
    pub(super) code_mode_sequence: u64,
    pub(super) code_mode_audit: std::cell::RefCell<crate::code_mode::audit::CodeModeAudit>,
    code_mode_history_budget: std::cell::RefCell<crate::sessions::SessionAppendBudget>,
    display_history_budget: std::cell::RefCell<crate::sessions::SessionAppendBudget>,
}

impl<'a> SessionPersistence<'a> {
    pub(super) fn has_session(&self) -> bool {
        self.session.is_some()
    }
    pub(super) fn new(session: Option<&'a Session>, cwd: &'a Path) -> Self {
        Self {
            session,
            cwd,
            warning_emitted: false,
            metadata_warning_emitted: false,
            incomplete_marker_attempted: false,
            terminal_status_recorded: false,
            task_scope: None,
            code_mode_parent: None,
            code_mode_sequence: 0,
            code_mode_audit: Default::default(),
            code_mode_history_budget: std::cell::RefCell::new(
                crate::sessions::SessionAppendBudget {
                    remaining_bytes: crate::code_mode::limits::MAX_BATCH_HISTORY_BYTES,
                    max_session_bytes: crate::code_mode::limits::MAX_NESTED_SESSION_BYTES as u64,
                },
            ),
            display_history_budget: std::cell::RefCell::new(crate::sessions::SessionAppendBudget {
                remaining_bytes: 8 * 1024 * 1024,
                max_session_bytes: crate::context::REPLAY_JSONL_MAX_BYTES as u64,
            }),
        }
    }

    pub(super) fn with_task_scope(mut self, tools: Option<&crate::tools::ToolRuntime>) -> Self {
        self.task_scope = tools.and_then(|tools| tools.task_scope().cloned());
        self
    }

    pub(super) fn nested(&self, parent: &str) -> Self {
        let mut nested = Self::new(self.session, self.cwd);
        nested.code_mode_parent = Some(parent.to_owned());
        nested
    }

    pub(super) fn is_degraded(&self) -> bool {
        self.warning_emitted
    }

    pub(super) fn warn_once(
        &mut self,
        output_sink: &mut Option<&mut dyn AgentOutputSink>,
        error: &anyhow::Error,
    ) -> anyhow::Result<()> {
        if !self.incomplete_marker_attempted {
            self.incomplete_marker_attempted = true;
            let _ = record_session_event(
                self.session,
                self.cwd,
                SessionEventKind::TurnStatus,
                TurnStatusPayload::new(TurnStatus::Incomplete, None).into_value()?,
            );
        }
        if self.warning_emitted {
            return Ok(());
        }
        self.warning_emitted = true;
        if let Some(sink) = output_sink.as_deref_mut() {
            sink.persistence_degraded();
            sink.output_event(OutputEvent::Diagnostic {
                level: "warning".to_string(),
                message: format!(
                    "session persistence failed; future resume may be incomplete: {}",
                    safe_error_message(error)
                ),
            })?;
        }
        Ok(())
    }

    pub(super) fn try_record(
        &mut self,
        kind: SessionEventKind,
        payload: Value,
        output_sink: &mut Option<&mut dyn AgentOutputSink>,
    ) -> anyhow::Result<()> {
        if self.code_mode_parent.is_some() {
            return self.record_required(kind, payload);
        }
        match record_session_event(self.session, self.cwd, kind, payload) {
            Ok(SessionAppendOutcome::Durable) => {}
            Ok(SessionAppendOutcome::DurableJsonlMetadataUpdateFailed(error)) => {
                if !self.metadata_warning_emitted {
                    self.metadata_warning_emitted = true;
                    if let Some(sink) = output_sink.as_deref_mut() {
                        sink.output_event(OutputEvent::Diagnostic {
                            level: "error".to_string(),
                            message: format!(
                                "Session metadata update failed: {error}. Session events remain saved. Start a new session; if this repeats, check session-directory permissions and free disk space."
                            ),
                        })?;
                    }
                }
            }
            Err(error) => self.warn_once(output_sink, &error)?,
        }
        Ok(())
    }

    pub(super) fn record_terminal_status(
        &mut self,
        status: TurnStatus,
        assistant_text: &str,
        output_sink: &mut Option<&mut dyn AgentOutputSink>,
    ) -> anyhow::Result<()> {
        self.record_terminal_status_with_error(status, assistant_text, None, output_sink)
    }

    pub(super) fn record_terminal_status_with_error(
        &mut self,
        status: TurnStatus,
        assistant_text: &str,
        error: Option<&anyhow::Error>,
        output_sink: &mut Option<&mut dyn AgentOutputSink>,
    ) -> anyhow::Result<()> {
        if self.terminal_status_recorded {
            return Ok(());
        }
        self.terminal_status_recorded = true;
        let error_summary = (status == TurnStatus::Failed)
            .then(|| error.map(safe_error_message))
            .flatten();
        let _ = self.try_record(
            SessionEventKind::TurnStatus,
            TurnStatusPayload::new_with_error_summary(
                status,
                Some(assistant_text),
                error_summary.as_deref(),
            )
            .into_value()?,
            output_sink,
        );
        Ok(())
    }

    pub(super) fn record_abort_recovery(
        &mut self,
        payload: Value,
        output_sink: &mut Option<&mut dyn AgentOutputSink>,
    ) -> anyhow::Result<()> {
        self.try_record(SessionEventKind::AbortRecovery, payload, output_sink)
    }

    pub(super) fn record_provider_stream_trace(
        &mut self,
        payload: Value,
        output_sink: &mut Option<&mut dyn AgentOutputSink>,
    ) -> anyhow::Result<()> {
        self.try_record(SessionEventKind::ProviderStreamTrace, payload, output_sink)
    }

    pub(super) fn code_mode_budget(&self) -> anyhow::Result<Value> {
        let Some(session) = self.session else {
            return Ok(
                serde_json::json!({"batch_history_bytes": null, "session_history_bytes": null}),
            );
        };
        let bytes = session.history_bytes()?;
        let budget = self.code_mode_history_budget.borrow();
        Ok(serde_json::json!({
            "batch_history_bytes": crate::code_mode::limits::budget_snapshot(
                (crate::code_mode::limits::MAX_BATCH_HISTORY_BYTES - budget.remaining_bytes) as u64,
                crate::code_mode::limits::MAX_BATCH_HISTORY_BYTES as u64,
            ),
            "session_history_bytes": crate::code_mode::limits::budget_snapshot(bytes, budget.max_session_bytes),
        }))
    }

    pub(super) fn require_code_mode_history_headroom(&self) -> anyhow::Result<()> {
        let Some(session) = self.session else {
            return Ok(());
        };
        // Preflight, not an atomic reservation: the locked append remains authoritative.
        const MIN_RESULT_HEADROOM: u64 = 64 * 1024;
        let budget = self.code_mode_history_budget.borrow();
        if (budget.remaining_bytes as u64) < MIN_RESULT_HEADROOM {
            return Err(crate::code_mode::engine::ResourceLimitExceeded(
                "batch persisted history bytes",
            )
            .into());
        }
        if budget
            .max_session_bytes
            .saturating_sub(session.history_bytes()?)
            < MIN_RESULT_HEADROOM
        {
            return Err(crate::code_mode::engine::ResourceLimitExceeded(
                "session persisted history bytes",
            )
            .into());
        }
        Ok(())
    }

    pub(super) fn record_applied_preview(
        &mut self,
        display_id: &str,
        result: &mut crate::tools::ToolResult,
        output_sink: &mut Option<&mut dyn AgentOutputSink>,
    ) -> anyhow::Result<()> {
        let Some(diff) = result.display.edit_diff.as_deref() else {
            return Ok(());
        };
        let preview = crate::sessions::tool_display::AppliedPreview::select(
            diff,
            result.metadata["diff_truncated"] == true,
        );
        // Live and reopened adapters must consume the same bounded, sanitized source.
        preview.apply(result);
        let payload = serde_json::json!({"display_id":display_id,"preview":preview.into_value()});
        if self.code_mode_parent.is_some() {
            if let Err(error) = self.record_required(SessionEventKind::ToolAppliedPreview, payload)
            {
                result.display.edit_diff = None;
                self.warn_once(output_sink, &error)?;
            }
            Ok(())
        } else if let Some(session) = self.session {
            let event = crate::sessions::SessionEvent::new_kind(
                SessionEventKind::ToolAppliedPreview,
                session.id().to_owned(),
                self.cwd.to_path_buf(),
                payload,
            );
            let appended =
                session.append_with_budget(event, &mut self.display_history_budget.borrow_mut());
            if let Err(error) = appended {
                result.display.edit_diff = None;
                self.warn_once(output_sink, &error)?;
            }
            Ok(())
        } else {
            Ok(())
        }
    }

    pub(super) fn record_required(
        &self,
        kind: SessionEventKind,
        mut payload: Value,
    ) -> anyhow::Result<()> {
        if let Some(parent) = &self.code_mode_parent {
            let kind = match kind {
                SessionEventKind::ToolCall => SessionEventKind::CodeModeToolCall,
                SessionEventKind::ToolResult | SessionEventKind::ToolDisplayResult => {
                    SessionEventKind::CodeModeToolResult
                }
                SessionEventKind::ProviderContextItem => SessionEventKind::CodeModeContext,
                other => other,
            };
            payload["parent_call_id"] = Value::String(parent.clone());
            payload["sequence"] = self.code_mode_sequence.into();
            if kind == SessionEventKind::CodeModeContext {
                payload["code_mode_context_id"] = Value::String(format!(
                    "{parent}:context:{}",
                    self.code_mode_audit.borrow().contexts.len()
                ));
            }
            // An observed result remains true even when saving its full body fails.
            // The outer result retains this host evidence without claiming a durable inner record.
            let observed_result = kind == SessionEventKind::CodeModeToolResult;
            if observed_result {
                self.code_mode_audit.borrow_mut().observe(kind, &payload);
            }
            if let Some(session) = self.session {
                if observed_result {
                    select_inner_result_preview(&mut payload);
                }
                let event = crate::sessions::SessionEvent::new_kind(
                    kind,
                    session.id().to_owned(),
                    self.cwd.to_path_buf(),
                    payload.clone(),
                );
                session
                    .append_with_budget(event, &mut self.code_mode_history_budget.borrow_mut())
                    .map_err(|error| {
                        if observed_result {
                            self.code_mode_audit.borrow_mut().observe_unpersisted_result(
                                &payload,
                                matches!(
                                    error.downcast_ref::<crate::sessions::SessionAppendError>(),
                                    Some(
                                        crate::sessions::SessionAppendError::NotWritten(_)
                                            | crate::sessions::SessionAppendError::BatchByteLimitExceeded { .. }
                                            | crate::sessions::SessionAppendError::SessionByteLimitExceeded { .. }
                                            | crate::sessions::SessionAppendError::RolledBack(_)
                                    )
                                ),
                            );
                            self.code_mode_audit.borrow_mut().observe(
                                SessionEventKind::CodeModeWarning,
                                &serde_json::json!({"warning": "An inner result was observed but its full record could not be saved; the outer execution summary retains its outcome. Completed effects remain applied."}),
                            );
                        }
                        let limit = match error
                            .downcast_ref::<crate::sessions::SessionAppendError>()
                        {
                            Some(crate::sessions::SessionAppendError::BatchByteLimitExceeded {
                                ..
                            }) => Some("batch persisted history bytes"),
                            Some(
                                crate::sessions::SessionAppendError::SessionByteLimitExceeded {
                                    ..
                                },
                            ) => Some("session persisted history bytes"),
                            _ => None,
                        };
                        match limit {
                            Some(limit) => anyhow::Error::from(
                                crate::code_mode::engine::ResourceLimitExceeded(limit),
                            )
                            .context(error.to_string()),
                            None => error,
                        }
                    })?;
            }
            if !observed_result {
                self.code_mode_audit.borrow_mut().observe(kind, &payload);
            }
            return Ok(());
        }
        if kind == SessionEventKind::UserInput
            && let Some(scope) = &self.task_scope
        {
            let mut scope = scope
                .lock()
                .map_err(|_| anyhow::anyhow!("task scope lock poisoned"))?;
            let updated = scope.with_input(&mut payload)?;
            record_session_event(self.session, self.cwd, kind, payload)?;
            *scope = updated;
            return Ok(());
        }
        record_session_event(self.session, self.cwd, kind, payload).map(|_| ())
    }
}

fn select_inner_result_preview(payload: &mut Value) {
    let Some(content) = payload["result"]["content"].as_str() else {
        return;
    };
    // Redact before cutting: a boundary can split a secret's delimiters.
    // Hash the safe body, never retain a fingerprint of unredacted credentials.
    let mut preview = crate::output::sanitize_display_text(content);
    let original_bytes = preview.len();
    let sha256 = crate::support::hex::lower_hex(Sha256::digest(preview.as_bytes()));
    let mut end = crate::code_mode::limits::MAX_INNER_RESULT_PREVIEW_BYTES.min(original_bytes);
    while !preview.is_char_boundary(end) {
        end -= 1;
    }
    preview.truncate(end);
    payload["result"]["content"] = Value::String(preview);
    payload["result"]["content_preview"] = serde_json::json!({
        "original_bytes": original_bytes,
        "sha256": sha256,
        "truncated": end < original_bytes,
    });
}

pub(super) fn emit_replay_diagnostics(
    output_sink: &mut Option<&mut dyn AgentOutputSink>,
    diagnostics: &[SessionReadDiagnostic],
    warnings: &[String],
) -> anyhow::Result<()> {
    if let Some(sink) = output_sink.as_deref_mut() {
        if !diagnostics.is_empty() {
            sink.output_event(OutputEvent::Diagnostic {
                level: "warning".to_string(),
                message: format!(
                    "session replay skipped {} unreadable JSONL line(s); continuing with valid session events only",
                    diagnostics.len()
                ),
            })?;
        }
        for message in warnings {
            sink.output_event(OutputEvent::Diagnostic {
                level: "warning".to_string(),
                message: message.clone(),
            })?;
        }
    }
    Ok(())
}
