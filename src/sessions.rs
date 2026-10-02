//! Supported public session API: `SessionManager`, `Session`, session-ID validation, and the
//! latest-session title helper. Storage, events, diagnostics, pruning, metadata, and mutation
//! helpers remain crate-private implementation details.

pub(crate) mod active_time;
pub(crate) mod effects;
mod event;
mod export;
mod format;
mod manager;
mod metadata;
pub(crate) mod preferences;
mod prune;
mod read;
mod rewind;
mod scope;
mod store;
pub(crate) mod task_scope;
pub(crate) mod usage;
mod write;
mod writer;

pub(crate) use event::SessionEvent;
pub(crate) use format::ensure_supported_session_format;
pub(crate) use manager::RuntimeAttachment;
pub use manager::{Session, SessionManager};
pub use metadata::latest_session_title;
pub(crate) use metadata::session_user_input_count;
pub use read::validate_session_id;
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
#[cfg(test)]
pub(crate) use metadata::latest_valid_compaction_checkpoint;
pub(crate) use metadata::{
    SessionDiagnosticOperation, SessionTitleMetadata,
    latest_valid_compaction_checkpoint_for_replay, report_session_diagnostic,
    session_title_metadata,
};
pub(crate) use prune::parse_prune_sessions_days;
pub(crate) use read::{MAX_METADATA_VISIT_BYTES, MAX_METADATA_VISIT_LINES, SessionReadStats};
pub(crate) use scope::resolve_session_scope_path;
#[cfg(unix)]
pub(crate) use store::SESSION_ROOT_MODE;
#[cfg(test)]
pub(crate) use store::secure_test_session_root;
pub(crate) use store::{SESSION_FILE_MODE, prepare_session_root, validate_session_root};
#[cfg(unix)]
pub(crate) use store::{apply_repair_plan, discover_repair_plan};
#[cfg(test)]
pub(crate) use write::record_session_compaction;
pub(crate) use write::{CompactionRotationError, sanitize_compaction_summary};
