use super::*;

#[derive(Clone)]
pub(crate) struct UserApprovalState {
    pub(crate) request: crate::protection::approval::UserApprovalRequest,
    pub(crate) response: crossbeam_channel::Sender<bool>,
}

impl std::fmt::Debug for UserApprovalState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("UserApprovalState")
            .field("request", &"<redacted>")
            .finish()
    }
}

impl PartialEq for UserApprovalState {
    fn eq(&self, other: &Self) -> bool {
        self.request.details == other.request.details && self.request.kind == other.request.kind
    }
}

impl Eq for UserApprovalState {}

impl MissionControlState {
    pub(crate) fn open_user_approval(
        &mut self,
        request: crate::protection::approval::UserApprovalRequest,
        response: crossbeam_channel::Sender<bool>,
    ) {
        self.modals.user_approval = Some(UserApprovalState { request, response });
        self.hide_autocomplete();
    }

    pub(crate) fn resolve_user_approval(&mut self, allowed: bool) -> bool {
        let Some(approval) = self.modals.user_approval.take() else {
            return false;
        };
        let _ = approval.response.try_send(allowed);
        true
    }
}
