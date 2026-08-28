use super::{McPaths, settings::SettingsScope};
use crate::persistence::{
    CrossProcessFileLock, LOCK_WAIT_TIMEOUT, atomic_write, in_process_file_lock, lock_mutex_until,
};
use anyhow::Context;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Instant,
};

pub(super) const SETTINGS_SCHEMA_RELATIVE_REF: &str = "./state/settings.schema.json";
const SETTINGS_SCHEMA_FILE_NAME: &str = "settings.schema.json";

pub(super) fn ensure_settings_schema_files<T>(
    paths: &McPaths,
    schema: &[u8],
    parse_valid_settings: impl Fn(&serde_json::Value) -> anyhow::Result<T>,
) -> anyhow::Result<Option<(serde_json::Value, T)>> {
    write_file_if_changed(&paths.state.join(SETTINGS_SCHEMA_FILE_NAME), schema)?;

    let deadline = Instant::now() + LOCK_WAIT_TIMEOUT;
    with_settings_file_lock(&paths.settings_file, deadline, || {
        let original = match fs::read_to_string(&paths.settings_file) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let mut raw = serde_json::json!({});
                let parsed = parse_valid_settings(&raw)?;
                insert_default_schema_ref_if_absent(&mut raw);
                atomic_write(
                    &paths.settings_file,
                    serde_json::to_string_pretty(&raw)?.as_bytes(),
                )?;
                return Ok(Some((raw, parsed)));
            }
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("failed to read {}", paths.settings_file.display()));
            }
        };

        let mut raw: serde_json::Value = match serde_json::from_str(&original) {
            Ok(value) => value,
            Err(_) => return Ok(None),
        };
        if !raw.is_object() {
            return Ok(None);
        }
        let parsed = match parse_valid_settings(&raw) {
            Ok(parsed) => parsed,
            Err(_) => return Ok(None),
        };
        if insert_default_schema_ref_if_absent(&mut raw) {
            atomic_write(
                &paths.settings_file,
                serde_json::to_string_pretty(&raw)?.as_bytes(),
            )?;
        }
        Ok(Some((raw, parsed)))
    })
}

pub(super) fn read_merged_settings_json(paths: &McPaths) -> anyhow::Result<serde_json::Value> {
    let raw = read_settings_json_or_empty(&paths.settings_file)?;
    merge_local_settings_json(paths, raw)
}

pub(super) fn merge_local_settings_json(
    paths: &McPaths,
    mut raw: serde_json::Value,
) -> anyhow::Result<serde_json::Value> {
    let global_fast = raw.get("fast").cloned();
    if let Some(local_path) = paths
        .local_settings_file
        .as_ref()
        .filter(|path| path.exists())
        .or_else(|| {
            paths
                .project_settings_file
                .exists()
                .then_some(&paths.project_settings_file)
        })
    {
        let mut local = read_settings_json_or_empty(local_path)?;
        if let Some(local_object) = local.as_object_mut() {
            local_object.remove("appearance");
            local_object.remove("fast");
        }
        deep_merge_json(&mut raw, &local);
    }
    if let Some(object) = raw.as_object_mut() {
        match global_fast {
            Some(global_fast) => {
                object.insert("fast".to_string(), global_fast);
            }
            None => {
                object.remove("fast");
            }
        }
    }
    Ok(raw)
}

pub(super) fn update_settings_json(
    paths: &McPaths,
    scope: SettingsScope,
    mutate: impl FnOnce(&mut serde_json::Value) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    prepare_settings_scope_dir(paths, scope)?;
    let target = settings_path_for_scope(paths, scope);
    let deadline = Instant::now() + LOCK_WAIT_TIMEOUT;
    with_settings_file_lock(&target, deadline, || {
        let mut raw = read_settings_json_or_empty(&target)?;
        if !raw.is_object() {
            raw = serde_json::json!({});
        }
        mutate(&mut raw)?;
        atomic_write(&target, serde_json::to_string_pretty(&raw)?.as_bytes())?;
        Ok(())
    })
}

pub(super) fn settings_path_for_scope(paths: &McPaths, scope: SettingsScope) -> PathBuf {
    match scope {
        SettingsScope::Global => paths.settings_file.clone(),
        SettingsScope::Project => paths.project_settings_file.clone(),
    }
}

