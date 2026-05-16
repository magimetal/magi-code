use crate::sessions::{record_session_event, Session};
use anyhow::Result;
use serde_json::json;
use std::path::Path;

pub(super) fn record_error(session: Option<&Session>, cwd: &Path, message: &str) -> Result<()> {
    record_session_event(
        session,
        cwd,
        "diagnostic",
        json!({"level":"error", "message": message}),
    )
}
