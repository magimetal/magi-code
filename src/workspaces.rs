//! Persistent logical workspaces stored under `CONFIG_DIR/workspaces`.
//!
//! Layout (managed dirs `0700`, manifests `0600`; copy contents retain source modes):
//!
//! ```text
//! workspaces/
//!   ..registry.lock                     creation/recovery lock
//!   <workspace_id>/workspace.json       WorkspaceManifest (current root revision, settings)
//!   <workspace_id>/instances/<id>.json  ActiveInstanceManifest (immutable root snapshot)
//!   <workspace_id>/copies/<id>/<alias>/ Independent Git/folder working copies
//! ```
//!
//! Records carry `format_version`; records without it or with another version are reported
//! as incompatible and never rewritten, repaired, or deleted. Workspaces publish by renaming a
//! fully written staging directory; instance and root edits use atomic file replacement, so an
//! interruption leaves either the previous or the next record. `recover` removes abandoned
//! staging directories and temporary files. Workspace selection takes IDs, never the process
//! cwd; histories stay in the session store and are referenced by `HistoryId`.

mod copies;
mod inventory;
pub(crate) mod runtime;
mod setup;
pub(crate) fn random_session_name() -> String {
    const WORDS: [&str; 16] = [
        "amber", "birch", "cedar", "dawn", "elm", "fern", "grove", "harbor", "iris", "jade",
        "kite", "lake", "maple", "north", "oak", "pine",
    ];
    let bytes = *uuid::Uuid::new_v4().as_bytes();
    format!(
        "{}-{}-{}",
        WORDS[usize::from(bytes[0] % 16)],
        WORDS[usize::from(bytes[1] % 16)],
        WORDS[usize::from(bytes[2] % 16)]
    )
}

pub(crate) fn validate_display_name(name: &str) -> anyhow::Result<()> {
    anyhow::ensure!(!name.trim().is_empty(), "Name cannot be empty");
    anyhow::ensure!(
        name.chars().count() <= 120 && !name.chars().any(char::is_control),
        "Name must contain at most 120 printable characters"
    );
    Ok(())
}
pub(crate) use inventory::WorkspaceInventory;

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::persistence::{
    CrossProcessFileLock, atomic_write_with_permissions, open_regular_file,
    read_regular_file_bounded, sync_parent_dir,
};

pub(crate) const WORKSPACE_FORMAT_VERSION: u32 = 1;
const WORKSPACE_FILE_MODE: u32 = 0o600;
const MANIFEST_MAX_BYTES: u64 = 1024 * 1024;
const WORKSPACE_MANIFEST_FILE: &str = "workspace.json";
const INSTANCES_DIR: &str = "instances";
const REGISTRY_LOCK_TARGET: &str = ".registry";
const STAGING_PREFIX: &str = ".staging-v1-";

macro_rules! uuid_id {
    ($name:ident, $label:literal) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub(crate) struct $name(String);

        impl $name {
            pub(crate) fn generate() -> Self {
                Self(uuid::Uuid::new_v4().to_string())
            }
        }

        impl TryFrom<String> for $name {
            type Error = anyhow::Error;

            fn try_from(value: String) -> anyhow::Result<Self> {
                let parsed = uuid::Uuid::parse_str(&value)
                    .map_err(|_| anyhow::anyhow!(concat!("invalid ", $label, " id")))?;
                Ok(Self(parsed.hyphenated().to_string()))
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> String {
                id.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(&self.0)
            }
        }
    };
}

uuid_id!(WorkspaceId, "workspace");
uuid_id!(ActiveInstanceId, "active instance");

/// Session history handle; the value is a validated session ID in the session store.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct HistoryId(String);

