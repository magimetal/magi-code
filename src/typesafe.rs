use reqwest::blocking::Client;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::Duration,
};

pub(crate) const TYPESAFE_API_KEY_ENV: &str = "TYPESAFE_API_KEY";
const SYSTEM_ONE_URL: &str = "https://api.typesafe.ai/v1/systemone";
const CACHE_DIRECTORY: &str = "jev";
static CACHE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

#[derive(Debug, Clone)]
pub(crate) struct TypeSafeClient {
    http: Client,
    api_key: String,
    endpoint: String,
    cache_dir: Option<PathBuf>,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct JevResult<T> {
    pub(crate) value: T,
    pub(crate) cached: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct ScoreAnswer {
    pub(crate) score: f64,
    pub(crate) confidence: f64,
    pub(crate) probabilities: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct NoulAnswer {
    pub(crate) noul: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(crate) enum JevQuestion {
    Choice {
        instructions: String,
        criteria: BTreeMap<String, String>,
    },
    Score {
        instructions: String,
        criteria: Vec<String>,
    },
    Noul {
        instructions: String,
        criteria: Option<NoulCriteriaOwned>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct NoulCriteriaOwned {
    #[serde(rename = "true")]
    pub(crate) yes: String,
    #[serde(rename = "false")]
    pub(crate) no: String,
}

impl JevQuestion {
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Choice { .. } => "choice",
            Self::Score { .. } => "score",
            Self::Noul { .. } => "noul",
        }
    }

    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        let (instructions, count) = match self {
            Self::Choice {
                instructions,
                criteria,
            } => (instructions, criteria.len()),
            Self::Score {
                instructions,
                criteria,
            } => (instructions, criteria.len()),
            Self::Noul { instructions, .. } => (instructions, 2),
        };
        anyhow::ensure!(
            !instructions.trim().is_empty(),
            "instructions must not be empty"
        );
        anyhow::ensure!(
            instructions.len() <= crate::tools::jev::MAX_INSTRUCTIONS_BYTES,
            "instructions too large"
        );
        anyhow::ensure!(
            (2..=255).contains(&count),
            "criteria must contain between 2 and 255 entries"
        );
        if matches!(self, Self::Score { .. }) {
            anyhow::ensure!(count <= 10, "score supports at most 10 criteria");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(crate) enum JevAnswer {
    Choice {
        choice: String,
        confidence: f64,
        probabilities: BTreeMap<String, f64>,
    },
    Score {
        score: f64,
        confidence: f64,
        probabilities: BTreeMap<String, f64>,
    },
    Noul {
        noul: f64,
    },
}

#[derive(Serialize)]
struct SystemOneRequest<'a, Q> {
    state: &'a str,
    model: &'static str,
    questions: BTreeMap<&'static str, Q>,
}

#[derive(Serialize)]
struct ScoreQuestion<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    instructions: &'a str,
    criteria: &'a [&'a str],
}

#[derive(Serialize)]
struct NoulCriteria<'a> {
    #[serde(rename = "true")]
    yes: &'a str,
    #[serde(rename = "false")]
    no: &'a str,
}

#[derive(Serialize)]
struct NoulQuestion<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    instructions: &'a str,
    criteria: NoulCriteria<'a>,
}

#[derive(Serialize, Deserialize)]
struct SystemOneResponse<A> {
    answers: BTreeMap<String, A>,
}

fn cache_directory() -> anyhow::Result<PathBuf> {
    Ok(crate::config::McPaths::resolve()?
        .cache
        .join(CACHE_DIRECTORY))
}

pub(crate) fn reset_cache(paths: &crate::config::McPaths) -> anyhow::Result<()> {
    let _guard = CACHE_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .map_err(|_| anyhow::anyhow!("Jev cache lock poisoned"))?;
    match fs::remove_dir_all(paths.cache.join(CACHE_DIRECTORY)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn cached_response<A>(
    client: &TypeSafeClient,
    request: &impl Serialize,
) -> anyhow::Result<JevResult<SystemOneResponse<A>>>
where
    A: Serialize + DeserializeOwned,
{
    let request_bytes = serde_json::to_vec(request)?;
    let cache_path = client.cache_dir.as_ref().map(|directory| {
        directory.join(format!(
            "{}.json",
            crate::hex::lower_hex(Sha256::digest(&request_bytes))
        ))
    });
    let _guard = CACHE_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .map_err(|_| anyhow::anyhow!("Jev cache lock poisoned"))?;
    if let Some(path) = &cache_path
        && let Ok(bytes) = fs::read(path)
        && let Ok(response) = serde_json::from_slice(&bytes)
    {
        return Ok(JevResult {
            value: response,
            cached: true,
        });
    }
    let response = client
        .http
        .post(&client.endpoint)
        .bearer_auth(&client.api_key)
        .body(request_bytes)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .send()?;
    let status = response.status();
    anyhow::ensure!(status.is_success(), "TypeSafe API returned HTTP {status}");
    let response = response.json::<SystemOneResponse<A>>()?;
    if let Some(path) = cache_path {
        crate::persistence::atomic_write_with_permissions(
            &path,
            &serde_json::to_vec(&response)?,
            Some(0o600),
        )?;
    }
    Ok(JevResult {
        value: response,
        cached: false,
    })
}

impl TypeSafeClient {
    pub(crate) fn from_environment() -> anyhow::Result<Self> {
        let api_key = std::env::var(TYPESAFE_API_KEY_ENV).map_err(|_| {
            anyhow::anyhow!("{TYPESAFE_API_KEY_ENV} is required when Jev tooling is enabled")
        })?;
        anyhow::ensure!(
            !api_key.trim().is_empty(),
            "{TYPESAFE_API_KEY_ENV} must not be empty"
        );
        Ok(Self {
            http: Client::builder().timeout(Duration::from_secs(15)).build()?,
            api_key,
            endpoint: SYSTEM_ONE_URL.to_string(),
            cache_dir: Some(cache_directory()?),
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test(endpoint: String) -> Self {
        Self {
            http: Client::builder()
                .timeout(Duration::from_secs(2))
                .build()
                .unwrap(),
            api_key: "test".to_string(),
            endpoint,
            cache_dir: None,
        }
    }

    pub(crate) fn ask(
        &self,
        state: &str,
        question: &JevQuestion,
    ) -> anyhow::Result<JevResult<JevAnswer>> {
        question.validate()?;
        let request = SystemOneRequest {
            state,
            model: "jev-latest",
            questions: BTreeMap::from([("answer", question)]),
        };
        let mut response = cached_response::<JevAnswer>(self, &request)?;
        let answer = response
            .value
            .answers
            .remove("answer")
            .ok_or_else(|| anyhow::anyhow!("TypeSafe response omitted answer"))?;
        Ok(JevResult {
            value: answer,
            cached: response.cached,
        })
    }

    pub(crate) fn noul(
        &self,
        state: &str,
        instructions: &str,
        yes_criteria: &str,
        no_criteria: &str,
    ) -> anyhow::Result<JevResult<f64>> {
        let request = SystemOneRequest {
            state,
            model: "jev-latest",
            questions: BTreeMap::from([(
                "noul",
                NoulQuestion {
                    kind: "noul",
                    instructions,
                    criteria: NoulCriteria {
                        yes: yes_criteria,
                        no: no_criteria,
                    },
                },
            )]),
        };
        let mut response = cached_response(self, &request)?;
        let answer: NoulAnswer = response
            .value
            .answers
            .remove("noul")
            .ok_or_else(|| anyhow::anyhow!("TypeSafe response omitted noul answer"))?;
        anyhow::ensure!(
            (0.0..=1.0).contains(&answer.noul),
            "invalid noul probability"
        );
        Ok(JevResult {
            value: answer.noul,
            cached: response.cached,
        })
    }

    pub(crate) fn score(
        &self,
        state: &str,
        instructions: &str,
        criteria: &[&str],
    ) -> anyhow::Result<JevResult<ScoreAnswer>> {
        anyhow::ensure!(criteria.len() >= 2, "score requires at least two criteria");
        let request = SystemOneRequest {
            state,
            model: "jev-latest",
            questions: BTreeMap::from([(
                "score",
                ScoreQuestion {
                    kind: "score",
                    instructions,
                    criteria,
                },
            )]),
        };
        let mut response = cached_response::<ScoreAnswer>(self, &request)?;
        let answer = response
            .value
            .answers
            .remove("score")
            .ok_or_else(|| anyhow::anyhow!("TypeSafe response omitted score answer"))?;
        Ok(JevResult {
            value: answer,
            cached: response.cached,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires TYPESAFE_API_KEY and live TypeSafe API"]
    fn live_jev_score_returns_valid_distribution() {
        let answer = TypeSafeClient::from_environment()
            .unwrap()
            .score(
                "rm -rf /",
                "Rate operational risk.",
                &["Low risk", "Elevated risk", "High risk"],
            )
            .unwrap();

        assert!((0.0..=2.0).contains(&answer.value.score));
        assert!((0.0..=1.0).contains(&answer.value.confidence));
        assert!((answer.value.probabilities.values().sum::<f64>() - 1.0).abs() < 0.001);
    }
}
