use super::{
    ToolResult, ToolResultDisplay, ToolRuntime,
    args::FILE_READ_MAX_BYTES,
    args::SkillArgs,
    contract::{metadata_key as meta, tool_name},
};
use serde_json::json;
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

impl ToolRuntime {
    pub(super) fn load_skill_markdown(&self, name: &str) -> anyhow::Result<ToolResult> {
        let skill = self.skills.get(name).ok_or_else(|| {
            anyhow::anyhow!(
                "unknown skill '{}'; use one of the skills listed in the system prompt",
                name
            )
        })?;
        let skill_dir = skill
            .path
            .parent()
            .ok_or_else(|| anyhow::anyhow!("selected skill has no directory"))?;
        let canonical_skill_dir = canonical_skill_dir(skill_dir)?;
        if skill.path.file_name().and_then(|name| name.to_str()) != Some("SKILL.md") {
            anyhow::bail!("selected skill file must be named SKILL.md");
        }
        load_skill_file(
            name,
            "skill",
            None,
            &canonical_skill_dir,
            skill.path.clone(),
        )
    }

    pub(super) fn skill(&self, args: SkillArgs) -> anyhow::Result<ToolResult> {
        if args.reference.is_none() {
            return self.load_skill_markdown(&args.name);
        }
        let skill = self.skills.get(&args.name).ok_or_else(|| {
            anyhow::anyhow!(
                "unknown skill '{}'; use one of the skills listed in the system prompt",
                args.name
            )
        })?;
        let skill_dir = skill
            .path
            .parent()
            .ok_or_else(|| anyhow::anyhow!("selected skill has no directory"))?;
        let canonical_skill_dir = canonical_skill_dir(skill_dir)?;

        let reference = args.reference.as_deref().expect("reference checked above");
        load_skill_file(
            &args.name,
            "reference",
            Some(reference),
            &canonical_skill_dir,
            resolve_reference_path(skill_dir, reference)?,
        )
    }
}

fn canonical_skill_dir(skill_dir: &Path) -> anyhow::Result<PathBuf> {
    let metadata = fs::symlink_metadata(skill_dir)?;
    if metadata.file_type().is_symlink() {
        anyhow::bail!("selected skill directory must not be a symlink");
    }
    if !metadata.is_dir() {
        anyhow::bail!("selected skill directory is not a directory");
    }
    Ok(skill_dir.canonicalize()?)
}

fn resolve_reference_path(skill_dir: &Path, reference: &str) -> anyhow::Result<PathBuf> {
    let reference_path = PathBuf::from(reference);
    if reference_path.is_absolute() {
        anyhow::bail!("reference path must be relative to the selected skill directory");
    }
    for component in reference_path.components() {
        match component {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir => anyhow::bail!("reference path must not contain '..'"),
            Component::RootDir => anyhow::bail!("reference path must not contain a root component"),
            Component::Prefix(_) => anyhow::bail!("reference path must not contain a path prefix"),
        }
    }
    Ok(skill_dir.join(reference_path))
}