impl HistoryId {
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for HistoryId {
    type Error = anyhow::Error;

    fn try_from(value: String) -> anyhow::Result<Self> {
        Ok(Self(crate::sessions::validate_session_id(value)?))
    }
}

impl From<HistoryId> for String {
    fn from(id: HistoryId) -> String {
        id.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WorkspaceRootKind {
    Git,
    Directory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkspaceRootStatus {
    Present,
    Missing,
}

/// One source root. `alias` is unique within its snapshot and never contains `/`, so
/// alias-qualified names such as `<alias>/<mcp-server>` stay unambiguous.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WorkspaceRoot {
    pub(crate) alias: String,
    /// Canonical original root, used to map copied MCP files back to approval sources.
    pub(crate) source_path: PathBuf,
    pub(crate) kind: WorkspaceRootKind,
}

impl WorkspaceRoot {
    pub(crate) fn status(&self) -> WorkspaceRootStatus {
        if fs::metadata(&self.source_path).is_ok_and(|metadata| metadata.is_dir()) {
            WorkspaceRootStatus::Present
        } else {
            WorkspaceRootStatus::Missing
        }
    }
}

/// Root set at one revision. Instances copy the snapshot at creation and never change it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RootSnapshot {
    pub(crate) revision: u64,
    pub(crate) roots: Vec<WorkspaceRoot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct WorkspaceManifest {
    pub(crate) format_version: u32,
    pub(crate) id: WorkspaceId,
    pub(crate) name: String,
    pub(crate) created_at: DateTime<Utc>,
    pub(crate) updated_at: DateTime<Utc>,
    pub(crate) roots: RootSnapshot,
    /// Workspace-scoped settings, stored with the logical record rather than a project root.
    #[serde(default)]
    pub(crate) settings: Map<String, Value>,
    #[serde(flatten)]
    unknown_fields: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CopiedRoot {
    pub(crate) alias: String,
    pub(crate) source_head: Option<String>,
    /// Local ref created for this instance, never inferred from current HEAD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) owned_branch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ActiveInstanceManifest {
    pub(crate) format_version: u32,
    pub(crate) id: ActiveInstanceId,
    pub(crate) workspace_id: WorkspaceId,
    /// Branch-linked instance name; independent of the generated conversation title.
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) title: Option<String>,
    pub(crate) created_at: DateTime<Utc>,
    pub(crate) updated_at: DateTime<Utc>,
    pub(crate) roots: RootSnapshot,
    /// Present only after every independent working copy has been published.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) copied_roots: Option<Vec<CopiedRoot>>,
    #[serde(default)]
    pub(crate) history_id: Option<HistoryId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) removed_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) previous_history_ids: Vec<HistoryId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) history_loaded_at: Option<DateTime<Utc>>,
    #[serde(flatten)]
    unknown_fields: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum IncompatibleWorkspaceRecord {
    Legacy,
    Unsupported(u64),
}

#[derive(Debug)]
pub(crate) struct IncompatibleWorkspaceRecordError {
    path: PathBuf,
    format: IncompatibleWorkspaceRecord,
}

impl std::fmt::Display for IncompatibleWorkspaceRecordError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let format = match self.format {
            IncompatibleWorkspaceRecord::Legacy => "an unversioned format".to_string(),
            IncompatibleWorkspaceRecord::Unsupported(version) => {
                format!("unsupported format version {version}")
            }
        };
        write!(
            formatter,
            "workspace record {} uses {format}; it is kept unchanged but cannot be used by this version",
            self.path.display()
        )
    }
}

impl std::error::Error for IncompatibleWorkspaceRecordError {}

pub(crate) fn is_incompatible_workspace_record_error(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<IncompatibleWorkspaceRecordError>()
        .is_some()
}

#[derive(Debug, Default)]
pub(crate) struct WorkspaceListReport {
    pub(crate) workspaces: Vec<WorkspaceManifest>,
    /// Directory names whose manifests are kept untouched due to an incompatible format.
    pub(crate) incompatible: Vec<String>,
    pub(crate) diagnostics: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct WorkspaceRecoveryReport {
    pub(crate) removed_staging_dirs: usize,
    pub(crate) removed_temp_files: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct WorkspaceStore {
    root: PathBuf,
}

impl WorkspaceStore {
    pub(crate) fn for_config_root(config_root: &Path) -> Self {
        Self {
            root: config_root.join("workspaces"),
        }
    }

    pub(crate) fn create_workspace(
        &self,
        name: &str,
        root_paths: &[PathBuf],
    ) -> anyhow::Result<WorkspaceManifest> {
        let name = required_name(name, "workspace")?;
        let mut roots = Vec::new();
        for path in root_paths {
            push_root(&mut roots, path)?;
        }
        let now = Utc::now();
        let manifest = WorkspaceManifest {
            format_version: WORKSPACE_FORMAT_VERSION,
            id: WorkspaceId::generate(),
            name,
            created_at: now,
            updated_at: now,
            roots: RootSnapshot { revision: 1, roots },
            settings: Map::new(),
            unknown_fields: Map::new(),
        };
        create_private_dir(&self.root)?;
        if let Some(parent) = self.root.parent() {
            sync_parent_dir(parent)?;
        }
        let _registry = CrossProcessFileLock::acquire(&self.root.join(REGISTRY_LOCK_TARGET))?;
        let staging = self.root.join(format!("{STAGING_PREFIX}{}", manifest.id));
        create_private_dir(&staging.join(INSTANCES_DIR))?;
        sync_parent_dir(&staging.join(INSTANCES_DIR))?;
        write_record(&staging.join(WORKSPACE_MANIFEST_FILE), &manifest)?;
        // Publication point: the workspace becomes visible only once fully written.
        fs::rename(&staging, self.workspace_dir(&manifest.id))?;
        sync_parent_dir(&self.root).map_err(|error| anyhow::anyhow!(
            "workspace {} published but directory sync failed; durability is uncertain: {error}",
            manifest.id
        ))?;
        Ok(manifest)
    }

    pub(crate) fn read_workspace(&self, id: &WorkspaceId) -> anyhow::Result<WorkspaceManifest> {
        crate::sessions::validate_session_root(&self.root)?;
        crate::sessions::validate_session_root(&self.workspace_dir(id))?;
        let manifest: WorkspaceManifest = read_record(&self.workspace_manifest_path(id))?;
        anyhow::ensure!(
            &manifest.id == id,
            "workspace manifest identity does not match its path"
        );
        validate_root_snapshot(&manifest.roots)?;
        Ok(manifest)
    }

    pub(crate) fn list_workspaces(&self) -> anyhow::Result<WorkspaceListReport> {
        let mut report = WorkspaceListReport::default();
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(report),
            Err(error) => return Err(error.into()),
        };
        crate::sessions::validate_session_root(&self.root)?;
        for entry in entries {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(id) = WorkspaceId::try_from(name.clone()) else {
                report
                    .diagnostics
                    .push(format!("ignored unexpected workspace entry {name}"));
                continue;
            };
            match self.read_workspace(&id) {
                Ok(manifest) => report.workspaces.push(manifest),
                Err(error) if is_incompatible_workspace_record_error(&error) => {
                    report.incompatible.push(name);
                }
                Err(error) => report
                    .diagnostics
                    .push(format!("failed to read workspace {name}: {error}")),
            }
        }
        report
            .workspaces
            .sort_by_key(|workspace| workspace.created_at);
        report.incompatible.sort();
        Ok(report)
    }

    /// Adds a root and bumps the revision. Existing instances keep their snapshots.
    pub(crate) fn add_root(
        &self,
        id: &WorkspaceId,
        path: &Path,
    ) -> anyhow::Result<WorkspaceManifest> {
        self.update_workspace(id, |manifest| {
            push_root(&mut manifest.roots.roots, path)?;
            manifest.roots.revision = manifest
                .roots
                .revision
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("workspace root revision exhausted"))?;
            Ok(())
        })
    }

