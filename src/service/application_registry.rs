//! Limited, explicitly negotiated memory-only session callback registry.
use super::*;
use std::sync::Weak;

pub(in crate::service) const SESSION_PROFILE: &str = "application_callbacks_session_v1";
pub(in crate::service) const RESOURCE_METHODS: [&str; 4] = [
    "session.resources.register",
    "session.resources.list",
    "session.resources.unregister",
    "session.resources.clear",
];
const MAX_SNAPSHOTS: usize = 256;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_SNAPSHOT_BYTES: usize = 32768;
const REGISTRY_IDLE_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Resource {
    Tool {
        contract: Arc<Contract>,
    },
    Skill {
        name: String,
        description: String,
        content: String,
    },
}
impl Resource {
    fn name(&self) -> &str {
        match self {
            Self::Tool { contract } => &contract.name,
            Self::Skill { name, .. } => name,
        }
    }
    fn descriptor(&self) -> Value {
        let bytes = serde_json::to_vec(self).expect("serializable resource");
        json!({"name":self.name(),"kind":match self {Self::Tool {..}=>"tool",Self::Skill {..}=>"skill"},
            "revision_sha256":crate::hex::lower_hex(Sha256::digest(&bytes)),"captured_bytes":bytes.len()})
    }
}
struct Snapshot {
    revision: String,
    resources: BTreeMap<String, Resource>,
    bytes: usize,
    skill: Option<Arc<str>>,
}
#[derive(Default)]
pub(in crate::service) struct Registry {
    sessions: HashMap<String, Arc<Snapshot>>,
    retained: Vec<Weak<Snapshot>>,
    idle_since: HashMap<String, Instant>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Register {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_registry_revision: Option<String>,
    resource: Resource,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Unregister {
    expected_registry_revision: String,
    name: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Clear {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_registry_revision: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    expected_registry_revision: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    executor_id: Option<String>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    executor_generation: Option<u64>,
}

#[derive(Clone)]
pub(in crate::service) struct CapturedTurn {
    turns: Vec<InlineTurn>,
    pub skill: Option<Arc<str>>,
    snapshot: Option<Arc<Snapshot>>,
}
impl CapturedTurn {
    pub fn validate_executor(
        &self,
        state: &ApplicationState,
        connection: &str,
    ) -> Result<(), Code> {
        for turn in &self.turns {
            state.authorize(connection, &turn.executor_id, turn.executor_generation)?;
        }
        Ok(())
    }
    pub fn inline(turn: InlineTurn) -> Self {
        Self {
            skill: turn.skill.clone(),
            turns: vec![turn],
            snapshot: None,
        }
    }
    pub fn validate_catalog(
        &self,
        runtime: &super::super::runtime::ServiceRuntime,
    ) -> Result<(), Code> {
        if let Some(snapshot) = &self.snapshot {
            for name in snapshot.resources.keys() {
                validate_catalog_name(name, runtime)?;
            }
        } else {
            for turn in &self.turns {
                turn.validate_catalog(runtime)?;
            }
        }
        Ok(())
    }
    pub fn manifest(&self) -> Value {
        match &self.snapshot {
            None => self.turns[0].manifest(),
            Some(snapshot) => {
                json!({"profile":SESSION_PROFILE,"registry_revision":snapshot.revision,
                "resources":snapshot.resources.values().map(Resource::descriptor).collect::<Vec<_>>(),
                "tools":self.turns.iter().map(InlineTurn::manifest).collect::<Vec<_>>() })
            }
        }
    }
    pub fn tools(
        &self,
        state: SharedApplicationState,
        session: String,
        turn: String,
    ) -> ApplicationTools {
        let tools: Vec<_> = self
            .turns
            .iter()
            .map(|captured| captured.tools(Arc::clone(&state), session.clone(), turn.clone()))
            .collect();
        let snapshot = self.snapshot.clone();
        ApplicationTools {
            definitions: tools
                .iter()
                .flat_map(|tool| tool.definitions.clone())
                .collect(),
            manifest: self.manifest(),
            callback: Arc::new(move |name, arguments, context| {
                // Keep the exact accepted resource bytes charged until the worker drops its tools.
                let _retained = &snapshot;
                let tool = tools
                    .iter()
                    .find(|tool| tool.handles(name))
                    .expect("dispatch checks application tool name");
                (tool.callback)(name, arguments, context)
            }),
        }
    }
}

pub(super) fn validate_catalog_name(
    name: &str,
    runtime: &super::super::runtime::ServiceRuntime,
) -> Result<(), Code> {
    if runtime
        .skills
        .skills
        .keys()
        .any(|candidate| candidate.eq_ignore_ascii_case(name))
        || crate::config::disabled_tool_names_from_settings(&runtime.settings)
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(name))
    {
        return Err(Code::InvalidPayload);
    }
    Ok(())
}
pub(super) fn validate_resource_name(name: &str) -> Result<(), Code> {
    if name.is_empty()
        || name.len() > 48
        || !name.as_bytes()[0].is_ascii_lowercase()
        || !name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        || name.starts_with("mcp_")
        || crate::tools::ToolCapability::from_dispatch_name(name).is_some()
    {
        return Err(Code::InvalidPayload);
    }
    Ok(())
}
impl Registry {
    /// Only the coordinator knows whether an older revision is pinned by work.
    pub fn expire_idle(&mut self, now: Instant, protected: impl Fn(&str) -> bool) {
        self.sessions.retain(|session, _| {
            if protected(session) {
                self.idle_since.remove(session);
                return true;
            }
            let since = self.idle_since.entry(session.clone()).or_insert(now);
            now.saturating_duration_since(*since) < REGISTRY_IDLE_TIMEOUT
        });
        self.idle_since
            .retain(|session, _| self.sessions.contains_key(session));
        self.retained.retain(|snapshot| snapshot.strong_count() > 0);
    }
    pub fn nonempty(&self, session: &str) -> bool {
        self.sessions
            .get(session)
            .is_some_and(|snapshot| !snapshot.resources.is_empty())
    }
    pub fn route(
        &mut self,
        session: &str,
        method: &str,
        payload: &Value,
        runtime: &super::super::runtime::ServiceRuntime,
    ) -> Result<Value, Code> {
        if method == "session.resources.list" {
            if payload != &json!({}) {
                return Err(Code::InvalidPayload);
            }
            return Ok(match self.sessions.get(session) {
                Some(snapshot) => {
                    json!({"registry_revision":snapshot.revision,"entries":snapshot.resources.values().map(Resource::descriptor).collect::<Vec<_>>()})
                }
                None => json!({"registry_revision":null,"entries":[]}),
            });
        }
        let mut resources = self
            .sessions
            .get(session)
            .map(|s| s.resources.clone())
            .unwrap_or_default();
        let expected = match method {
            "session.resources.register" => {
                let params: Register = decode(payload)?;
                validate_resource_name(params.resource.name())?;
                validate_catalog_name(params.resource.name(), runtime)?;
                match &params.resource {
                    Resource::Tool { contract } => validate_contract(contract)?,
                    Resource::Skill {
                        description,
                        content,
                        ..
                    } => {
                        if description.len() > 512
                            || content.len() > 16384
                            || content.contains('\0')
                        {
                            return Err(Code::InvalidPayload);
                        }
                    }
                }
                resources.insert(params.resource.name().to_owned(), params.resource);
                params.expected_registry_revision
            }
            "session.resources.unregister" => {
                let params: Unregister = decode(payload)?;
                if resources.remove(&params.name).is_none() {
                    return Err(Code::InvalidPayload);
                }
                Some(params.expected_registry_revision)
            }
            "session.resources.clear" => {
                let params: Clear = decode(payload)?;
                resources.clear();
                params.expected_registry_revision
            }
            _ => return Err(Code::UnsupportedOperation),
        };
        if self.sessions.get(session).map(|s| s.revision.as_str()) != expected.as_deref() {
            return Err(Code::InvalidPayload);
        }
        if resources.is_empty() {
            self.sessions.remove(session);
            self.idle_since.remove(session);
            return Ok(json!({"registry_revision":null}));
        }
        let bytes = serde_json::to_vec(&resources)
            .map_err(|_| Code::InternalError)?
            .len();
        let tools = resources
            .values()
            .filter(|r| matches!(r, Resource::Tool { .. }))
            .count();
        let skill_bytes: usize = resources
            .values()
            .map(|r| match r {
                Resource::Skill { content, .. } => content.len() + 1,
                _ => 0,
            })
            .sum();
        if tools > 16
            || resources.len() - tools > 16
            || bytes > MAX_SNAPSHOT_BYTES
            || skill_bytes > 16384
        {
            return Err(Code::LimitExceeded);
        }
        // Build instructions once per revision, not once per tool or callback.
        let skill = resources
            .values()
            .filter_map(|resource| match resource {
                Resource::Skill { content, .. } => Some(content.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        let skill: Option<Arc<str>> = (!skill.is_empty()).then(|| Arc::from(skill));
        // Serialized resources and their combined instruction allocation are both retained.
        let bytes = bytes + skill.as_ref().map_or(0, |skill| skill.len());
        self.retained.retain(|entry| entry.strong_count() > 0);
        let retained_bytes: usize = self
            .retained
            .iter()
            .filter_map(Weak::upgrade)
            .map(|s| s.bytes)
            .sum();
        let retained_resources: usize = self
            .retained
            .iter()
            .filter_map(Weak::upgrade)
            .map(|s| s.resources.len())
            .sum();
        // Reserve replacement peak as well as snapshots pinned by admission/active workers.
        if self.retained.len() >= MAX_SNAPSHOTS
            || retained_bytes + bytes > MAX_BYTES
            || retained_resources + resources.len() > 1024
            || (!self.sessions.contains_key(session) && self.sessions.len() >= 256)
        {
            return Err(Code::LimitExceeded);
        }
        let snapshot = Arc::new(Snapshot {
            revision: uuid::Uuid::new_v4().to_string(),
            resources,
            bytes,
            skill,
        });
        let response = json!({"registry_revision":snapshot.revision});
        self.retained.push(Arc::downgrade(&snapshot));
        self.sessions.insert(session.to_owned(), snapshot);
        Ok(response)
    }
}
impl ApplicationState {
    pub fn capture_session(
        &self,
        connection: &str,
        session: &str,
        payload: &Value,
    ) -> Result<CapturedTurn, Code> {
        let selection: Selection = decode(payload)?;
        let snapshot = self
            .registry
            .sessions
            .get(session)
            .ok_or(Code::InvalidPayload)?;
        if selection.expected_registry_revision != snapshot.revision {
            return Err(Code::InvalidPayload);
        }
        let skill = snapshot.skill.clone();
        let contracts: Vec<_> = snapshot
            .resources
            .values()
            .filter_map(|resource| match resource {
                Resource::Tool { contract } => Some(contract),
                _ => None,
            })
            .collect();
        let mut turns = Vec::new();
        if contracts.is_empty() {
            if selection.executor_id.is_some() || selection.executor_generation.is_some() {
                return Err(Code::InvalidPayload);
            }
        } else {
            let executor_id = selection.executor_id.ok_or(Code::InvalidPayload)?;
            let generation = selection.executor_generation.ok_or(Code::InvalidPayload)?;
            self.authorize(connection, &executor_id, generation)?;
            for contract in contracts {
                turns.push(InlineTurn {
                    executor_id: executor_id.clone(),
                    executor_generation: generation,
                    tool: Arc::clone(contract),
                    skill: skill.clone(),
                });
            }
        }
        Ok(CapturedTurn {
            turns,
            skill,
            snapshot: Some(Arc::clone(snapshot)),
        })
    }
}
