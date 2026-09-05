use super::{Coordinator, ServiceRuntime};
use anyhow::{Result, anyhow};
use crossbeam_channel::{Sender, bounded};
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// Transport-independent persistent service. This does not listen on a socket or select v2
/// for stdio. A local adapter owns framing, write deadlines, and explicit disconnects.
/// Dropping this owner shuts down the daemon; disconnecting a connection does not.
/// A failed/timeout submission is uncertain: never automatically replay a mutation.
pub struct PersistentService {
    commands: Sender<Command>,
    worker: Option<thread::JoinHandle<()>>,
}

enum Action {
    Connect,
    Submit { connection: String, record: Vec<u8> },
    Disconnect(String),
    Next(String),
    Written { connection: String, request: String },
}
struct Command {
    action: Action,
    deadline: Instant,
    response: Sender<Result<Option<String>>>,
}

impl PersistentService {
    /// Load the normal runtime once and start its coordinator. No provider work runs until
    /// an initialized connection explicitly claims a durable session and starts a turn.
    pub fn start() -> Result<Self> {
        Self::start_with_loader(ServiceRuntime::load_persistent)
    }

    fn start_with_loader(load: impl FnOnce() -> Result<ServiceRuntime>) -> Result<Self> {
        let start = || Self::spawn(Coordinator::new(Arc::new(load()?))?);
        start().map_err(|_| anyhow!("application service startup failed"))
    }

    pub(super) fn spawn(mut coordinator: Coordinator) -> Result<Self> {
        let (commands, receiver) = bounded::<Command>(32);
        let worker = thread::Builder::new()
            .name("magi-persistent-service".into())
            .spawn(move || {
                let started = Instant::now();
                let mut idle_since = started;
                loop {
                    let now = Instant::now();
                    coordinator.tick(now);
                    let idle = coordinator.connections.is_empty()
                        && coordinator.actors.is_empty()
                        && coordinator.operations.admitted() == 0
                        && coordinator.pending.is_empty()
                        && coordinator.turn_preparation.is_none()
                        && coordinator.auth_work.is_none()
                        && coordinator.login.is_none();
                    if !idle {
                        idle_since = now;
                    }
                    if idle
                        && now.duration_since(started) >= Duration::from_secs(10)
                        && now.duration_since(idle_since) >= Duration::from_secs(60)
                    {
                        break;
                    }
                    match receiver.recv_timeout(Duration::from_millis(5)) {
                        Ok(command) => {
                            let result = if Instant::now() >= command.deadline {
                                Err(anyhow!(super::Code::RequestTimeout.message()))
                            } else {
                                execute(&mut coordinator, command.action, command.deadline)
                            };
                            let _ = command.response.try_send(result);
                        }
                        Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                        Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                    }
                }
                // Explicit daemon owner shutdown retains stdio's proven cancellation/draining
                // machinery. Ordinary connection loss never reaches this path.
                // Preparation has no effects until commit. Discard it, but keep draining
                // accepted turns before joining a possibly blocked preparation worker.
                let preparation = coordinator.turn_preparation.take();
                let auth_work = coordinator.auth_work.take();
                coordinator.execution.cancel_all();
                while !coordinator.cleaning.is_empty() {
                    coordinator.tick(Instant::now());
                    thread::sleep(Duration::from_millis(1));
                }
                while let Ok(Some(output)) = coordinator.execution.shutdown_next() {
                    if let Some(id) = output.terminal_turn_id {
                        coordinator.execution.finish_worker_output(&id);
                    }
                }
                if let Some(pending) = preparation {
                    let _ = pending.worker.join();
                }
                if let Some(work) = auth_work {
                    let _ = work.worker.join();
                }
            })?;
        Ok(Self {
            commands,
            worker: Some(worker),
        })
    }