    pub(crate) fn remove_root(
        &self,
        id: &WorkspaceId,
        alias: &str,
    ) -> anyhow::Result<WorkspaceManifest> {
        self.update_workspace(id, |manifest| {
            let before = manifest.roots.roots.len();
            manifest.roots.roots.retain(|root| root.alias != alias);
            if manifest.roots.roots.len() == before {
                anyhow::bail!("workspace has no root with alias {alias}");
            }
            manifest.roots.revision = manifest
                .roots
                .revision
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("workspace root revision exhausted"))?;
            Ok(())
        })
    }

    pub(crate) fn update_settings(
        &self,
        id: &WorkspaceId,
        settings: Map<String, Value>,
    ) -> anyhow::Result<WorkspaceManifest> {
        self.update_workspace(id, |manifest| {
            manifest.settings = settings;
            Ok(())
        })
    }

    /// Persists an empty instance, before any history exists, snapshotting the current roots.
    pub(crate) fn create_instance(
        &self,
        workspace_id: &WorkspaceId,
        name: &str,
    ) -> anyhow::Result<ActiveInstanceManifest> {
        let name = required_name(name, "instance")?;
        self.read_workspace(workspace_id)?;
        let _lock = CrossProcessFileLock::acquire(&self.workspace_manifest_path(workspace_id))?;
        crate::sessions::validate_session_root(
            &self.workspace_dir(workspace_id).join(INSTANCES_DIR),
        )?;
        let workspace = self.read_workspace(workspace_id)?;
        let now = Utc::now();
        let instance = ActiveInstanceManifest {
            format_version: WORKSPACE_FORMAT_VERSION,
            id: ActiveInstanceId::generate(),
            workspace_id: workspace.id,
            name,
            title: None,
            created_at: now,
            updated_at: now,
            roots: workspace.roots,
            copied_roots: None,
            history_id: None,
            removed_at: None,
            previous_history_ids: Vec::new(),
            history_loaded_at: None,
            unknown_fields: Map::new(),
        };
        write_record(&self.instance_path(workspace_id, &instance.id), &instance)?;
        Ok(instance)
    }

    pub(crate) fn read_instance(
        &self,
        workspace_id: &WorkspaceId,
        id: &ActiveInstanceId,
    ) -> anyhow::Result<ActiveInstanceManifest> {
        self.read_workspace(workspace_id)?;
        crate::sessions::validate_session_root(
            &self.workspace_dir(workspace_id).join(INSTANCES_DIR),
        )?;
        let instance: ActiveInstanceManifest = read_record(&self.instance_path(workspace_id, id))?;
        anyhow::ensure!(
            &instance.id == id && &instance.workspace_id == workspace_id,
            "instance manifest identity does not match its path"
        );
        validate_root_snapshot(&instance.roots)?;
        if let Some(copies) = &instance.copied_roots {
            anyhow::ensure!(
                copies.len() == instance.roots.roots.len(),
                "incomplete copied root manifest"
            );
            for (copy, root) in copies.iter().zip(&instance.roots.roots) {
                anyhow::ensure!(
                    copy.alias == root.alias,
                    "copied root alias does not match source snapshot"
                );
                anyhow::ensure!(
                    match (root.kind, &copy.source_head) {
                        (WorkspaceRootKind::Directory, None) => true,
                        (WorkspaceRootKind::Git, Some(head)) =>
                            matches!(head.len(), 40 | 64)
                                && head.bytes().all(|byte| byte.is_ascii_hexdigit()),
                        _ => false,
                    },
                    "invalid captured Git HEAD"
                );
            }
        }
        Ok(instance)
    }

    pub(crate) fn list_instances(
        &self,
        workspace_id: &WorkspaceId,
    ) -> anyhow::Result<(Vec<ActiveInstanceManifest>, Vec<String>)> {
        self.read_workspace(workspace_id)?;
        crate::sessions::validate_session_root(
            &self.workspace_dir(workspace_id).join(INSTANCES_DIR),
        )?;
        let mut instances = Vec::new();
        let mut incompatible = Vec::new();
        let dir = self.workspace_dir(workspace_id).join(INSTANCES_DIR);
        for entry in fs::read_dir(dir)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            let Some(stem) = name
                .strip_suffix(".json")
                .filter(|_| !name.starts_with('.'))
            else {
                continue;
            };
            let Ok(id) = ActiveInstanceId::try_from(stem.to_string()) else {
                continue;
            };
            match self.read_instance(workspace_id, &id) {
                Ok(instance) => instances.push(instance),
                Err(error) if is_incompatible_workspace_record_error(&error) => {
                    incompatible.push(name);
                }
                Err(error) => incompatible.push(format!("{name}: {error}")),
            }
        }
        instances.sort_by_key(|instance| instance.created_at);
        incompatible.sort();
        Ok((instances, incompatible))
    }

    /// Associates a history once; a different history for the same instance is rejected.
    pub(crate) fn attach_history(
        &self,
        workspace_id: &WorkspaceId,
        id: &ActiveInstanceId,
        history_id: HistoryId,
    ) -> anyhow::Result<ActiveInstanceManifest> {
        let _registry = CrossProcessFileLock::acquire(&self.root.join(REGISTRY_LOCK_TARGET))?;
        for workspace in self.list_workspaces()?.workspaces {
            if &workspace.id == workspace_id {
                continue;
            }
            anyhow::ensure!(
                !self
                    .list_instances(&workspace.id)?
                    .0
                    .iter()
                    .any(|instance| instance
                        .history_id
                        .iter()
                        .chain(&instance.previous_history_ids)
                        .any(|id| id == &history_id)),
                "history belongs to another workspace"
            );
        }
        self.update_instance(workspace_id, id, |instance| {
            match &instance.history_id {
                Some(existing) if existing != &history_id => {
                    anyhow::bail!("instance already has history {}", existing.as_str())
                }
                _ => instance.history_id = Some(history_id),
            }
            Ok(())
        })
    }

    pub(crate) fn set_instance_title(
        &self,
        workspace_id: &WorkspaceId,
        id: &ActiveInstanceId,
        title: &str,
    ) -> anyhow::Result<ActiveInstanceManifest> {
        let title = required_name(title, "title")?;
        self.update_instance(workspace_id, id, |instance| {
            instance.title = Some(title);
            Ok(())
        })
    }

    /// Removes staging directories and temporary files left by interrupted publication.
    pub(crate) fn recover(&self) -> anyhow::Result<WorkspaceRecoveryReport> {
        let mut report = WorkspaceRecoveryReport::default();
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(report),
            Err(error) => return Err(error.into()),
        };
        crate::sessions::validate_session_root(&self.root)?;
        let _registry = CrossProcessFileLock::acquire(&self.root.join(REGISTRY_LOCK_TARGET))?;
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let file_type = entry.file_type()?;
            if name
                .strip_prefix(STAGING_PREFIX)
                .is_some_and(|suffix| WorkspaceId::try_from(suffix.to_string()).is_ok())
                && file_type.is_dir()
            {
                // Versioned staging namespace belongs to this format only.
                if let Err(error) =
                    read_record::<WorkspaceManifest>(&entry.path().join(WORKSPACE_MANIFEST_FILE))
                    && is_incompatible_workspace_record_error(&error)
                {
                    continue;
                }
                fs::remove_dir_all(entry.path())?;
                report.removed_staging_dirs += 1;
                continue;
            }
            let Ok(id) = WorkspaceId::try_from(name) else {
                continue;
            };
            if !file_type.is_dir() {
                continue;
            }
            if self.read_workspace(&id).is_err() {
                continue;
            }
            let _lock = CrossProcessFileLock::acquire(&self.workspace_manifest_path(&id))?;
            if self.read_workspace(&id).is_err() {
                continue;
            }
            let dir = self.workspace_dir(&id);
            report.removed_staging_dirs += self.recover_copies(&id)?;
            report.removed_temp_files +=
                remove_temp_files(&dir, |name| name == WORKSPACE_MANIFEST_FILE)?;
            let instances_dir = dir.join(INSTANCES_DIR);
            crate::sessions::validate_session_root(&instances_dir)?;
            report.removed_temp_files += remove_temp_files(&instances_dir, |name| {
                name.strip_suffix(".json")
                    .and_then(|stem| ActiveInstanceId::try_from(stem.to_string()).ok())
                    .is_some_and(|instance_id| {
                        self.read_instance(&id, &instance_id).is_ok()
                            || fs::symlink_metadata(self.instance_path(&id, &instance_id))
                                .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
                    })
            })?;
        }
        sync_parent_dir(&self.root)?;
        Ok(report)
    }

    fn update_workspace(
        &self,
        id: &WorkspaceId,
        edit: impl FnOnce(&mut WorkspaceManifest) -> anyhow::Result<()>,
    ) -> anyhow::Result<WorkspaceManifest> {
        let path = self.workspace_manifest_path(id);
        self.read_workspace(id)?;
        let _lock = CrossProcessFileLock::acquire(&path)?;
        let mut manifest = self.read_workspace(id)?;
        edit(&mut manifest)?;
        manifest.updated_at = Utc::now();
        write_record(&path, &manifest)?;
        Ok(manifest)
    }

    fn update_instance(
        &self,
        workspace_id: &WorkspaceId,
        id: &ActiveInstanceId,
        edit: impl FnOnce(&mut ActiveInstanceManifest) -> anyhow::Result<()>,
    ) -> anyhow::Result<ActiveInstanceManifest> {
        let path = self.instance_path(workspace_id, id);
        // Workspace lock serializes instance edits with creation and temp-file recovery.
        self.read_instance(workspace_id, id)?;
        let _lock = CrossProcessFileLock::acquire(&self.workspace_manifest_path(workspace_id))?;
        let mut instance = self.read_instance(workspace_id, id)?;
        edit(&mut instance)?;
        instance.updated_at = Utc::now();
        write_record(&path, &instance)?;
        Ok(instance)
    }

    fn workspace_dir(&self, id: &WorkspaceId) -> PathBuf {
        self.root.join(&id.0)
    }

    fn workspace_manifest_path(&self, id: &WorkspaceId) -> PathBuf {
        self.workspace_dir(id).join(WORKSPACE_MANIFEST_FILE)
    }

    fn instance_path(&self, workspace_id: &WorkspaceId, id: &ActiveInstanceId) -> PathBuf {
        self.workspace_dir(workspace_id)
            .join(INSTANCES_DIR)
            .join(format!("{id}.json"))
    }
}

