use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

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

pub fn load_skill(path: &Path) -> anyhow::Result<Skill> {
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
