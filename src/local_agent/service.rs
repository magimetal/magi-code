//! Host-initiated turns in backend-owned work contexts, with durable at-most-once attempts.
use super::{discovery::incremental::Scan, sessions::Attachment, startup::RuntimeContext};
use crate::{
    cancellation::AgentCancellation,
    persistence::{AtomicWriteCommittedButUndurable, LockHolder, OwnerLock},
    sessions::{SERVICE_ATTEMPTS_DIR, SERVICE_SESSIONS_DIR, SESSION_FILE_MODE, SessionManager},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub(super) const CAPABILITY: &str = "service.turns";
const INPUT_BYTES: usize = 16_384;
const RECORD_BYTES: u64 = 4096;
const RECORD_VERSION: u32 = 1;
const WRITE_ATTEMPTS: usize = 3;

pub(super) fn descriptor() -> Value {
    json!({
        "revision": 1, "input_bytes": INPUT_BYTES, "attempt_key_bytes": 64,
        "attempt_record_bytes": RECORD_BYTES, "attempt_scope": "home_and_workspace",
        "attempt_retention": "until_deleted", "active_runs": 1,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StartParams {
    attempt_key: String,
    #[serde(default)]
    work_session_id: Option<String>,
    input: String,
}
impl StartParams {
    pub(super) fn parse(params: &serde_json::value::RawValue) -> Result<Self, &'static str> {
        let params: Self = super::turns::parse(params)?;
        if !super::valid_id(&params.attempt_key)
            || params.input.len() > INPUT_BYTES
            || params.input.trim().is_empty()
        {
            return Err("invalid_params");
        }
        if let Some(id) = &params.work_session_id {
            super::sessions::validate_id(id)?;
        }
        Ok(params)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LookupParams {
    attempt_key: String,
}
impl LookupParams {
    pub(super) fn parse(params: &serde_json::value::RawValue) -> Result<Self, &'static str> {
        let params: Self = super::turns::parse(params)?;
        if !super::valid_id(&params.attempt_key) {
            return Err("invalid_params");
        }
        Ok(params)
    }
}

/// Kept outside session JSONL so compaction and rotation cannot remove it. Holds no key or input.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u32,
    request: String,
    work_session_id: String,
    run_id: String,
    /// Set durably after the input append and before the first task request or tool.
    started: bool,
    finished: Option<Finished>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Finished {
    outcome: String,
    persistence: String,
    error_code: Option<String>,
}

/// The new record is visible in both cases. Only a confirmed one is known to survive a machine or
/// storage failure.
#[derive(PartialEq, Eq)]
enum Saved {
    Confirmed,
    Unconfirmed,
}

impl Record {
    fn read(path: &Path) -> Result<Option<Self>, &'static str> {
        let file = match crate::persistence::open_regular_file(path, false) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("attempt_unavailable"),
        };
        let bytes = crate::persistence::read_regular_file_bounded(&file, RECORD_BYTES)
            .map_err(|_| "attempt_unavailable")?;
        let record: Self = serde_json::from_slice(&bytes).map_err(|_| "attempt_unavailable")?;
        if record.version != RECORD_VERSION {
            return Err("attempt_unavailable");
        }
        Ok(Some(record))
    }
    fn bytes(&self) -> Result<Vec<u8>, &'static str> {
        serde_json::to_vec(self).map_err(|_| "persistence_failed")
    }
    /// Returns false if the key already has a record. An admission that was suspended after its
    /// checks therefore cannot replace a newer one.
    fn create(&self, path: &Path) -> Result<bool, &'static str> {
        match crate::persistence::atomic_create_private(path, &self.bytes()?) {
            Ok(created) => Ok(created),
            Err(error) if error.is::<AtomicWriteCommittedButUndurable>() => {
                self.replace_confirmed(path).map(|()| true)
            }
            Err(_) => Err("persistence_failed"),
        }
    }
    /// Replaces this run's own record. An error means that the previous record is still visible.
    fn replace(&self, path: &Path) -> Result<Saved, &'static str> {
        let bytes = self.bytes()?;
        let mut saved = Err("persistence_failed");
        // A failed directory sync needs a new write: a second sync alone can report success
        // without covering the first failure.
        for _ in 0..WRITE_ATTEMPTS {
            // Never touch a record that another run now owns.
            if !matches!(Self::read(path), Ok(Some(current)) if current.run_id == self.run_id) {
                return saved;
            }
            match crate::persistence::atomic_write_with_permissions(
                path,
                &bytes,
                Some(SESSION_FILE_MODE),
            ) {
                Ok(()) => return Ok(Saved::Confirmed),
                Err(error) if error.is::<AtomicWriteCommittedButUndurable>() => {
                    saved = Ok(Saved::Unconfirmed);
                }
                Err(_) => {}
            }
        }
        saved
    }
    fn replace_confirmed(&self, path: &Path) -> Result<(), &'static str> {
        match self.replace(path)? {
            Saved::Confirmed => Ok(()),
            Saved::Unconfirmed => Err("persistence_failed"),
        }
    }
    /// The record with its owner. Creates, repairs and locks nothing.
    fn observe(path: &Path) -> Result<Option<(Self, LockHolder)>, &'static str> {
        // An unchanged record on both sides of the probe rules out a start or finish between reads.
        let mut before = Self::read(path)?;
        for _ in 0..3 {
            let lock = match before {
                Some(_) => path,
                None => &admission_path(path),
            };
            let holder =
                crate::persistence::lock_holder(lock).map_err(|_| "attempt_unavailable")?;
            let after = Self::read(path)?;
            if before == after {
                return match after {
                    // An admission is in progress, so a record may be about to appear.
                    None if holder != LockHolder::Gone => Err("busy"),
                    record => Ok(record.map(|record| (record, holder))),
                };
            }
            before = after;
        }
        Err("busy")
    }
    /// The end of the run, once it can no longer change. An owner writes `degraded` first and may
    /// still replace it with `durable`, so that value is final only after the owner is gone.
    fn settled(&self, holder: LockHolder) -> Option<&Finished> {
        self.finished
            .as_ref()
            .filter(|f| holder == LockHolder::Gone || f.persistence != "degraded")
    }
    fn describe(&self, key: &str, holder: LockHolder) -> Value {
        let owner = match holder {
            LockHolder::Live => "live",
            #[cfg(unix)]
            LockHolder::Unconfirmed => "unconfirmed",
            LockHolder::Gone => "none",
        };
        let finished = self.settled(holder);
        let state = match (finished, holder) {
            (Some(_), _) => "finished",
            (None, LockHolder::Gone) if self.started => "interrupted",
            (None, LockHolder::Gone) => "not_started",
            (None, _) => "running",
        };
        // Finishing says how the run ended, never whether an external effect succeeded.
        let effects = if !self.started && state != "running" {
            "none"
        } else {
            "unknown"
        };
        json!({
            "attempt_key": key, "state": state, "owner": owner, "effects": effects,
            "work_session_id": self.work_session_id, "run_id": self.run_id,
            "outcome": finished.map(|f| &f.outcome),
            "persistence": finished.map(|f| &f.persistence),
            "error_code": finished.and_then(|f| f.error_code.as_ref()),
        })
    }
}