/// Collision-free alias from the directory name: lowercase `[a-z0-9_-]`, numeric suffix on clash.
fn unique_root_alias(path: &Path, existing: &[WorkspaceRoot]) -> String {
    let base: String = path
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default()
        .chars()
        .map(|character| match character {
            'a'..='z' | '0'..='9' | '_' | '-' => character,
            _ => '-',
        })
        .collect();
    let base = match base.trim_matches('-') {
        "" => "root".to_string(),
        trimmed => trimmed.to_string(),
    };
    let taken = |alias: &str| existing.iter().any(|root| root.alias == alias);
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|suffix| format!("{base}-{suffix}"))
        .find(|alias| !taken(alias))
        .expect("unbounded suffix search always finds a free alias")
}

fn push_root(roots: &mut Vec<WorkspaceRoot>, path: &Path) -> anyhow::Result<()> {
    if !path.is_absolute() {
        anyhow::bail!("workspace root must be an absolute path");
    }
    // Missing directories are allowed; they keep their normalized path and report Missing.
    let source_path = match fs::canonicalize(path) {
        Ok(path) => {
            anyhow::ensure!(path.is_dir(), "workspace root must be a directory");
            path
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            crate::path_utils::lexical_normalize(path)
        }
        Err(error) => return Err(error.into()),
    };
    if roots.iter().any(|root| root.source_path == source_path) {
        anyhow::bail!("workspace already contains root {}", source_path.display());
    }
    let kind = if source_path.join(".git").exists() {
        WorkspaceRootKind::Git
    } else {
        WorkspaceRootKind::Directory
    };
    let alias = unique_root_alias(&source_path, roots);
    roots.push(WorkspaceRoot {
        alias,
        source_path,
        kind,
    });
    Ok(())
}

