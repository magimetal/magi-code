use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ThinkingLevel {
    #[default]
    Default,
    Low,
    Medium,
    High,
}

impl ThinkingLevel {
    pub(crate) const ALL: [Self; 4] = [Self::Default, Self::Low, Self::Medium, Self::High];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }

    pub(crate) fn explicit_effort(self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            Self::Low => Some("low"),
            Self::Medium => Some("medium"),
            Self::High => Some("high"),
        }
    }
}

impl fmt::Display for ThinkingLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ThinkingLevel {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim() {
            "default" => Ok(Self::Default),
            "low" => Ok(Self::Low),
            "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            other => Err(format!(
                "invalid thinking_level '{other}'; expected one of: default, low, medium, high"
            )),
        }
    }
}

pub(crate) fn supports_explicit_reasoning(provider: &str, model: &str) -> bool {
    provider == crate::providers::OPENAI_CODEX_PROVIDER
        && (model.starts_with("gpt-5") || model.starts_with('o'))
}

pub(crate) fn available_thinking_levels_for_support(
    explicit_reasoning_supported: bool,
) -> Vec<ThinkingLevel> {
    if explicit_reasoning_supported {
        ThinkingLevel::ALL.to_vec()
    } else {
        vec![ThinkingLevel::Default]
    }
}

pub(crate) fn resolve_thinking_level_for_support(
    explicit_reasoning_supported: bool,
    selected: ThinkingLevel,
) -> ThinkingLevel {
    if explicit_reasoning_supported {
        selected
    } else {
        ThinkingLevel::Default
    }
}

pub(crate) fn next_thinking_level_for_support(
    explicit_reasoning_supported: bool,
    selected: ThinkingLevel,
) -> Option<ThinkingLevel> {
    let levels = available_thinking_levels_for_support(explicit_reasoning_supported);
    if levels.len() <= 1 {
        return None;
    }
    let current = levels
        .iter()
        .position(|level| *level == selected)
        .unwrap_or(0);
    Some(levels[(current + 1) % levels.len()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinking_levels_parse_display_and_cycle_in_stable_order() {
        assert_eq!(
            "default".parse::<ThinkingLevel>().unwrap(),
            ThinkingLevel::Default
        );
        assert_eq!("low".parse::<ThinkingLevel>().unwrap(), ThinkingLevel::Low);
        assert_eq!(ThinkingLevel::Medium.to_string(), "medium");
        assert_eq!(ThinkingLevel::High.label(), "High");
        assert!("invalid".parse::<ThinkingLevel>().is_err());
        assert_eq!(
            ThinkingLevel::ALL,
            [
                ThinkingLevel::Default,
                ThinkingLevel::Low,
                ThinkingLevel::Medium,
                ThinkingLevel::High
            ]
        );
    }

    #[test]
    fn codex_reasoning_models_support_explicit_levels() {
        for model in ["gpt-5", "gpt-5-nano", "o3", "o4-mini"] {
            assert!(supports_explicit_reasoning(
                crate::providers::OPENAI_CODEX_PROVIDER,
                model
            ));
            assert_eq!(
                available_thinking_levels_for_support(supports_explicit_reasoning(
                    crate::providers::OPENAI_CODEX_PROVIDER,
                    model,
                )),
                ThinkingLevel::ALL
            );
        }
    }

    #[test]
    fn unsupported_models_fall_back_to_default() {
        assert!(!supports_explicit_reasoning(
            crate::providers::OPENAI_CODEX_PROVIDER,
            "gpt-4.1"
        ));
        assert!(!supports_explicit_reasoning("custom", "gpt-5"));
        assert_eq!(
            available_thinking_levels_for_support(supports_explicit_reasoning("custom", "gpt-5")),
            vec![ThinkingLevel::Default]
        );
        assert_eq!(
            resolve_thinking_level_for_support(
                supports_explicit_reasoning("custom", "gpt-5"),
                ThinkingLevel::High,
            ),
            ThinkingLevel::Default
        );
        assert_eq!(
            next_thinking_level_for_support(
                supports_explicit_reasoning("custom", "gpt-5"),
                ThinkingLevel::Default,
            ),
            None
        );
    }
}
