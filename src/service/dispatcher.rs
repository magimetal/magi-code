use super::protocol::{
    CapabilitiesResult, EmptyParams, InitializeParams, InitializeResult, MAX_ID_BYTES,
    MAX_NAME_BYTES, MAX_NEGOTIATION_ITEMS, MessageKind, PROTOCOL_VERSION, ProtocolLimits,
    RequestIdentity, ResponsePayload, ServiceErrorCode, ServiceMessage, ServiceRequest,
    ServiceResponse, StatusResult, payload_is_bounded,
};
use std::{
    collections::HashSet,
    fmt,
    sync::{Arc, Mutex},
};

const INITIALIZE_METHOD: &str = "initialize";
const STATUS_METHOD: &str = "status";
const CAPABILITIES_METHOD: &str = "capabilities";
const OPERATIONS: [&str; 5] = [
    INITIALIZE_METHOD,
    STATUS_METHOD,
    CAPABILITIES_METHOD,
    super::protocol::TURN_START_METHOD,
    super::protocol::TURN_CANCEL_METHOD,
];
const EVENTS: [&str; 3] = [
    super::protocol::TURN_STARTED_EVENT,
    super::protocol::ASSISTANT_DELTA_EVENT,
    super::protocol::TURN_TERMINAL_EVENT,
];

#[derive(Debug, Clone)]
pub(crate) struct ServiceTransportCapabilities {
    names: Vec<String>,
}

impl ServiceTransportCapabilities {
    pub(crate) fn new(names: Vec<String>) -> Self {
        Self { names }
    }
}

#[derive(Clone)]
pub(crate) struct ServiceSnapshot {
    provider_auth_readiness: Arc<dyn Fn() -> anyhow::Result<bool> + Send + Sync>,
}

impl fmt::Debug for ServiceSnapshot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServiceSnapshot")
            .finish_non_exhaustive()
    }
}

impl ServiceSnapshot {
    pub(crate) fn new(
        provider_auth_readiness: impl Fn() -> anyhow::Result<bool> + Send + Sync + 'static,
    ) -> Self {
        Self {
            provider_auth_readiness: Arc::new(provider_auth_readiness),
        }
    }