fn required_name(value: &str, label: &str) -> anyhow::Result<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        anyhow::bail!("{label} name must not be empty");
    }
    Ok(trimmed.to_string())
}

fn create_private_dir(path: &Path) -> anyhow::Result<()> {
    crate::sessions::prepare_session_root(path)
}

fn write_record(path: &Path, record: &impl Serialize) -> anyhow::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(record)?;
    bytes.push(b'\n');
    anyhow::ensure!(
        bytes.len() as u64 <= MANIFEST_MAX_BYTES,
        "workspace record exceeds size limit"
    );
    atomic_write_with_permissions(path, &bytes, Some(WORKSPACE_FILE_MODE))
}

/// Reads a record after checking `format_version`; incompatible files are left untouched.
fn read_record<T: serde::de::DeserializeOwned>(path: &Path) -> anyhow::Result<T> {
    let file = open_regular_file(path, false)?;
    let bytes = read_regular_file_bounded(&file, MANIFEST_MAX_BYTES)?;
    let value: Value = serde_json::from_slice(&bytes)?;
    let incompatible = match value.get("format_version").map(Value::as_u64) {
        Some(Some(version)) if version == u64::from(WORKSPACE_FORMAT_VERSION) => None,
        Some(Some(version)) => Some(IncompatibleWorkspaceRecord::Unsupported(version)),
        _ => Some(IncompatibleWorkspaceRecord::Legacy),
    };
    if let Some(format) = incompatible {
        return Err(IncompatibleWorkspaceRecordError {
            path: path.to_path_buf(),
            format,
        }
        .into());
    }
    Ok(serde_json::from_value(value)?)
}

