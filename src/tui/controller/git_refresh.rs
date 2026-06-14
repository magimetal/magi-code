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
    pub(crate) active: Option<GitRefreshRequest>,
    pub(crate) queued: Option<GitRefreshRequest>,
}

impl GitRefreshCoordinator {
    pub(crate) fn request(
        &mut self,
        reason: git::GitRefreshReason,
        selected: Option<state::GitChangedFile>,
    ) -> GitRefreshRequestAction {
        let mut request = GitRefreshRequest {
            request_id: 0,
            reason,
            selected,
        };
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.covers(&request))
        {
            return GitRefreshRequestAction::AlreadyCovered;
        }

        if let Some(active) = &self.active {
            request.reason = strongest_git_refresh(Some(active.reason), Some(request.reason))
                .unwrap_or(request.reason);
            if request.selected.is_none() {
                request.selected = active.selected.clone();
            }
        }

        let request = self.assign_request_id(request);
        if self.active.is_some() {
            self.queue_latest(request.clone());
            GitRefreshRequestAction::Queued(request)
        } else {
            self.active = Some(request.clone());
            GitRefreshRequestAction::Start(request)
        }
    }

    pub(crate) fn complete(&mut self, request_id: u64) -> Option<GitRefreshRequest> {
        if self
            .active
            .as_ref()
            .is_none_or(|active| active.request_id != request_id)
        {
            return None;
        }
        self.active = None;
        if let Some(request) = self.queued.take() {
            self.active = Some(request.clone());
            Some(request)
        } else {
            None
        }
    }

    fn assign_request_id(&mut self, mut request: GitRefreshRequest) -> GitRefreshRequest {
        self.next_request_id = self.next_request_id.saturating_add(1);
        request.request_id = self.next_request_id;
        request
    }

    fn queue_latest(&mut self, mut request: GitRefreshRequest) {
        if let Some(existing) = &self.queued {
            request.reason = strongest_git_refresh(Some(existing.reason), Some(request.reason))
                .unwrap_or(request.reason);
            if request.selected.is_none() {
                request.selected = existing.selected.clone();
            }
        }
        self.queued = Some(request);
    }
}

impl GitRefreshRequest {
    pub(crate) fn covers(&self, requested: &GitRefreshRequest) -> bool {
        use git::GitRefreshReason::{SelectedDiffOnly, StatusAndSelectedDiff, StatusOnly};
        match (self.reason, requested.reason) {
            (StatusAndSelectedDiff, StatusOnly) => true,
            (StatusAndSelectedDiff, SelectedDiffOnly) => self.selected == requested.selected,
            (active, requested_reason) if active == requested_reason => {
                self.selected == requested.selected
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GitRefreshRequestAction {
    Start(GitRefreshRequest),
    Queued(GitRefreshRequest),
    AlreadyCovered,
}
