//! Crate-private session storage, lifecycle, metadata and mutation helpers.

pub(crate) mod active_time;
pub(crate) mod chat;
#[cfg(any(unix, windows))]
pub(crate) mod discovery;
pub(crate) mod effects;
mod event;
mod export;
mod manager;
mod metadata;
pub(crate) mod preferences;
pub(crate) mod progressive_summaries;
mod prune;
mod read;
mod rewind;
mod scope;
mod store;
pub(crate) mod task_scope;
pub(crate) mod tool_display;
pub(crate) mod usage;
pub(crate) mod usage_recorder;
mod write;
mod writer;

pub(crate) use event::SessionEvent;
#[cfg(any(unix, windows))]
pub(crate) use manager::RetainedWriter;
pub(crate) use manager::SessionWriterBusy;
pub(crate) use manager::{Session, SessionManager};
pub(crate) use metadata::latest_session_title;
pub(crate) use metadata::session_user_input_count;
pub(crate) use read::validate_session_id;
pub(crate) use read::{BoundedReadError, SessionReadDiagnostic};
pub(crate) use write::record_session_compaction_at_byte_offset_with_snapshot;
pub(crate) use write::{
    SESSION_TITLE_MAX_CHARS, record_session_event, record_session_title, sanitize_session_title,
};
pub(crate) use write::{
    SessionAppendBudget, SessionAppendError, SessionAppendOutcome, try_record_session_event_batch,
};

pub(crate) use event::{SessionEventKind, TurnStatus, TurnStatusPayload};
pub(crate) use export::{
    SessionExportReport, export_destination, export_session, export_session_with_cancellation,
};
pub(crate) use metadata::{
    NativeSessionLink, SessionDiagnosticOperation, SessionTitleMetadata,
    is_valid_native_session_id, latest_valid_compaction_checkpoint_for_replay,
    report_session_diagnostic, session_engine_binding, session_title_metadata,
};
pub(crate) use prune::parse_prune_sessions_days;
pub(crate) use read::{MAX_METADATA_VISIT_BYTES, MAX_METADATA_VISIT_LINES, SessionReadStats};
pub(crate) use scope::resolve_session_scope_path;
#[cfg(unix)]
pub(crate) use store::SESSION_ROOT_MODE;
#[cfg(any(unix, windows))]
pub(crate) use store::{SERVICE_ATTEMPTS_DIR, SERVICE_SESSIONS_DIR, validate_session_root};
pub(crate) use store::{SESSION_FILE_MODE, prepare_session_root};
#[cfg(unix)]
pub(crate) use store::{apply_repair_plan, discover_repair_plan};
pub(crate) use write::{CompactionRotationError, redact_json_value, sanitize_compaction_summary};