fn remove_temp_files(dir: &Path, owns_target: impl Fn(&str) -> bool) -> anyhow::Result<usize> {
    let mut removed = 0;
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = name
            .strip_prefix('.')
            .and_then(|name| name.strip_suffix(".tmp"))
        else {
            continue;
        };
        let mut parts = stem.rsplitn(3, '.');
        let valid_suffix = parts
            .next()
            .is_some_and(|stamp| stamp.parse::<u128>().is_ok())
            && parts.next().is_some_and(|pid| pid.parse::<u32>().is_ok());
        let Some(target) = parts.next() else { continue };
        if valid_suffix && owns_target(target) && entry.file_type()?.is_file() {
            // A complete future-format temporary record also belongs to a future build.
            if let Err(error) = read_record::<Value>(&entry.path())
                && is_incompatible_workspace_record_error(&error)
            {
                continue;
            }
            fs::remove_file(entry.path())?;
            removed += 1;
        }
    }
    if removed > 0 {
        sync_parent_dir(dir)?;
    }
    Ok(removed)
}

fn validate_root_snapshot(snapshot: &RootSnapshot) -> anyhow::Result<()> {
    anyhow::ensure!(
        snapshot.revision > 0,
        "workspace root revision must be positive"
    );
    let mut aliases = std::collections::HashSet::new();
    let mut paths = std::collections::HashSet::new();
    for root in &snapshot.roots {
        anyhow::ensure!(
            !root.alias.is_empty()
                && root.alias.bytes().all(|byte| byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || byte == b'_'
                    || byte == b'-')
                && aliases.insert(&root.alias),
            "workspace root aliases must be unique lowercase names"
        );
        anyhow::ensure!(
            root.source_path.is_absolute() && paths.insert(&root.source_path),
            "workspace source paths must be absolute and unique"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn store(temp: &TempDir) -> WorkspaceStore {
        WorkspaceStore::for_config_root(&temp.path().join("config"))
    }

    fn source_dir(temp: &TempDir, relative: &str, git: bool) -> PathBuf {
        let path = temp.path().join(relative);
        fs::create_dir_all(&path).unwrap();
        if git {
            fs::create_dir_all(path.join(".git")).unwrap();
        }
        fs::canonicalize(path).unwrap()
    }

    #[test]
    fn workspace_roots_get_unique_aliases_and_empty_instance_survives_restart() {
        let temp = TempDir::new().unwrap();
        let app = source_dir(&temp, "a/App", true);
        let other_app = source_dir(&temp, "b/app", false);
        let docs = source_dir(&temp, "My Docs", false);
        let workspace = store(&temp)
            .create_workspace("Product", &[app.clone(), other_app.clone(), docs])
            .unwrap();
        let instance = store(&temp)
            .create_instance(&workspace.id, "feature/login")
            .unwrap();

        // Fresh store == process restart; selection is by ID, independent of cwd.
        let restarted = store(&temp);
        let listed = restarted.list_workspaces().unwrap();
        assert_eq!(listed.workspaces, vec![workspace.clone()]);
        let roots = &listed.workspaces[0].roots.roots;
        let summary: Vec<_> = roots
            .iter()
            .map(|root| (root.alias.as_str(), root.kind))
            .collect();
        assert_eq!(
            summary,
            [
                ("app", WorkspaceRootKind::Git),
                ("app-2", WorkspaceRootKind::Directory),
                ("my-docs", WorkspaceRootKind::Directory),
            ]
        );
        let (instances, incompatible) = restarted.list_instances(&workspace.id).unwrap();
        assert!(incompatible.is_empty());
        assert_eq!(instances, vec![instance.clone()]);
        assert_eq!(instances[0].history_id, None);
        assert_eq!(instances[0].title, None);
        assert_eq!(instances[0].name, "feature/login");

        let titled = restarted
            .set_instance_title(&workspace.id, &instance.id, "Fix login redirect")
            .unwrap();
        assert_eq!(titled.name, "feature/login");
        let history = HistoryId::try_from("session-1".to_string()).unwrap();
        restarted
            .attach_history(&workspace.id, &instance.id, history.clone())
            .unwrap();
        assert!(
            restarted
                .attach_history(
                    &workspace.id,
                    &instance.id,
                    HistoryId::try_from("session-2".to_string()).unwrap()
                )
                .is_err()
        );
        let reread = restarted
            .read_instance(&workspace.id, &instance.id)
            .unwrap();
        assert_eq!(reread.history_id, Some(history));
        assert_eq!(reread.title.as_deref(), Some("Fix login redirect"));
        assert!(HistoryId::try_from("../escape".to_string()).is_err());
    }

    #[test]
    fn root_edits_create_revisions_for_future_instances_only() {
        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        let first = source_dir(&temp, "first", true);
        let workspace = store
            .create_workspace("Work", std::slice::from_ref(&first))
            .unwrap();
        let before = store.create_instance(&workspace.id, "main").unwrap();

        let missing = temp.path().join("not-yet-cloned");
        let edited = store.add_root(&workspace.id, &missing).unwrap();
        assert_eq!(edited.roots.revision, 2);
        assert_eq!(edited.roots.roots[1].status(), WorkspaceRootStatus::Missing);
        assert_eq!(edited.roots.roots[0].status(), WorkspaceRootStatus::Present);
        assert!(store.add_root(&workspace.id, &first).is_err());
        assert!(
            store
                .add_root(&workspace.id, Path::new("relative"))
                .is_err()
        );
        let edited = store.remove_root(&workspace.id, "first").unwrap();
        assert_eq!(edited.roots.revision, 3);
        assert!(store.remove_root(&workspace.id, "first").is_err());

        let after = store.create_instance(&workspace.id, "next").unwrap();
        assert_eq!(
            store
                .read_instance(&workspace.id, &before.id)
                .unwrap()
                .roots,
            workspace.roots
        );
        assert_eq!(after.roots, edited.roots);

        let mut settings = Map::new();
        settings.insert("model".into(), Value::from("example"));
        store
            .update_settings(&workspace.id, settings.clone())
            .unwrap();
        assert_eq!(
            store.read_workspace(&workspace.id).unwrap().settings,
            settings
        );
    }

    #[test]
    fn incompatible_records_are_reported_and_kept_byte_for_byte() {
        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        let current = store.create_workspace("Current", &[]).unwrap();
        let instance = store.create_instance(&current.id, "main").unwrap();
        let instance_path = store.instance_path(&current.id, &instance.id);
        let future_instance = br#"{"format_version":2,"id":"x"}"#.to_vec();
        fs::write(&instance_path, &future_instance).unwrap();

        let mut cases = Vec::new();
        for bytes in [
            br#"{"id":"legacy","name":"old"}"#.to_vec(),
            br#"{"format_version":9,"name":"future"}"#.to_vec(),
        ] {
            let id = WorkspaceId::generate();
            create_private_dir(&store.workspace_dir(&id).join(INSTANCES_DIR)).unwrap();
            fs::write(store.workspace_manifest_path(&id), &bytes).unwrap();
            cases.push((id, bytes));
        }

        let report = store.list_workspaces().unwrap();
        assert_eq!(report.workspaces.len(), 1);
        assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
        let mut expected: Vec<_> = cases.iter().map(|(id, _)| id.to_string()).collect();
        expected.sort();
        assert_eq!(report.incompatible, expected);
        let (instances, incompatible) = store.list_instances(&current.id).unwrap();
        assert!(instances.is_empty());
        assert_eq!(incompatible, vec![format!("{}.json", instance.id)]);

        for (id, bytes) in &cases {
            let error = store.read_workspace(id).unwrap_err();
            assert!(is_incompatible_workspace_record_error(&error));
            assert!(store.add_root(id, temp.path()).is_err());
            assert!(store.update_settings(id, Map::new()).is_err());
            assert!(store.create_instance(id, "main").is_err());
            assert_eq!(&fs::read(store.workspace_manifest_path(id)).unwrap(), bytes);
        }
        assert!(
            store
                .set_instance_title(&current.id, &instance.id, "title")
                .is_err()
        );
        store.recover().unwrap();
        assert_eq!(fs::read(&instance_path).unwrap(), future_instance);
    }

    #[test]
    fn recovery_preserves_incompatible_manifests_and_their_temporary_files() {
        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        let workspace = store.create_workspace("Current", &[]).unwrap();
        let instance = store.create_instance(&workspace.id, "main").unwrap();
        let future_workspace = store.create_workspace("Future", &[]).unwrap();
        let future_bytes = br#"{"format_version":8}"#;
        let future_manifest = store.workspace_manifest_path(&future_workspace.id);
        fs::write(&future_manifest, future_bytes).unwrap();
        let future_temp = store
            .workspace_dir(&future_workspace.id)
            .join(".workspace.json.1.2.tmp");
        fs::write(&future_temp, b"partial").unwrap();
        let instance_path = store.instance_path(&workspace.id, &instance.id);
        fs::write(&instance_path, future_bytes).unwrap();
        let instance_temp = instance_path.with_file_name(format!(".{}.json.1.2.tmp", instance.id));
        fs::write(&instance_temp, b"partial").unwrap();
        let future_staging = store
            .root
            .join(format!(".staging-v8-{}", WorkspaceId::generate()));
        create_private_dir(&future_staging).unwrap();
        let staging_manifest = future_staging.join(WORKSPACE_MANIFEST_FILE);
        fs::write(&staging_manifest, future_bytes).unwrap();
        let current_temp = store
            .workspace_dir(&workspace.id)
            .join(".workspace.json.1.3.tmp");
        fs::write(&current_temp, future_bytes).unwrap();

        assert_eq!(store.recover().unwrap(), WorkspaceRecoveryReport::default());
        for path in [
            future_manifest,
            instance_path,
            staging_manifest,
            current_temp,
        ] {
            assert_eq!(fs::read(path).unwrap(), future_bytes);
        }
        for path in [future_temp, instance_temp] {
            assert_eq!(fs::read(path).unwrap(), b"partial");
        }
        assert!(store.list_instances(&future_workspace.id).is_err());
        assert!(
            store
                .set_instance_title(&future_workspace.id, &instance.id, "title")
                .is_err()
        );
    }

    #[test]
    fn interrupted_publication_is_invisible_and_recoverable() {
        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        let workspace = store.create_workspace("Kept", &[]).unwrap();

        // Crash after staging but before rename, and during an atomic record replacement.
        let staged_id = WorkspaceId::generate();
        let staging = store.root.join(format!("{STAGING_PREFIX}{staged_id}"));
        create_private_dir(&staging.join(INSTANCES_DIR)).unwrap();
        fs::write(
            staging.join(WORKSPACE_MANIFEST_FILE),
            b"{\"format_version\":1",
        )
        .unwrap();
        let temp_record = store
            .workspace_dir(&workspace.id)
            .join(".workspace.json.1.2.tmp");
        fs::write(&temp_record, b"partial").unwrap();

        let report = store.list_workspaces().unwrap();
        assert_eq!(report.workspaces, vec![workspace.clone()]);
        assert!(report.incompatible.is_empty() && report.diagnostics.is_empty());
        assert!(store.list_instances(&workspace.id).unwrap().0.is_empty());

        assert_eq!(
            store.recover().unwrap(),
            WorkspaceRecoveryReport {
                removed_staging_dirs: 1,
                removed_temp_files: 1,
            }
        );
        assert!(!staging.exists() && !temp_record.exists());
        assert_eq!(store.read_workspace(&workspace.id).unwrap(), workspace);
        assert_eq!(store.recover().unwrap(), WorkspaceRecoveryReport::default());
    }
    #[test]
    fn empty_history_association_survives_source_removal_and_first_append() {
        let temp = TempDir::new().unwrap();
        let source = source_dir(&temp, "source", false);
        let sentinel = source.join("source.txt");
        fs::write(&sentinel, b"original bytes").unwrap();
        let store = store(&temp);
        let workspace = store
            .create_workspace("Work", std::slice::from_ref(&source))
            .unwrap();
        let instance = store
            .create_instance(&workspace.id, "feature/work")
            .unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("config/sessions"));
        let session = manager.create().unwrap();
        let history_id = HistoryId::try_from(session.id().to_string()).unwrap();
        let attached = store
            .attach_history(&workspace.id, &instance.id, history_id.clone())
            .unwrap();
        assert!(!session.path().exists());
        assert_eq!(fs::read(&sentinel).unwrap(), b"original bytes");

        // Logical identity and history do not depend on the checkout or launch directory.
        fs::remove_dir_all(&source).unwrap();
        let restarted = WorkspaceStore::for_config_root(&temp.path().join("config"));
        assert_eq!(
            restarted
                .read_instance(&workspace.id, &instance.id)
                .unwrap(),
            attached
        );
        let reloaded = restarted.read_workspace(&workspace.id).unwrap();
        assert_eq!(reloaded.roots, workspace.roots);
        assert_eq!(
            reloaded.roots.roots[0].status(),
            WorkspaceRootStatus::Missing
        );
        crate::sessions::record_session_event(
            Some(&session),
            temp.path(),
            "user_input",
            serde_json::json!({"text":"first"}),
        )
        .unwrap();
        assert_eq!(
            manager
                .open_existing(history_id.as_str())
                .unwrap()
                .read_events()
                .unwrap()
                .len(),
            1
        );
        assert!(!source.exists());
    }

    #[test]
    fn restart_recovers_each_unpublished_workspace_boundary() {
        for boundary in 0..4 {
            let temp = TempDir::new().unwrap();
            let store = store(&temp);
            let kept = store.create_workspace("Kept", &[]).unwrap();
            let id = WorkspaceId::generate();
            let staging = store.root.join(format!("{STAGING_PREFIX}{id}"));
            create_private_dir(&staging).unwrap();
            if boundary >= 1 {
                create_private_dir(&staging.join(INSTANCES_DIR)).unwrap();
            }
            if boundary == 2 {
                fs::write(
                    staging.join(WORKSPACE_MANIFEST_FILE),
                    b"{\"format_version\":1",
                )
                .unwrap();
            }
            if boundary == 3 {
                write_record(
                    &staging.join(WORKSPACE_MANIFEST_FILE),
                    &WorkspaceManifest { id, ..kept.clone() },
                )
                .unwrap();
            }
            let restarted = WorkspaceStore::for_config_root(&temp.path().join("config"));
            assert_eq!(
                restarted.list_workspaces().unwrap().workspaces,
                vec![kept.clone()]
            );
            assert_eq!(restarted.recover().unwrap().removed_staging_dirs, 1);
            assert!(!staging.exists());
            assert_eq!(restarted.read_workspace(&kept.id).unwrap(), kept);
        }
    }

    #[cfg(unix)]
    #[test]
    fn canonical_root_aliases_reject_duplicate_sources_and_non_directories() {
        let temp = TempDir::new().unwrap();
        let source = source_dir(&temp, "My Source", false);
        let link = temp.path().join("alternate-name");
        std::os::unix::fs::symlink(&source, &link).unwrap();
        let store = store(&temp);
        let workspace = store
            .create_workspace("Work", std::slice::from_ref(&link))
            .unwrap();
        assert_eq!(workspace.roots.roots[0].source_path, source);
        assert_eq!(workspace.roots.roots[0].alias, "my-source");
        assert!(store.add_root(&workspace.id, &source).is_err());
        let file = temp.path().join("file");
        fs::write(&file, b"not a directory").unwrap();
        assert!(store.add_root(&workspace.id, &file).is_err());
        assert_eq!(store.read_workspace(&workspace.id).unwrap(), workspace);
    }
}
