use super::TuiEvent;
use crossbeam_channel::Sender;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RuntimeEventIdentity {
    pub(crate) instance_id: crate::workspaces::ActiveInstanceId,
    pub(crate) generation: u64,
}

pub(crate) trait EventSender {
    fn channel(&self) -> &Sender<TuiEvent>;
    fn wrap(&self, event: TuiEvent) -> TuiEvent;
}

impl EventSender for Sender<TuiEvent> {
    fn channel(&self) -> &Sender<TuiEvent> {
        self
    }
    fn wrap(&self, event: TuiEvent) -> TuiEvent {
        event
    }
}

#[derive(Clone)]
pub(crate) struct RuntimeEventSender {
    sender: Sender<TuiEvent>,
    identity: Option<RuntimeEventIdentity>,
    worker_id: Option<u64>,
}

impl From<Sender<TuiEvent>> for RuntimeEventSender {
    fn from(sender: Sender<TuiEvent>) -> Self {
        Self {
            sender,
            identity: None,
            worker_id: None,
        }
    }
}

impl RuntimeEventSender {
    pub(crate) fn new(
        sender: Sender<TuiEvent>,
        identity: RuntimeEventIdentity,
        worker_id: Option<u64>,
    ) -> Self {
        Self {
            sender,
            identity: Some(identity),
            worker_id,
        }
    }

    pub(crate) fn try_send(&self, event: TuiEvent) -> Result<(), ()> {
        self.sender.try_send(self.wrap(event)).map_err(|_| ())
    }
}

impl EventSender for RuntimeEventSender {
    fn channel(&self) -> &Sender<TuiEvent> {
        &self.sender
    }
    fn wrap(&self, event: TuiEvent) -> TuiEvent {
        match &self.identity {
            Some(identity) => TuiEvent::RuntimeEvent {
                identity: identity.clone(),
                worker_id: self.worker_id,
                event: Box::new(event),
            },
            None => event,
        }
    }
}