/// Only the process that creates the record takes this lock. It holds it from before the first record
/// write until after the last one, so an unfinished record without a holder belongs to a process
/// that is gone.
pub(super) struct Attempt {
    path: PathBuf,
    record: Record,
    _lock: OwnerLock,
}
impl Attempt {
    /// An error stops the run before any task request or tool, whichever record is visible.
    pub(super) fn started(&mut self) -> Result<(), &'static str> {
        let mut record = self.record.clone();
        record.started = true;
        record.replace_confirmed(&self.path)?;
        self.record = record;
        Ok(())
    }
    /// Returns the persistence for the terminal event, never more or less than a lookup will show
    /// while this record stays readable.
    pub(super) fn finished(
        &mut self,
        outcome: &str,
        persistence: &'static str,
        error_code: Option<&str>,
    ) -> &'static str {
        // Saved without the durable claim first. The claim is added only to a confirmed record, so
        // whichever version survives a failure is true.
        let claimed = if persistence == "durable" {
            "degraded"
        } else {
            persistence
        };
        let mut finished = Finished {
            outcome: outcome.to_owned(),
            persistence: claimed.to_owned(),
            error_code: error_code.map(str::to_owned),
        };
        self.record.finished = Some(finished.clone());
        match self.record.replace(&self.path) {
            Ok(Saved::Confirmed) if claimed != persistence => {}
            Ok(_) => return claimed,
            Err(_) => return "degraded",
        }
        finished.persistence = persistence.to_owned();
        self.record.finished = Some(finished);
        match self.record.replace(&self.path) {
            Ok(_) => persistence,
            Err(_) => claimed,
        }
    }
}

