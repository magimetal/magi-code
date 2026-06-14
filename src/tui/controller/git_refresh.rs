use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitRefreshRequest {
    pub(crate) request_id: u64,
    pub(crate) reason: git::GitRefreshReason,
    pub(crate) selected: Option<state::GitChangedFile>,
}

#[derive(Debug, Default)]
pub(crate) struct GitRefreshCoordinator {
    next_request_id: u64,
    pub(crate) in_flight: bool,
    pub(crate) queued: Option<GitRefreshRequest>,
}

impl GitRefreshCoordinator {
    pub(crate) fn request(
        &mut self,
        reason: git::GitRefreshReason,
        selected: Option<state::GitChangedFile>,
    ) -> GitRefreshRequestAction {
        self.next_request_id = self.next_request_id.saturating_add(1);
        let request = GitRefreshRequest {
            request_id: self.next_request_id,
            reason,
            selected,
        };
        if self.in_flight {
            self.queue_latest(request.clone());
            GitRefreshRequestAction::Queued(request)
        } else {
            self.in_flight = true;
            GitRefreshRequestAction::Start(request)
        }
    }

    pub(crate) fn complete(&mut self) -> Option<GitRefreshRequest> {
        self.in_flight = false;
        if let Some(request) = self.queued.take() {
            self.in_flight = true;
            Some(request)
        } else {
            None
        }
    }

    fn queue_latest(&mut self, mut request: GitRefreshRequest) {
        if let Some(existing) = &self.queued {
            request.reason = strongest_git_refresh(Some(existing.reason), Some(request.reason))
                .unwrap_or(request.reason);
        }
        self.queued = Some(request);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GitRefreshRequestAction {
    Start(GitRefreshRequest),
    Queued(GitRefreshRequest),
}
