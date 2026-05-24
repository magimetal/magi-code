use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

pub const DISCOVERY_SKILL_MAX_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Skill {
    pub name: String,
    pub path: PathBuf,
    pub frontmatter: BTreeMap<String, Value>,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillDiagnostic {
    pub path: PathBuf,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkillDiscovery {
    pub skills: BTreeMap<String, Skill>,
    pub diagnostics: Vec<SkillDiagnostic>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillRoots {
    pub mc_skills: PathBuf,
    pub repo_skills: PathBuf,
    pub legacy_agents_skills: PathBuf,
}

impl SkillRoots {
    pub fn from_paths(mc_root: &Path, project_root: &Path) -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        Self {
            mc_skills: mc_root.join("skills"),
            repo_skills: project_root.join(".agents").join("skills"),
            legacy_agents_skills: home.join(".agents").join("skills"),
        }
    }
}

pub fn discover_skills(roots: &SkillRoots) -> SkillDiscovery {
    let mut discovery = SkillDiscovery::default();
    // Deterministic collision policy: higher-priority roots overwrite lower-priority
    // roots for the same skill directory name. Priority is:
    // repo `.agents/skills` > `~/.mc/skills` > legacy `~/.agents/skills`.
    for root in [
        &roots.legacy_agents_skills,
        &roots.mc_skills,
        &roots.repo_skills,
    ] {
        discover_root(root, &mut discovery);
    }
    discovery
}

fn discover_root(root: &Path, discovery: &mut SkillDiscovery) {
    if !root.exists() {
        return;
    }
    let mut skill_files = Vec::new();
    for entry in WalkDir::new(root).min_depth(2).max_depth(2).into_iter() {
        match entry {
            Ok(entry) => {
                let path = entry.into_path();
                if path.file_name().is_some_and(|name| name == "SKILL.md") {
                    if path.parent().and_then(Path::file_name).is_none() {
                        discovery.diagnostics.push(SkillDiagnostic {
                            path,
                            message: "invalid skill path shape".to_string(),
                        });
                    } else {
                        skill_files.push(path);
                    }
                }
            }
            Err(error) => discovery.diagnostics.push(SkillDiagnostic {
                path: error
                    .path()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| root.to_path_buf()),
                message: error.to_string(),
            }),
        }
    }
    skill_files.sort();

    for path in skill_files {
        match load_skill(&path) {
            Ok(skill) => {
                discovery.skills.insert(skill.name.clone(), skill);
            }
            Err(error) => discovery.diagnostics.push(SkillDiagnostic {
                path,
                message: error.to_string(),
            }),
        }
    }
}

pub fn filter_enabled_skills(
    discovery: &SkillDiscovery,
    disabled: &BTreeSet<String>,
) -> SkillDiscovery {
    let skills = discovery
        .skills
        .iter()
        .filter(|(name, _)| !disabled.contains(*name))
        .map(|(name, skill)| (name.clone(), skill.clone()))
        .collect();
    SkillDiscovery {
        skills,
        diagnostics: discovery.diagnostics.clone(),
    }
}

pub fn load_skill(path: &Path) -> anyhow::Result<Skill> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_file() {
        anyhow::bail!("skill discovery requires regular file: {}", path.display());
    }
    if metadata.len() > DISCOVERY_SKILL_MAX_BYTES {
        anyhow::bail!(
            "skill discovery read limit exceeded: {} bytes > {} bytes",
            metadata.len(),
            DISCOVERY_SKILL_MAX_BYTES
        );
    }
    let text = fs::read_to_string(path)?;
    let (frontmatter, body) = parse_skill_markdown(&text)?;
    let name = path
        .parent()
        .and_then(Path::file_name)
        .ok_or_else(|| {
            anyhow::anyhow!(
                "skill path has no parent directory name: {}",
                path.display()
            )
        })?
        .to_string_lossy()
        .to_string();
    Ok(Skill {
        name,
        path: path.to_path_buf(),
        frontmatter,
        body,
    })
}

