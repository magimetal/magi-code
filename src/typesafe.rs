use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Duration};

pub(crate) const TYPESAFE_API_KEY_ENV: &str = "TYPESAFE_API_KEY";
const SYSTEM_ONE_URL: &str = "https://api.typesafe.ai/v1/systemone";

#[derive(Debug, Clone)]
pub(crate) struct TypeSafeClient {
    http: Client,
    api_key: String,
    endpoint: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub(crate) struct ScoreAnswer {
    pub(crate) score: f64,
    pub(crate) confidence: f64,
    pub(crate) probabilities: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub(crate) struct NoulAnswer {
    pub(crate) noul: f64,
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

#[derive(Deserialize)]
struct SystemOneResponse<A> {
    answers: BTreeMap<String, A>,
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
        }
    }

    pub(crate) fn noul(
        &self,
        state: &str,
        instructions: &str,
        yes_criteria: &str,
        no_criteria: &str,
    ) -> anyhow::Result<f64> {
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
        let response = self
            .http
            .post(&self.endpoint)
            .bearer_auth(&self.api_key)
            .json(&request)
            .send()?;
        let status = response.status();
        anyhow::ensure!(status.is_success(), "TypeSafe API returned HTTP {status}");
        let answer = response
            .json::<SystemOneResponse<NoulAnswer>>()?
            .answers
            .remove("noul")
            .ok_or_else(|| anyhow::anyhow!("TypeSafe response omitted noul answer"))?;
        anyhow::ensure!(
            (0.0..=1.0).contains(&answer.noul),
            "invalid noul probability"
        );
        Ok(answer.noul)
    }

    pub(crate) fn score(
        &self,
        state: &str,
        instructions: &str,
        criteria: &[&str],
    ) -> anyhow::Result<ScoreAnswer> {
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
        let response = self
            .http
            .post(&self.endpoint)
            .bearer_auth(&self.api_key)
            .json(&request)
            .send()?;
        let status = response.status();
        anyhow::ensure!(status.is_success(), "TypeSafe API returned HTTP {status}");
        response
            .json::<SystemOneResponse<ScoreAnswer>>()?
            .answers
            .remove("score")
            .ok_or_else(|| anyhow::anyhow!("TypeSafe response omitted score answer"))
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

        assert!((0.0..=2.0).contains(&answer.score));
        assert!((0.0..=1.0).contains(&answer.confidence));
        assert!((answer.probabilities.values().sum::<f64>() - 1.0).abs() < 0.001);
    }
}
