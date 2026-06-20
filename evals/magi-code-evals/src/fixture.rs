use std::collections::HashMap;
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{EvalHarnessError, Result};

const STDERR_LIMIT: usize = 8 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct PromptFixture {
    pub system_prompt: String,
    #[serde(rename = "tools")]
    pub tool_schemas: Value,
}

#[derive(Debug)]
pub struct PromptFixtureLoader {
    repo_root: Option<PathBuf>,
    magi_code_bin: Option<PathBuf>,
    cache: HashMap<String, PromptFixture>,
}

impl PromptFixtureLoader {
    pub fn new() -> Result<Self> {
        Ok(Self {
            repo_root: Some(resolve_repo_root()?),
            magi_code_bin: env::var_os("MAGI_CODE_BIN").map(PathBuf::from),
            cache: HashMap::new(),
        })
    }

    pub fn with_repo_root(repo_root: impl Into<PathBuf>) -> Self {
        Self {
            repo_root: Some(repo_root.into()),
            magi_code_bin: env::var_os("MAGI_CODE_BIN").map(PathBuf::from),
            cache: HashMap::new(),
        }
    }

    pub fn with_magi_code_bin(magi_code_bin: impl Into<PathBuf>) -> Self {
        Self {
            repo_root: None,
            magi_code_bin: Some(magi_code_bin.into()),
            cache: HashMap::new(),
        }
    }

    pub fn load_provider(&mut self, provider: impl AsRef<str>) -> Result<PromptFixture> {
        let provider = provider.as_ref();
        if let Some(fixture) = self.cache.get(provider) {
            return Ok(fixture.clone());
        }

        let fixture = self.load_uncached(provider)?;
        self.cache.insert(provider.to_owned(), fixture.clone());
        Ok(fixture)
    }

    pub fn cached_provider_count(&self) -> usize {
        self.cache.len()
    }

    fn load_uncached(&self, provider: &str) -> Result<PromptFixture> {
        let output = if let Some(bin) = &self.magi_code_bin {
            Command::new(bin)
                .args(["--dump-prompt", "--provider", provider])
                .output()
                .map_err(|source| EvalHarnessError::PromptDumpSpawn {
                    program: bin.display().to_string(),
                    source,
                })?
        } else {
            let repo_root = self
                .repo_root
                .as_ref()
                .ok_or_else(|| EvalHarnessError::RepoRoot {
                    manifest_dir: manifest_dir(),
                })?;
            let manifest_path = repo_root.join("Cargo.toml");
            let mut command = Command::new("cargo");
            command
                .arg("run")
                .arg("--manifest-path")
                .arg(&manifest_path)
                .args([
                    "--bin",
                    "magi-code",
                    "--",
                    "--dump-prompt",
                    "--provider",
                    provider,
                ]);
            command
                .output()
                .map_err(|source| EvalHarnessError::PromptDumpSpawn {
                    program: "cargo".to_owned(),
                    source,
                })?
        };

        let stderr = bounded_utf8(&output.stderr);
        if !output.status.success() {
            return Err(EvalHarnessError::PromptDumpFailed {
                provider: provider.to_owned(),
                status: output.status.to_string(),
                stderr,
            });
        }

        serde_json::from_slice(&output.stdout).map_err(|source| EvalHarnessError::PromptDumpJson {
            provider: provider.to_owned(),
            source,
            stderr,
        })
    }
}

fn resolve_repo_root() -> Result<PathBuf> {
    if let Some(repo_root) = env::var_os("MAGI_CODE_REPO").map(PathBuf::from) {
        return Ok(repo_root);
    }

    let manifest_dir = manifest_dir();
    let fallback = manifest_dir.join("../..");
    if fallback.join("Cargo.toml").is_file() {
        return Ok(normalize_path(&fallback));
    }

    Err(EvalHarnessError::RepoRoot { manifest_dir })
}

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn normalize_path(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn bounded_utf8(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    if text.len() <= STDERR_LIMIT {
        return text.into_owned();
    }

    let mut end = STDERR_LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…[stderr truncated]", &text[..end])
}