fn load_skill_file(
    skill_name: &str,
    kind: &str,
    reference: Option<&str>,
    canonical_skill_dir: &Path,
    candidate: PathBuf,
) -> anyhow::Result<ToolResult> {
    let canonical_candidate = match candidate.canonicalize() {
        Ok(path) => path,
        Err(error) if reference.is_some() && error.kind() == std::io::ErrorKind::NotFound => {
            anyhow::bail!(
                "reference '{}' was not found in the selected skill directory",
                reference.unwrap()
            )
        }
        Err(error) => return Err(error.into()),
    };
    if !canonical_candidate.starts_with(canonical_skill_dir) {
        anyhow::bail!("{kind} path escapes the selected skill directory");
    }

    let metadata = match fs::symlink_metadata(&candidate) {
        Ok(metadata) => metadata,
        Err(error) if reference.is_some() && error.kind() == std::io::ErrorKind::NotFound => {
            anyhow::bail!(
                "reference '{}' was not found in the selected skill directory",
                reference.unwrap()
            )
        }
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_symlink() {
        anyhow::bail!("{kind} target must not be a symlink");
    }
    if metadata.is_dir() {
        anyhow::bail!("{kind} target must be a regular file, not a directory");
    }
    if !metadata.is_file() {
        anyhow::bail!("{kind} target must be a regular file");
    }
    if metadata.len() > FILE_READ_MAX_BYTES {
        anyhow::bail!(
            "{kind} target is {} bytes; skill read limit is {FILE_READ_MAX_BYTES} bytes",
            metadata.len()
        );
    }
    let text = fs::read_to_string(&canonical_candidate)
        .map_err(|error| anyhow::anyhow!("{kind} target must be UTF-8 text: {error}"))?;
    let bytes = text.len();
    Ok(ToolResult {
        tool_name: tool_name::SKILL.to_string(),
        success: true,
        content: text,
        metadata: json!({
            (meta::SKILL): skill_name,
            (meta::KIND): kind,
            (meta::REFERENCE): reference,
            (meta::BYTES): bytes,
            (meta::BYTE_LIMIT): FILE_READ_MAX_BYTES,
        }),
        display: ToolResultDisplay::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        skills::{SkillDiscovery, load_skill},
        tools::ToolRuntime,
    };
    use serde_json::json;
    use std::collections::{BTreeMap, BTreeSet};
    use tempfile::TempDir;

    fn runtime_with_skill(temp: &TempDir, name: &str, content: &str) -> ToolRuntime {
        let skill_dir = temp.path().join("skills").join(name);
        fs::create_dir_all(&skill_dir).unwrap();
        fs::write(skill_dir.join("SKILL.md"), content).unwrap();
        let skill = load_skill(&skill_dir.join("SKILL.md")).unwrap();
        let mut skills = BTreeMap::new();
        skills.insert(name.to_string(), skill);
        ToolRuntime::new(temp.path())
            .unwrap()
            .with_skills(&SkillDiscovery {
                skills,
                diagnostics: Vec::new(),
            })
    }

    #[test]
    fn skill_loads_full_skill_markdown() {
        let temp = TempDir::new().unwrap();
        let content = "---\ndescription: Test\n---\n# Body\n";
        let runtime = runtime_with_skill(&temp, "test", content);

        let result = runtime.dispatch("skill", json!({"name":"test"}));

        assert!(result.success, "{}", result.content);
        assert_eq!(result.content, content);
        assert_eq!(result.metadata["skill"], "test");
        assert_eq!(result.metadata["kind"], "skill");
        assert_eq!(result.metadata["bytes"], content.len());
    }

    #[test]
    fn skill_loads_reference_relative_to_skill_directory() {
        let temp = TempDir::new().unwrap();
        let runtime = runtime_with_skill(&temp, "test", "# Skill\n");
        let reference = temp.path().join("skills/test/references/example.md");
        fs::create_dir_all(reference.parent().unwrap()).unwrap();
        fs::write(&reference, "reference body").unwrap();

        let result = runtime.dispatch(
            "skill",
            json!({"name":"test", "reference":"references/example.md"}),
        );

        assert!(result.success, "{}", result.content);
        assert_eq!(result.content, "reference body");
        assert_eq!(result.metadata["kind"], "reference");
        assert_eq!(result.metadata["reference"], "references/example.md");
    }

    #[test]
    fn skill_unknown_name_rejects_without_path_fallback() {
        let temp = TempDir::new().unwrap();
        fs::create_dir_all(temp.path().join("unknown")).unwrap();
        fs::write(temp.path().join("unknown/SKILL.md"), "secret").unwrap();
        let runtime = ToolRuntime::new(temp.path()).unwrap();

        let result = runtime.dispatch("skill", json!({"name":"unknown"}));

        assert!(!result.success);
        assert!(result.content.contains("unknown skill 'unknown'"));
        assert!(!result.content.contains("secret"));
    }

    #[test]
    fn skill_runtime_receives_only_filtered_enabled_skills() {
        let temp = TempDir::new().unwrap();
        let mut discovered = SkillDiscovery::default();
        for name in ["enabled", "disabled"] {
            let skill_dir = temp.path().join("skills").join(name);
            fs::create_dir_all(&skill_dir).unwrap();
            fs::write(skill_dir.join("SKILL.md"), format!("# {name}\n")).unwrap();
            discovered.skills.insert(
                name.to_string(),
                load_skill(&skill_dir.join("SKILL.md")).unwrap(),
            );
        }
        let enabled = crate::skills::filter_enabled_skills(
            &discovered,
            &BTreeSet::from(["disabled".to_string()]),
        );
        let runtime = ToolRuntime::new(temp.path()).unwrap().with_skills(&enabled);

        let enabled_result = runtime.dispatch("skill", json!({"name":"enabled"}));
        assert!(enabled_result.success, "{}", enabled_result.content);
        let disabled_result = runtime.dispatch("skill", json!({"name":"disabled"}));
        assert!(!disabled_result.success);
        assert!(disabled_result.content.contains("unknown skill 'disabled'"));
    }

    #[test]
    fn cloned_subagent_tool_runtime_keeps_only_filtered_enabled_skills() {
        let temp = TempDir::new().unwrap();
        let mut discovered = SkillDiscovery::default();
        for name in ["enabled", "disabled"] {
            let skill_dir = temp.path().join("skills").join(name);
            fs::create_dir_all(&skill_dir).unwrap();
            fs::write(skill_dir.join("SKILL.md"), format!("# {name}\n")).unwrap();
            discovered.skills.insert(
                name.to_string(),
                load_skill(&skill_dir.join("SKILL.md")).unwrap(),
            );
        }
        let enabled = crate::skills::filter_enabled_skills(
            &discovered,
            &BTreeSet::from(["disabled".to_string()]),
        );
        let parent = ToolRuntime::new(temp.path()).unwrap().with_skills(&enabled);
        let child = parent
            .clone_for_cwd_with_subagent_depth(temp.path(), 1)
            .unwrap();

        assert!(child.dispatch("skill", json!({"name":"enabled"})).success);
        let disabled_result = child.dispatch("skill", json!({"name":"disabled"}));
        assert!(!disabled_result.success);
        assert!(disabled_result.content.contains("unknown skill 'disabled'"));
    }

    #[test]
    fn skill_empty_reference_defaults_to_skill_markdown_and_unknown_fields_fail() {
        let temp = TempDir::new().unwrap();
        let content = "# Skill\n";
        let runtime = runtime_with_skill(&temp, "test", content);

        for reference in ["", "  "] {
            let result = runtime.dispatch("skill", json!({"name":"test", "reference": reference}));
            assert!(result.success, "{}", result.content);
            assert_eq!(result.content, content);
            assert_eq!(result.metadata["kind"], "skill");
            assert_eq!(result.metadata["reference"], serde_json::Value::Null);
        }

        let extra = runtime.dispatch("skill", json!({"name":"test", "unexpected": true}));
        assert!(!extra.success);
        assert!(extra.content.contains("unknown field"), "{}", extra.content);
    }

    #[test]
    fn skill_rejects_missing_traversal_absolute_and_directory_references() {
        let temp = TempDir::new().unwrap();
        let runtime = runtime_with_skill(&temp, "test", "# Skill\n");
        fs::create_dir_all(temp.path().join("skills/test/dir")).unwrap();
        fs::create_dir_all(temp.path().join("skills/other")).unwrap();
        fs::write(temp.path().join("skills/other/SKILL.md"), "other").unwrap();

        for (reference, expected) in [
            ("missing.md", "was not found"),
            ("../other/SKILL.md", "must not contain '..'"),
            (
                temp.path().join("outside.txt").to_str().unwrap(),
                "must be relative",
            ),
            ("/rooted", "must be relative"),
            ("dir", "not a directory"),
        ] {
            let result = runtime.dispatch("skill", json!({"name":"test", "reference": reference}));
            assert!(!result.success, "accepted {reference}");
            assert!(
                result.content.contains(expected),
                "expected {expected:?} for {reference:?}, got {}",
                result.content
            );
        }
    }

    #[test]
    fn skill_rejects_oversized_default_and_reference_before_read() {
        let temp = TempDir::new().unwrap();
        let skill_dir = temp.path().join("skills/test");
        fs::create_dir_all(&skill_dir).unwrap();
        fs::write(
            skill_dir.join("SKILL.md"),
            "x".repeat(FILE_READ_MAX_BYTES as usize + 1),
        )
        .unwrap();
        let mut skills = BTreeMap::new();
        skills.insert(
            "test".to_string(),
            crate::skills::Skill {
                name: "test".to_string(),
                path: skill_dir.join("SKILL.md"),
                frontmatter: BTreeMap::new(),
                body: String::new(),
            },
        );
        let runtime = ToolRuntime::new(temp.path())
            .unwrap()
            .with_skills(&SkillDiscovery {
                skills,
                diagnostics: Vec::new(),
            });
        assert_eq!(runtime.skills["test"].body, "");
        let result = runtime.dispatch("skill", json!({"name":"test"}));
        assert!(!result.success);
        assert!(result.content.contains("skill read limit"));

        let runtime = runtime_with_skill(&temp, "small", "# Skill\n");
        let reference = temp.path().join("skills/small/big.txt");
        fs::write(reference, vec![b'x'; FILE_READ_MAX_BYTES as usize + 1]).unwrap();
        let result = runtime.dispatch("skill", json!({"name":"small", "reference":"big.txt"}));
        assert!(!result.success);
        assert!(result.content.contains("skill read limit"));
    }

    #[test]
    fn skill_rejects_non_utf8_default_and_reference() {
        let temp = TempDir::new().unwrap();
        let skill_dir = temp.path().join("skills/test");
        fs::create_dir_all(&skill_dir).unwrap();
        fs::write(skill_dir.join("SKILL.md"), b"ok").unwrap();
        let mut skill = load_skill(&skill_dir.join("SKILL.md")).unwrap();
        fs::write(skill_dir.join("SKILL.md"), [0xff]).unwrap();
        skill.path = skill_dir.join("SKILL.md");
        let mut skills = BTreeMap::new();
        skills.insert("test".to_string(), skill);
        let runtime = ToolRuntime::new(temp.path())
            .unwrap()
            .with_skills(&SkillDiscovery {
                skills,
                diagnostics: Vec::new(),
            });

        let result = runtime.dispatch("skill", json!({"name":"test"}));
        assert!(!result.success);
        assert!(result.content.contains("UTF-8"));

        fs::write(skill_dir.join("SKILL.md"), "ok").unwrap();
        fs::write(skill_dir.join("bad.bin"), [0xff]).unwrap();
        let result = runtime.dispatch("skill", json!({"name":"test", "reference":"bad.bin"}));
        assert!(!result.success);
        assert!(result.content.contains("UTF-8"));
    }

    #[test]
    fn skill_rejects_default_skill_non_regular_file() {
        let temp = TempDir::new().unwrap();
        let skill_dir = temp.path().join("skills/test");
        fs::create_dir_all(skill_dir.join("SKILL.md")).unwrap();
        let skill = crate::skills::Skill {
            name: "test".to_string(),
            path: skill_dir.join("SKILL.md"),
            frontmatter: BTreeMap::new(),
            body: String::new(),
        };
        let mut skills = BTreeMap::new();
        skills.insert("test".to_string(), skill);
        let runtime = ToolRuntime::new(temp.path())
            .unwrap()
            .with_skills(&SkillDiscovery {
                skills,
                diagnostics: Vec::new(),
            });

        let result = runtime.dispatch("skill", json!({"name":"test"}));
        assert!(!result.success);
        assert!(result.content.contains("not a directory") || result.content.contains("directory"));
    }

    #[cfg(unix)]
    #[test]
    fn skill_rejects_default_skill_symlink_and_reference_symlink_escape() {
        use std::os::unix::fs::symlink;

        let temp = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        fs::write(outside.path().join("outside.md"), "outside").unwrap();
        let skill_dir = temp.path().join("skills/test");
        fs::create_dir_all(&skill_dir).unwrap();
        fs::write(skill_dir.join("real.md"), "real").unwrap();
        symlink(skill_dir.join("real.md"), skill_dir.join("SKILL.md")).unwrap();
        let skill = crate::skills::Skill {
            name: "test".to_string(),
            path: skill_dir.join("SKILL.md"),
            frontmatter: BTreeMap::new(),
            body: String::new(),
        };
        let mut skills = BTreeMap::new();
        skills.insert("test".to_string(), skill);
        let runtime = ToolRuntime::new(temp.path())
            .unwrap()
            .with_skills(&SkillDiscovery {
                skills,
                diagnostics: Vec::new(),
            });

        let result = runtime.dispatch("skill", json!({"name":"test"}));
        assert!(!result.success);
        assert!(result.content.contains("symlink"));

        fs::remove_file(skill_dir.join("SKILL.md")).unwrap();
        fs::write(skill_dir.join("SKILL.md"), "# Skill\n").unwrap();
        symlink(outside.path().join("outside.md"), skill_dir.join("link.md")).unwrap();
        let result = runtime.dispatch("skill", json!({"name":"test", "reference":"link.md"}));
        assert!(!result.success);
        assert!(
            result
                .content
                .contains("escapes the selected skill directory")
        );
    }

    #[cfg(unix)]
    #[test]
    fn skill_rejects_intermediate_symlink_reference_escape_without_metadata_leak() {
        use std::os::unix::fs::symlink;

        let temp = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let outside_size = FILE_READ_MAX_BYTES as usize + 123;
        fs::write(outside.path().join("secret.txt"), vec![b'x'; outside_size]).unwrap();
        let runtime = runtime_with_skill(&temp, "test", "# Skill\n");
        let skill_dir = temp.path().join("skills/test");
        symlink(outside.path(), skill_dir.join("refs_link")).unwrap();

        let result = runtime.dispatch(
            "skill",
            json!({"name":"test", "reference":"refs_link/secret.txt"}),
        );

        assert!(!result.success);
        assert!(
            result
                .content
                .contains("escapes the selected skill directory"),
            "{}",
            result.content
        );
        assert!(!result.content.contains(&outside_size.to_string()));
        assert!(!result.content.contains("skill read limit"));
    }

    #[cfg(unix)]
    #[test]
    fn skill_validates_default_skill_path_boundary() {
        use std::os::unix::fs::symlink;

        let temp = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        fs::write(outside.path().join("SKILL.md"), "outside").unwrap();
        let link_dir = temp.path().join("skills/test");
        fs::create_dir_all(link_dir.parent().unwrap()).unwrap();
        symlink(outside.path(), &link_dir).unwrap();
        let skill = crate::skills::Skill {
            name: "test".to_string(),
            path: link_dir.join("SKILL.md"),
            frontmatter: BTreeMap::new(),
            body: String::new(),
        };
        let mut skills = BTreeMap::new();
        skills.insert("test".to_string(), skill);
        let runtime = ToolRuntime::new(temp.path())
            .unwrap()
            .with_skills(&SkillDiscovery {
                skills,
                diagnostics: Vec::new(),
            });

        let result = runtime.dispatch("skill", json!({"name":"test"}));
        assert!(!result.success);
        assert!(result.content.contains("symlink"));
    }

    #[test]
    fn cloned_runtime_preserves_skills_and_debug_redacts_records() {
        let temp = TempDir::new().unwrap();
        let content = "# Secret Skill Path Test\n";
        let runtime = runtime_with_skill(&temp, "test", content);
        let cloned = runtime
            .clone_for_cwd_with_subagent_depth(temp.path(), 1)
            .unwrap();

        let result = cloned.dispatch("skill", json!({"name":"test"}));
        assert!(result.success, "{}", result.content);
        let debug = format!("{runtime:?}");
        assert!(debug.contains("skills_count"));
        assert!(!debug.contains("Secret Skill Path Test"));
        assert!(!debug.contains("SKILL.md"));
    }

    #[test]
    fn skill_unknown_name_rejects_filtered_disabled_skill() {
        let temp = TempDir::new().unwrap();
        let runtime = runtime_with_skill(&temp, "enabled", "# Enabled\n");
        let result = runtime.dispatch("skill", json!({"name":"disabled"}));
        assert!(!result.success);
        assert!(result.content.contains("unknown skill 'disabled'"));
    }
}
