use super::*;

#[derive(Clone)]
pub(crate) struct BashApprovalState {
    pub(crate) request_id: uuid::Uuid,
    pub(crate) request: crate::bash_protection::BashApprovalRequest,
    pub(crate) response: crossbeam_channel::Sender<bool>,
}

impl std::fmt::Debug for BashApprovalState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BashApprovalState")
            .field("request", &"<redacted>")
            .finish()
    }
}

impl PartialEq for BashApprovalState {
    fn eq(&self, other: &Self) -> bool {
        self.request_id == other.request_id
            && self.request.command == other.request.command
            && self.request.score == other.request.score
            && self.request.confidence == other.request.confidence
    }
}

impl Eq for BashApprovalState {}

impl MissionControlState {
    pub(crate) fn open_bash_approval(
        &mut self,
        request: crate::bash_protection::BashApprovalRequest,
        response: crossbeam_channel::Sender<bool>,
    ) {
        const MAX_PENDING_APPROVALS: usize = 32;
        if self.modals.pending_bash_approvals.len() >= MAX_PENDING_APPROVALS {
            let _ = response.try_send(false);
            return;
        }
        let approval = BashApprovalState {
            request_id: uuid::Uuid::new_v4(),
            request,
            response,
        };
        if self.modals.bash_approval.is_none() {
            self.modals.bash_approval = Some(approval);
        } else {
            self.modals.pending_bash_approvals.push_back(approval);
        }
        self.hide_autocomplete();
    }

    pub(crate) fn resolve_bash_approval(&mut self, allowed: bool) -> bool {
        let Some(approval) = self.modals.bash_approval.take() else {
            return false;
        };
        let _ = approval.response.try_send(allowed);
        self.modals.bash_approval = self.modals.pending_bash_approvals.pop_front();
        true
    }

    pub(crate) fn resolve_bash_approval_request(
        &mut self,
        request_id: uuid::Uuid,
        allowed: bool,
    ) -> bool {
        if self
            .modals
            .bash_approval
            .as_ref()
            .map(|approval| approval.request_id)
            != Some(request_id)
        {
            return false;
        }
        self.resolve_bash_approval(allowed)
    }

    pub(crate) fn deny_pending_bash_approvals(&mut self) {
        while self.resolve_bash_approval(false) {}
    }
}