pub fn parse_skill_markdown(text: &str) -> anyhow::Result<(BTreeMap<String, Value>, String)> {
    if !text.starts_with("---\n") {
        return Ok((BTreeMap::new(), text.to_string()));
    }
    let rest = &text[4..];
    let Some(end) = rest.find("\n---\n") else {
        anyhow::bail!("frontmatter start marker without closing marker");
    };
    let frontmatter_text = &rest[..end];
    let body = rest[end + 5..].to_string();
    let mut frontmatter = BTreeMap::new();
    for line in frontmatter_text
        .lines()
        .filter(|line| !line.trim().is_empty())
    {
        let Some((key, value)) = line.split_once(':') else {
            anyhow::bail!("malformed frontmatter line: {line}");
        };
        frontmatter.insert(
            key.trim().to_string(),
            Value::String(value.trim().trim_matches('"').to_string()),
        );
    }
    Ok((frontmatter, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn skill_discovery_parses_frontmatter_and_skips_malformed() {
        let temp = TempDir::new().unwrap();
        let mc_skills = temp.path().join("mc/skills");
        let repo_skills = temp.path().join("repo/.agents/skills");
        let legacy_skills = temp.path().join("legacy/skills");
        fs::create_dir_all(mc_skills.join("review")).unwrap();
        fs::create_dir_all(repo_skills.join("plan")).unwrap();
        fs::create_dir_all(legacy_skills.join("bad")).unwrap();
        fs::write(
            mc_skills.join("review/SKILL.md"),
            "---\ndescription: Review code\n---\n# Review\n",
        )
        .unwrap();
        fs::write(repo_skills.join("plan/SKILL.md"), "# Plan\n").unwrap();
        fs::write(legacy_skills.join("bad/SKILL.md"), "---\nbad-line\n").unwrap();

        let discovery = discover_skills(&SkillRoots {
            mc_skills,
            repo_skills,
            legacy_agents_skills: legacy_skills,
        });

        assert!(discovery.skills.contains_key("review"));
        assert!(discovery.skills.contains_key("plan"));
        assert_eq!(
            discovery.skills["review"].frontmatter["description"],
            "Review code"
        );
        assert_eq!(discovery.diagnostics.len(), 1);
    }

    #[test]
    fn skill_collision_prefers_repo_then_mc_then_legacy() {
        let temp = TempDir::new().unwrap();
        let mc_skills = temp.path().join("mc/skills");
        let repo_skills = temp.path().join("repo/.agents/skills");
        let legacy_skills = temp.path().join("legacy/skills");
        for root in [&mc_skills, &repo_skills, &legacy_skills] {
            fs::create_dir_all(root.join("same")).unwrap();
        }
        fs::write(legacy_skills.join("same/SKILL.md"), "legacy").unwrap();
        fs::write(mc_skills.join("same/SKILL.md"), "mc").unwrap();
        fs::write(repo_skills.join("same/SKILL.md"), "repo").unwrap();

        let discovery = discover_skills(&SkillRoots {
            mc_skills,
            repo_skills: repo_skills.clone(),
            legacy_agents_skills: legacy_skills,
        });

        assert_eq!(discovery.skills["same"].body, "repo");
        assert_eq!(
            discovery.skills["same"].path,
            repo_skills.join("same/SKILL.md")
        );
    }

    #[test]
    fn discover_skills_rejects_oversized_skill_file_non_fatally() {
        let temp = TempDir::new().unwrap();
        let mc_skills = temp.path().join("mc/skills");
        let repo_skills = temp.path().join("repo/.agents/skills");
        fs::create_dir_all(mc_skills.join("big")).unwrap();
        fs::create_dir_all(repo_skills.join("valid")).unwrap();
        fs::write(
            mc_skills.join("big/SKILL.md"),
            vec![b'x'; DISCOVERY_SKILL_MAX_BYTES as usize + 1],
        )
        .unwrap();
        fs::write(repo_skills.join("valid/SKILL.md"), "valid").unwrap();

        let discovery = discover_skills(&SkillRoots {
            mc_skills,
            repo_skills,
            legacy_agents_skills: temp.path().join("legacy/skills"),
        });

        assert!(discovery.skills.contains_key("valid"));
        assert!(!discovery.skills.contains_key("big"));
        assert!(discovery.diagnostics.iter().any(|diagnostic| {
            diagnostic.path.ends_with("big/SKILL.md")
                && diagnostic.message.contains("skill discovery read limit")
        }));
    }

    #[test]
    fn discover_skills_reports_non_regular_skill_file_non_fatally() {
        let temp = TempDir::new().unwrap();
        let mc_skills = temp.path().join("mc/skills");
        let repo_skills = temp.path().join("repo/.agents/skills");
        fs::create_dir_all(mc_skills.join("dir/SKILL.md")).unwrap();
        fs::create_dir_all(repo_skills.join("valid")).unwrap();
        fs::write(repo_skills.join("valid/SKILL.md"), "valid").unwrap();

        let discovery = discover_skills(&SkillRoots {
            mc_skills,
            repo_skills,
            legacy_agents_skills: temp.path().join("legacy/skills"),
        });

        assert!(discovery.skills.contains_key("valid"));
        assert!(!discovery.skills.contains_key("dir"));
        assert!(discovery.diagnostics.iter().any(|diagnostic| {
            diagnostic.path.ends_with("dir/SKILL.md") && diagnostic.message.contains("regular file")
        }));
    }

    #[test]
    fn filter_enabled_skills_omits_disabled_and_preserves_diagnostics() {
        let temp = TempDir::new().unwrap();
        let mc_skills = temp.path().join("mc/skills");
        fs::create_dir_all(mc_skills.join("review")).unwrap();
        fs::create_dir_all(mc_skills.join("plan")).unwrap();
        fs::write(mc_skills.join("review/SKILL.md"), "review").unwrap();
        fs::write(mc_skills.join("plan/SKILL.md"), "plan").unwrap();
        let mut discovery = discover_skills(&SkillRoots {
            mc_skills,
            repo_skills: temp.path().join("missing-repo"),
            legacy_agents_skills: temp.path().join("missing-legacy"),
        });
        discovery.diagnostics.push(SkillDiagnostic {
            path: temp.path().join("bad"),
            message: "kept".to_string(),
        });

        let enabled = filter_enabled_skills(
            &discovery,
            &BTreeSet::from(["review".to_string(), "unknown".to_string()]),
        );

        assert!(!enabled.skills.contains_key("review"));
        assert!(enabled.skills.contains_key("plan"));
        assert_eq!(enabled.diagnostics, discovery.diagnostics);
        assert!(discovery.skills.contains_key("review"));
    }
}
