mod capture;
mod rewind;
mod store;

#[allow(unused_imports)]
pub(crate) use capture::{CHECKPOINT_SCHEMA_VERSION, FileSnapshotEvent, MAX_SNAPSHOT_BYTES};
#[allow(unused_imports)]
pub(crate) use capture::{
    LedgerRead, SnapshotBlobRef, SnapshotCaptureStatus, SnapshotContext, SnapshotEligibility,
    SnapshotExclusionReason, SnapshotLedgerRecord, SnapshotTool, capture_file_snapshot,
    classify_snapshot_eligibility,
};
pub(crate) use rewind::{
    ChangeClassification, ChangesReadModel, ParsedRewindTarget, RestorePlan, RestoreStatus,
    RewindExecution, parse_rewind_target, redacted_path_for_display, replay_rewind_context,
    rewind_event_payload,
};
#[allow(unused_imports)]
pub(crate) use rewind::{
    ChangeEntry, ChangeTurn, RestoreOperation, RestoreOperationKind, RestoreOperationResult,
};
#[allow(unused_imports)]
pub(crate) use store::{CheckpointAppendFailure, CheckpointStore, sha256_hex};

pub(super) fn sanitized_diagnostic(message: String) -> String {
    crate::output::redact_sensitive_text(&message)
        .chars()
        .take(500)
        .collect()
}