    fn call(&self, action: Action) -> Result<Option<String>> {
        let (response, receiver) = bounded(1);
        self.commands
            .try_send(Command {
                action,
                deadline: Instant::now() + Duration::from_secs(30),
                response,
            })
            .map_err(|_| anyhow!("service admission queue unavailable"))?;
        receiver
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| anyhow!("service response unavailable; admission may have occurred"))?
    }

    /// Allocate a pending connection. Initialize it within five seconds.
    pub fn connect(&self) -> Result<String> {
        self.call(Action::Connect)?
            .ok_or_else(|| anyhow!("connection unavailable"))
    }

    /// Submit one complete, bounded JSON record. Responses are read with `next_record`.
    pub fn submit(&self, connection: &str, record: &[u8]) -> Result<()> {
        if record.len() > crate::service::protocol::MAX_RECORD_BYTES {
            return Err(anyhow!("record too large"));
        }
        self.call(Action::Submit {
            connection: checked_id(connection)?,
            record: record.to_vec(),
        })
        .map(|_| ())
    }

    /// Revoke this connection's control and cancel only its login, not accepted turns/settings.
    pub fn disconnect(&self, connection: &str) -> Result<()> {
        self.call(Action::Disconnect(checked_id(connection)?))
            .map(|_| ())
    }

    /// Remove one encoded record from the outbound queue. A response's request ID remains
    /// reserved until `response_written` or disconnect, even after dequeue.
    pub fn next_record(&self, connection: &str) -> Result<Option<String>> {
        self.call(Action::Next(checked_id(connection)?))
    }

    /// Release response correlation only after the adapter's write attempt. On write failure,
    /// disconnect instead. This acknowledgement never controls execution or lease cleanup.
    pub fn response_written(&self, connection: &str, request: &str) -> Result<()> {
        self.call(Action::Written {
            connection: checked_id(connection)?,
            request: checked_id(request)?,
        })
        .map(|_| ())
    }
}

fn checked_id(id: &str) -> Result<String> {
    anyhow::ensure!(super::wire::valid_id(id), "invalid service identity");
    Ok(id.to_owned())
}

fn execute(
    coordinator: &mut Coordinator,
    action: Action,
    deadline: Instant,
) -> Result<Option<String>> {
    let protocol_error = |code: super::Code| anyhow!(code.message());
    match action {
        Action::Connect => coordinator
            .connect(Instant::now())
            .map(Some)
            .map_err(protocol_error),
        Action::Submit { connection, record } => coordinator
            .submit_until(&connection, &record, Instant::now(), deadline)
            .map(|_| None)
            .map_err(protocol_error),
        Action::Disconnect(connection) => {
            coordinator.disconnect(&connection);
            Ok(None)
        }
        Action::Next(connection) => {
            let client = coordinator
                .connections
                .get_mut(&connection)
                .ok_or_else(|| protocol_error(super::Code::StaleConnection))?;
            let record = client.queue.pop_front();
            if let Some(record) = &record {
                client.queued_bytes -= record.len();
            }
            Ok(record)
        }
        Action::Written {
            connection,
            request,
        } => {
            let client = coordinator
                .connections
                .get_mut(&connection)
                .ok_or_else(|| protocol_error(super::Code::StaleConnection))?;
            if let Some(count) = client.requests.get_mut(&request) {
                *count -= 1;
                if *count == 0 {
                    client.requests.remove(&request);
                }
            }
            Ok(None)
        }
    }
}

impl Drop for PersistentService {
    fn drop(&mut self) {
        let (replacement, _receiver) = bounded(1);
        drop(std::mem::replace(&mut self.commands, replacement));
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_errors_do_not_expose_settings_or_auth_secrets() {
        for marker in ["settings-secret-marker", "auth-secret-marker"] {
            let error = PersistentService::start_with_loader(|| Err(anyhow!(marker)))
                .err()
                .expect("startup must fail");
            assert_eq!(error.to_string(), "application service startup failed");
            assert!(!format!("{error:?}").contains(marker));
        }
    }
}
