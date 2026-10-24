use super::{ConversationReplayCache, ReplayCacheMetrics};

impl ConversationReplayCache {
    // Read by replay_snapshot_benchmark_growing_sessions.
    pub(crate) fn metrics(&self) -> ReplayCacheMetrics {
        self.metrics
    }
}