    fn provider_auth_ready(&self) -> anyhow::Result<bool> {
        (self.provider_auth_readiness)()
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct RequestIdTracker {
    in_flight: Arc<Mutex<HashSet<String>>>,
}

impl RequestIdTracker {
    fn reserve(&self, request_id: &str) -> Result<RequestIdGuard, ServiceErrorCode> {
        if request_id.is_empty()
            || request_id.len() > MAX_ID_BYTES
            || request_id.chars().any(char::is_control)
        {
            return Err(ServiceErrorCode::InvalidRequest);
        }
        let mut in_flight = self
            .in_flight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !in_flight.insert(request_id.to_string()) {
            return Err(ServiceErrorCode::DuplicateRequestId);
        }
        Ok(RequestIdGuard {
            tracker: self.clone(),
            request_id: request_id.to_string(),
        })
    }
}

/// Holds a request ID for the duration of one in-flight operation.
///
/// IDs are removed when this guard is dropped. An asynchronous adapter can keep the guard with
/// its work item and pass it to `dispatch_with_request_id` when the response is ready.
#[derive(Debug)]
pub(crate) struct RequestIdGuard {
    tracker: RequestIdTracker,
    request_id: String,
}

impl RequestIdGuard {
    pub(crate) fn request_id(&self) -> &str {
        &self.request_id
    }
}

impl Drop for RequestIdGuard {
    fn drop(&mut self) {
        let mut in_flight = self
            .tracker
            .in_flight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        in_flight.remove(&self.request_id);
    }
}

/// Owns one outbound message batch and, when present, the request ID reservation for it.
///
/// A transport must keep this value alive until every message in the batch has been encoded,
/// written, and flushed. This lets a future streaming adapter keep the reservation through its
/// terminal event instead of releasing it when dispatch merely constructs the batch.
#[derive(Debug)]
pub(crate) struct ServiceOutbound {
    messages: Vec<ServiceMessage>,
    _request_id_guard: Option<RequestIdGuard>,
}

impl ServiceOutbound {
    pub(crate) fn unguarded(messages: Vec<ServiceMessage>) -> Self {
        Self {
            messages,
            _request_id_guard: None,
        }
    }

    pub(crate) fn guarded(messages: Vec<ServiceMessage>, guard: RequestIdGuard) -> Self {
        Self {
            messages,
            _request_id_guard: Some(guard),
        }
    }

    pub(crate) fn messages(&self) -> &[ServiceMessage] {
        &self.messages
    }
}

#[derive(Debug)]
pub(crate) struct ServiceDispatcher {
    snapshot: ServiceSnapshot,
    initialized: bool,
    transport_capabilities: ServiceTransportCapabilities,
    request_ids: RequestIdTracker,
}

impl ServiceDispatcher {
    pub(crate) fn new(
        snapshot: ServiceSnapshot,
        transport_capabilities: ServiceTransportCapabilities,
    ) -> Self {
        Self {
            snapshot,
            initialized: false,
            transport_capabilities,
            request_ids: RequestIdTracker::default(),
        }
    }

    /// Reserve an ID before queuing asynchronous work.
    ///
    /// The reservation lasts until the returned guard is dropped. Completed synchronous requests
    /// do not remain in a history set, so a client may reuse their IDs after completion.
    pub(crate) fn begin_request(
        &self,
        request_id: &str,
    ) -> Result<RequestIdGuard, ServiceErrorCode> {
        self.request_ids.reserve(request_id)
    }

    pub(crate) fn is_initialized(&self) -> bool {
        self.initialized
    }

    pub(crate) fn request_error_code(&self, request: &ServiceRequest) -> Option<ServiceErrorCode> {
        request_error_code(request)
    }

    /// Build an error response while retaining a safe request ID reservation through output.
    /// Malformed records without a safe ID remain unguarded; a duplicate ID cannot acquire a
    /// second reservation and therefore keeps the existing request's ownership.
    pub(crate) fn error_outbound(
        &mut self,
        identity: RequestIdentity,
        code: ServiceErrorCode,
    ) -> ServiceOutbound {
        let guard = identity
            .request_id
            .as_deref()
            .and_then(|request_id| self.begin_request(request_id).ok());
        match guard {
            Some(guard) => ServiceOutbound::guarded(one_error(identity, code), guard),
            None => ServiceOutbound::unguarded(one_error(identity, code)),
        }
    }

    /// Dispatch one request. A valid request's ID remains reserved in the returned outbound batch
    /// until the transport drops that batch after successful output.
    pub(crate) fn dispatch(&mut self, request: ServiceRequest) -> ServiceOutbound {
        let identity = RequestIdentity::from_request(&request);
        if let Some(code) = request_error_code(&request) {
            return self.error_outbound(identity, code);
        }
        let guard = match self.begin_request(&request.request_id) {
            Ok(guard) => guard,
            Err(code) => return ServiceOutbound::unguarded(one_error(identity, code)),
        };
        self.dispatch_with_request_id(request, guard)
    }

    /// Dispatch a request whose ID was reserved before asynchronous work began.
    ///
    /// The returned outbound batch owns the guard. Keeping the batch until all of its messages are
    /// written prevents a second request with the same ID from being accepted while output is
    /// still in flight. A future adapter can put intermediate events and the terminal event in one
    /// batch.
    pub(crate) fn dispatch_with_request_id(
        &mut self,
        request: ServiceRequest,
        guard: RequestIdGuard,
    ) -> ServiceOutbound {
        let identity = RequestIdentity::from_request(&request);
        if guard.request_id() != request.request_id {
            return ServiceOutbound::guarded(
                one_error(identity, ServiceErrorCode::InvalidRequest),
                guard,
            );
        }
        if let Some(code) = request_error_code(&request) {
            return ServiceOutbound::guarded(one_error(identity, code), guard);
        }
        self.dispatch_reserved(request, guard)
    }

    fn dispatch_reserved(
        &mut self,
        request: ServiceRequest,
        guard: RequestIdGuard,
    ) -> ServiceOutbound {
        let identity = RequestIdentity::from_request(&request);
        let response = match request.method.as_str() {
            INITIALIZE_METHOD => self.initialize(&request, identity),
            STATUS_METHOD => self.status(&request, identity),
            CAPABILITIES_METHOD => self.capabilities(&request, identity),
            _ => ServiceResponse::error(identity, ServiceErrorCode::UnsupportedOperation),
        };
        ServiceOutbound::guarded(vec![ServiceMessage::response(response)], guard)
    }

    fn initialize(
        &mut self,
        request: &ServiceRequest,
        identity: RequestIdentity,
    ) -> ServiceResponse {
        let params = match serde_json::from_value::<InitializeParams>(request.payload.clone()) {
            Ok(params) => params,
            Err(_) => return ServiceResponse::error(identity, ServiceErrorCode::InvalidPayload),
        };
        if params.supported_protocol_versions.is_empty()
            || params.supported_protocol_versions.len() > MAX_NEGOTIATION_ITEMS
        {
            return ServiceResponse::error(identity, ServiceErrorCode::LimitExceeded);
        }
        if !params
            .supported_protocol_versions
            .contains(&PROTOCOL_VERSION)
        {
            return ServiceResponse::error(identity, ServiceErrorCode::UnsupportedVersion);
        }
        if params.requested_capabilities.len() > MAX_NEGOTIATION_ITEMS {
            return ServiceResponse::error(identity, ServiceErrorCode::LimitExceeded);
        }
        for capability in &params.requested_capabilities {
            if capability.len() > MAX_NAME_BYTES {
                return ServiceResponse::error(identity, ServiceErrorCode::LimitExceeded);
            }
            if capability.is_empty()
                || capability.chars().any(char::is_control)
                || !OPERATIONS.contains(&capability.as_str())
            {
                return ServiceResponse::error(identity, ServiceErrorCode::UnsupportedCapability);
            }
        }

        self.initialized = true;
        ServiceResponse::success(
            request,
            ResponsePayload::Initialize(InitializeResult {
                protocol_version: PROTOCOL_VERSION,
                server_name: "magi-code".to_string(),
                server_version: env!("CARGO_PKG_VERSION").to_string(),
                limits: ProtocolLimits::current(),
                capabilities: self.capabilities_result(),
            }),
        )
    }

    fn status(&self, request: &ServiceRequest, identity: RequestIdentity) -> ServiceResponse {
        if !self.initialized {
            return ServiceResponse::error(identity, ServiceErrorCode::NotInitialized);
        }
        if serde_json::from_value::<EmptyParams>(request.payload.clone()).is_err() {
            return ServiceResponse::error(identity, ServiceErrorCode::InvalidPayload);
        }
        let provider_auth_ready = match self.snapshot.provider_auth_ready() {
            Ok(provider_auth_ready) => provider_auth_ready,
            Err(_) => return ServiceResponse::error(identity, ServiceErrorCode::InternalError),
        };
        ServiceResponse::success(
            request,
            ResponsePayload::Status(StatusResult {
                service: "ready".to_string(),
                provider_auth_ready,
            }),
        )
    }

    fn capabilities(&self, request: &ServiceRequest, identity: RequestIdentity) -> ServiceResponse {
        if !self.initialized {
            return ServiceResponse::error(identity, ServiceErrorCode::NotInitialized);
        }
        if serde_json::from_value::<EmptyParams>(request.payload.clone()).is_err() {
            return ServiceResponse::error(identity, ServiceErrorCode::InvalidPayload);
        }
        ServiceResponse::success(
            request,
            ResponsePayload::Capabilities(self.capabilities_result()),
        )
    }

    fn capabilities_result(&self) -> CapabilitiesResult {
        CapabilitiesResult {
            protocol_versions: vec![PROTOCOL_VERSION],
            operations: OPERATIONS
                .iter()
                .map(|value| (*value).to_string())
                .collect(),
            events: EVENTS.iter().map(|value| (*value).to_string()).collect(),
            transports: self.transport_capabilities.names.clone(),
            limits: ProtocolLimits::current(),
        }
    }
}

fn request_error_code(request: &ServiceRequest) -> Option<ServiceErrorCode> {
    let identity = RequestIdentity::from_request(request);
    if identity.request_id.as_deref() != Some(request.request_id.as_str())
        || identity.method.as_deref() != Some(request.method.as_str())
        || request.session_id.as_deref() != identity.session_id.as_deref()
    {
        return Some(ServiceErrorCode::InvalidRequest);
    }
    if request.kind != MessageKind::Request {
        return Some(ServiceErrorCode::InvalidRequest);
    }
    if let Err(code) = payload_is_bounded(&request.payload) {
        return Some(code);
    }
    if request.protocol_version != PROTOCOL_VERSION {
        return Some(ServiceErrorCode::UnsupportedVersion);
    }
    None
}

fn one_error(identity: RequestIdentity, code: ServiceErrorCode) -> Vec<ServiceMessage> {
    vec![ServiceMessage::response(ServiceResponse::error(
        identity, code,
    ))]
}

#[cfg(test)]
mod tests {
    use super::super::protocol::MAX_RECORD_BYTES;
    use super::*;
    use serde_json::{Value, json};

    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    const TEST_TRANSPORT: &str = "test";

    fn dispatcher(provider_auth_ready: bool) -> ServiceDispatcher {
        ServiceDispatcher::new(
            ServiceSnapshot::new(move || Ok(provider_auth_ready)),
            ServiceTransportCapabilities::new(vec![TEST_TRANSPORT.to_string()]),
        )
    }

    fn request(id: &str, method: &str, payload: Value) -> ServiceRequest {
        ServiceRequest::new(id, method, payload)
    }

    fn response_value(outbound: ServiceOutbound) -> Value {
        let Some(ServiceMessage::Response(response)) = outbound.messages().first() else {
            panic!("dispatcher did not return one response");
        };
        serde_json::to_value(response).unwrap()
    }

    #[test]
    fn initialize_negotiates_version_and_returns_limits_capabilities_and_injected_transport() {
        let mut dispatcher = dispatcher(false);
        let outbound = dispatcher.dispatch(request(
            "init-1",
            INITIALIZE_METHOD,
            json!({"supported_protocol_versions": [1]}),
        ));
        assert!(matches!(
            dispatcher.begin_request("init-1"),
            Err(ServiceErrorCode::DuplicateRequestId)
        ));
        let value = response_value(outbound);

        assert_eq!(value["kind"], "response");
        assert_eq!(value["request_id"], "init-1");
        assert_eq!(value["method"], INITIALIZE_METHOD);
        assert_eq!(value["payload"]["protocol_version"], PROTOCOL_VERSION);
        assert_eq!(
            value["payload"]["limits"]["max_record_bytes"],
            MAX_RECORD_BYTES
        );
        assert_eq!(
            value["payload"]["capabilities"]["operations"],
            json!(OPERATIONS)
        );
        assert_eq!(
            value["payload"]["capabilities"]["transports"],
            json!([TEST_TRANSPORT])
        );
    }

    #[test]
    fn status_requires_initialization_and_only_exposes_readiness() {
        let mut dispatcher = dispatcher(true);
        let before_init =
            response_value(dispatcher.dispatch(request("status-0", STATUS_METHOD, json!({}))));
        assert_eq!(before_init["error"]["code"], "not_initialized");

        dispatcher.dispatch(request(
            "init-1",
            INITIALIZE_METHOD,
            json!({"supported_protocol_versions": [1]}),
        ));
        let status =
            response_value(dispatcher.dispatch(request("status-1", STATUS_METHOD, json!({}))));

        assert_eq!(status["request_id"], "status-1");
        assert_eq!(status["payload"]["service"], "ready");
        assert_eq!(status["payload"]["provider_auth_ready"], true);
        assert!(status["payload"].get("provider").is_none());
        assert!(status["payload"].get("model").is_none());
    }

    #[test]
    fn status_validates_before_reading_auth_and_sanitizes_read_failures() {
        let read_attempts = Arc::new(AtomicUsize::new(0));
        let attempts = Arc::clone(&read_attempts);
        let mut dispatcher = ServiceDispatcher::new(
            ServiceSnapshot::new(move || {
                attempts.fetch_add(1, Ordering::SeqCst);
                Err(anyhow::anyhow!(
                    "auth read failed at /private/auth.json containing raw-secret"
                ))
            }),
            ServiceTransportCapabilities::new(vec![TEST_TRANSPORT.to_string()]),
        );

        let before_init = response_value(dispatcher.dispatch(request(
            "status-before-init",
            STATUS_METHOD,
            json!({"unexpected": "raw-secret"}),
        )));
        assert_eq!(before_init["error"]["code"], "not_initialized");
        assert_eq!(read_attempts.load(Ordering::SeqCst), 0);

        dispatcher.dispatch(request(
            "init-1",
            INITIALIZE_METHOD,
            json!({"supported_protocol_versions": [1]}),
        ));
        let invalid_payload = response_value(dispatcher.dispatch(request(
            "status-invalid-payload",
            STATUS_METHOD,
            json!({"unexpected": "raw-secret"}),
        )));
        assert_eq!(invalid_payload["error"]["code"], "invalid_payload");
        assert_eq!(read_attempts.load(Ordering::SeqCst), 0);

        let mut status_request = request("status-read-failure", STATUS_METHOD, json!({}));
        status_request.session_id = Some("session-1".to_string());
        let read_failure = response_value(dispatcher.dispatch(status_request));
        assert_eq!(read_failure["request_id"], "status-read-failure");
        assert_eq!(read_failure["session_id"], "session-1");
        assert_eq!(read_failure["method"], STATUS_METHOD);
        assert!(read_failure["payload"].is_null());
        assert_eq!(read_failure["error"]["code"], "internal_error");
        assert_eq!(
            read_failure["error"]["message"],
            ServiceErrorCode::InternalError.message()
        );
        assert!(!read_failure.to_string().contains("/private/auth.json"));
        assert!(!read_failure.to_string().contains("raw-secret"));
        assert_eq!(read_attempts.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn repeated_successful_initialization_keeps_service_ready() {
        let mut dispatcher = dispatcher(false);
        for id in ["init-1", "init-2"] {
            let response = response_value(dispatcher.dispatch(request(
                id,
                INITIALIZE_METHOD,
                json!({"supported_protocol_versions": [1]}),
            )));
            assert_eq!(response["request_id"], id);
            assert!(response["error"].is_null());
        }

        let status =
            response_value(dispatcher.dispatch(request("status-1", STATUS_METHOD, json!({}))));
        assert_eq!(status["payload"]["service"], "ready");
    }

    #[test]
    fn initialize_rejects_unknown_capability_without_leaking_request_data() {
        let mut dispatcher = dispatcher(false);
        let value = response_value(dispatcher.dispatch(request(
            "init-1",
            INITIALIZE_METHOD,
            json!({
                "supported_protocol_versions": [1],
                "requested_capabilities": ["future.secret-token"]
            }),
        )));

        assert_eq!(value["error"]["code"], "unsupported_capability");
        assert_eq!(
            value["error"]["message"],
            ServiceErrorCode::UnsupportedCapability.message()
        );
        assert!(!value.to_string().contains("future.secret-token"));
    }

    #[test]
    fn dispatcher_rejects_wrong_version_and_unknown_operation_with_correlation() {
        let mut dispatcher = dispatcher(false);
        let mut wrong_version = request("version-1", STATUS_METHOD, json!({}));
        wrong_version.protocol_version = 99;
        let version_outbound = dispatcher.dispatch(wrong_version);
        assert!(matches!(
            dispatcher.begin_request("version-1"),
            Err(ServiceErrorCode::DuplicateRequestId)
        ));
        let version = response_value(version_outbound);
        assert_eq!(version["error"]["code"], "unsupported_version");
        assert_eq!(version["request_id"], "version-1");

        let unknown = response_value(dispatcher.dispatch(request(
            "unknown-1",
            "not-an-operation",
            json!({}),
        )));
        assert_eq!(unknown["error"]["code"], "unsupported_operation");
        assert_eq!(unknown["request_id"], "unknown-1");
    }

    #[test]
    fn duplicate_request_id_is_rejected_only_while_the_first_request_is_in_flight() {
        let mut dispatcher = dispatcher(false);
        let first = dispatcher.begin_request("same-id").unwrap();
        let duplicate = response_value(dispatcher.dispatch(request(
            "same-id",
            INITIALIZE_METHOD,
            json!({"supported_protocol_versions": [1]}),
        )));
        assert_eq!(duplicate["error"]["code"], "duplicate_request_id");
        assert_eq!(
            duplicate["error"]["message"],
            ServiceErrorCode::DuplicateRequestId.message()
        );

        drop(first);
        let accepted = response_value(dispatcher.dispatch(request(
            "same-id",
            INITIALIZE_METHOD,
            json!({"supported_protocol_versions": [1]}),
        )));
        assert!(accepted["error"].is_null());
    }

    #[test]
    fn reserved_request_id_can_be_consumed_after_async_work() {
        let mut dispatcher = dispatcher(false);
        let guard = dispatcher.begin_request("async-id").unwrap();
        let outbound = dispatcher.dispatch_with_request_id(
            request(
                "async-id",
                INITIALIZE_METHOD,
                json!({"supported_protocol_versions": [1]}),
            ),
            guard,
        );
        assert_eq!(outbound.messages().len(), 1);
        assert!(matches!(
            dispatcher.begin_request("async-id"),
            Err(ServiceErrorCode::DuplicateRequestId)
        ));
        assert_eq!(response_value(outbound)["request_id"], "async-id");
        assert!(dispatcher.begin_request("async-id").is_ok());
    }
}