fn prepare_settings_scope_dir(paths: &McPaths, scope: SettingsScope) -> anyhow::Result<()> {
    match scope {
        SettingsScope::Global => fs::create_dir_all(&paths.root)?,
        SettingsScope::Project => {
            validate_project_settings_target(paths)?;
            if let Some(parent) = paths.project_settings_file.parent() {
                fs::create_dir_all(parent)?;
            }
        }
    }
    Ok(())
}

fn validate_project_settings_target(paths: &McPaths) -> anyhow::Result<()> {
    let settings = &paths.project_settings_file;
    let Some(project_dir) = settings.parent().and_then(Path::parent) else {
        anyhow::bail!(
            "project settings path has no project directory: {}",
            settings.display()
        );
    };
    let marker_dir = project_dir.join(".magi-code");
    let canonical_project = project_dir.canonicalize().with_context(|| {
        format!(
            "failed to canonicalize project dir {}",
            project_dir.display()
        )
    })?;
    if marker_dir.exists() {
        let canonical_marker = marker_dir.canonicalize().with_context(|| {
            format!(
                "failed to canonicalize project config dir {}",
                marker_dir.display()
            )
        })?;
        if !canonical_marker.starts_with(&canonical_project) {
            anyhow::bail!("project config dir escapes cwd: {}", marker_dir.display());
        }
    }
    if settings.exists() {
        let canonical_settings = settings.canonicalize().with_context(|| {
            format!(
                "failed to canonicalize project settings file {}",
                settings.display()
            )
        })?;
        if !canonical_settings.starts_with(&canonical_project) {
            anyhow::bail!("project settings file escapes cwd: {}", settings.display());
        }
    }
    Ok(())
}

pub(super) fn write_file_if_changed(path: &Path, bytes: &[u8]) -> anyhow::Result<bool> {
    match fs::read(path) {
        Ok(existing) if existing == bytes => Ok(false),
        Ok(_) => {
            atomic_write(path, bytes)?;
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            atomic_write(path, bytes)?;
            Ok(true)
        }
        Err(error) => Err(error).with_context(|| format!("failed to read {}", path.display())),
    }
}

pub(super) fn insert_default_schema_ref_if_absent(raw: &mut serde_json::Value) -> bool {
    let Some(object) = raw.as_object_mut() else {
        return false;
    };
    if object.contains_key("$schema") {
        return false;
    }
    object.insert(
        "$schema".to_string(),
        serde_json::Value::String(SETTINGS_SCHEMA_RELATIVE_REF.to_string()),
    );
    true
}

pub(super) fn deep_merge_json(base: &mut serde_json::Value, override_val: &serde_json::Value) {
    match (base, override_val) {
        (serde_json::Value::Object(base_object), serde_json::Value::Object(override_object)) => {
            for (key, value) in override_object {
                match base_object.get_mut(key) {
                    Some(base_value) => deep_merge_json(base_value, value),
                    None => {
                        base_object.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (base_value, override_value) => *base_value = override_value.clone(),
    }
}

pub(super) fn read_settings_json_or_empty(path: &Path) -> anyhow::Result<serde_json::Value> {
    let text = read_settings_text_or_empty(path)?;
    serde_json::from_str(&text)
        .with_context(|| format!("failed to parse settings JSON from {}", path.display()))
}

pub(super) fn read_settings_text_or_empty(path: &Path) -> anyhow::Result<String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok("{}".to_string()),
        Err(error) => Err(error).with_context(|| format!("failed to read {}", path.display())),
    }
}

pub(super) fn settings_file_lock(
    path: &Path,
) -> anyhow::Result<std::sync::Arc<std::sync::Mutex<()>>> {
    in_process_file_lock(path, "settings")
}

pub(super) fn with_settings_file_lock<T>(
    target: &Path,
    deadline: Instant,
    operation: impl FnOnce() -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let settings_lock = settings_file_lock(target)?;
    let lock_label = format!("settings lock for {}", target.display());
    let _settings_guard = lock_mutex_until(&settings_lock, deadline, &lock_label)?;
    let _file_guard = CrossProcessFileLock::acquire_until(target, deadline)?;
    operation()
}