pub(super) struct Prepared {
    pub(super) key: String,
    pub(super) prompt: String,
    pub(super) run_id: String,
    pub(super) attachment: Attachment,
    attempt: Attempt,
}

/// The user's attachment and selection, untouched while a work context runs.
pub(super) struct Foreground {
    attachment: Option<Attachment>,
    selection_revision: String,
    selection_details: Value,
}

/// Held while a process checks a key and creates its record. It is apart from the owner's lock, so
/// that a late competitor for a known key never looks like the owner.
fn admission_path(record: &Path) -> PathBuf {
    record.with_extension("admission")
}

fn digest(value: &impl Serialize) -> Result<String, &'static str> {
    let bytes = serde_json::to_vec(value).map_err(|_| "invalid_params")?;
    Ok(crate::support::hex::lower_hex(Sha256::digest(bytes)))
}

impl RuntimeContext {
    fn service_root(&self) -> PathBuf {
        self.launch.config.paths.sessions.join(SERVICE_SESSIONS_DIR)
    }
    fn attempt_path(&self, key: &str) -> Result<PathBuf, &'static str> {
        let name = digest(&(&self.launch.cwd, key))?;
        Ok(self
            .service_root()
            .join(SERVICE_ATTEMPTS_DIR)
            .join(format!("{name}.json")))
    }

    /// Creates, repairs and locks nothing.
    pub(super) fn lookup_attempt(&self, params: LookupParams) -> Result<Value, &'static str> {
        let key = params.attempt_key;
        let path = self.attempt_path(&key)?;
        for directory in [
            self.service_root(),
            self.service_root().join(SERVICE_ATTEMPTS_DIR),
        ] {
            match std::fs::symlink_metadata(&directory) {
                Ok(_) => crate::sessions::validate_session_root(&directory)
                    .map_err(|_| "attempt_unavailable")?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(json!({"attempt_key": key, "state": "not_found"}));
                }
                Err(_) => return Err("attempt_unavailable"),
            }
        }
        Ok(match Record::observe(&path)? {
            Some((record, holder)) => record.describe(&key, holder),
            None => json!({"attempt_key": key, "state": "not_found"}),
        })
    }

    pub(super) fn prepare_service_turn(
        &mut self,
        params: StartParams,
        cancellation: &AgentCancellation,
    ) -> Result<Value, &'static str> {
        let path = self.attempt_path(&params.attempt_key)?;
        let root = self.service_root();
        let attempts = root.join(SERVICE_ATTEMPTS_DIR);
        let sessions = &self.launch.config.paths.sessions;
        Scan::keep_current(self.incremental_discovery.as_mut(), sessions, || {
            for directory in [&root, &attempts] {
                crate::sessions::prepare_session_root(directory)?;
                if let Some(parent) = directory.parent() {
                    crate::persistence::sync_parent_dir(parent)?;
                }
            }
            anyhow::Ok(())
        })
        .map_err(|_| "persistence_failed")?;
        let request = digest(&(&params.work_session_id, &params.input))?;
        // A known key takes no lock at all.
        let mut known = Record::read(&path)?;
        let mut admission = None;
        if known.is_none() {
            admission = OwnerLock::try_acquire(&admission_path(&path))
                .map_err(|_| "attempt_unavailable")?;
            known = Record::read(&path)?;
        }
        if let Some(record) = known {
            if record.request != request {
                return Err("attempt_conflict");
            }
            let (record, holder) = Record::observe(&path)?.ok_or("attempt_unavailable")?;
            if holder == LockHolder::Gone {
                // Cleanup only: the answer above does not depend on it.
                for lock in [&path, &admission_path(&path)] {
                    let _ = crate::persistence::clear_dead_owner(lock);
                }
            }
            return Ok(json!({
                "accepted": false, "duplicate": true,
                "attempt": record.describe(&params.attempt_key, holder),
            }));
        }
        // Kept until the record exists. After that, every later admission stops at the check above.
        let _admission = admission.ok_or("busy")?;
        let lock = OwnerLock::try_acquire(&path)
            .map_err(|_| "attempt_unavailable")?
            .ok_or("busy")?;
        let manager = SessionManager::new(root);
        let (session, durable) = match &params.work_session_id {
            None => (manager.create().map_err(|_| "session_invalid")?, false),
            Some(id) => {
                let session = super::sessions::open_saved(&manager, id)?;
                (session.reuse_writer(&self.work_writers), true)
            }
        };
        let attachment = self.load_attachment(session, durable, cancellation)?;
        crate::sessions::session_engine_binding(&attachment.session)
            .map_err(|_| "session_invalid")?
            .ensure_provider_can_continue(attachment.config.provider_id())
            .map_err(|_| "selection_invalid")?;
        cancellation.check().map_err(|_| "operation_cancelled")?;
        let record = Record {
            version: RECORD_VERSION,
            request,
            work_session_id: attachment.session.id().to_owned(),
            run_id: uuid::Uuid::new_v4().to_string(),
            started: false,
            finished: None,
        };
        // Durable before any provider or tool work. A lost reply can now be looked up.
        if !record.create(&path)? {
            return Err("busy");
        }
        let selected =
            crate::providers::ProviderSelection::from_config_without_auth(&attachment.config);
        let result = json!({
            "accepted": true, "duplicate": false, "attempt_key": params.attempt_key,
            "work_session_id": record.work_session_id, "run_id": record.run_id,
            "provider": super::safe_name(&selected.provider),
            "model": super::safe_name(&selected.model),
            "notices": attachment.notices,
        });
        self.service = Some(Box::new(Prepared {
            key: params.attempt_key,
            prompt: crate::agent::service_input::frame(&params.input),
            run_id: record.run_id.clone(),
            attachment,
            attempt: Attempt {
                path,
                record,
                _lock: lock,
            },
        }));
        Ok(result)
    }

    pub(super) fn enter_service(&mut self, prepared: Prepared) -> (Foreground, Attempt) {
        let foreground = Foreground {
            attachment: self.attachment.replace(prepared.attachment),
            selection_revision: self.selection_revision.clone(),
            selection_details: self.selection_details.clone(),
        };
        self.refresh_selection_status();
        (foreground, prepared.attempt)
    }

    pub(super) fn leave_service(&mut self, foreground: Foreground) {
        if let Some(work) = self.attachment.take()
            && let Some(writer) = work.session.retained_writer()
        {
            writer.add_to(&mut self.work_writers);
        }
        self.attachment = foreground.attachment;
        self.selection_revision = foreground.selection_revision;
        self.selection_details = foreground.selection_details;
    }
}
