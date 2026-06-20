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
    XHigh,
    Max,
}

impl ThinkingLevel {
    pub(crate) const ALL: [Self; 6] = [
        Self::Default,
        Self::Low,
        Self::Medium,
        Self::High,
        Self::XHigh,
        Self::Max,
    ];
    pub(crate) const GENERIC_EXPLICIT: [Self; 4] =
        [Self::Default, Self::Low, Self::Medium, Self::High];
    pub(crate) const GPT_5_5: [Self; 5] = [
        Self::Default,
        Self::Low,
        Self::Medium,
        Self::High,
        Self::XHigh,
    ];
    pub(crate) const GLM_5_2: [Self; 3] = [Self::Default, Self::High, Self::Max];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::XHigh => "XHigh",
            Self::Max => "Max",
        }
    }

    pub(crate) fn explicit_effort(self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            Self::Low => Some("low"),
            Self::Medium => Some("medium"),
            Self::High => Some("high"),
            Self::XHigh => Some("xhigh"),
            Self::Max => Some("max"),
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
            "xhigh" => Ok(Self::XHigh),
            "max" => Ok(Self::Max),
            other => Err(format!(
                "invalid thinking_level '{other}'; expected one of: default, low, medium, high, xhigh, max"
            )),
        }
    }
}

pub(crate) fn built_in_thinking_levels(
    provider: &str,
    model: &str,
) -> Option<&'static [ThinkingLevel]> {
    if provider == crate::providers::OPENAI_CODEX_PROVIDER {
        if model == "gpt-5.5" {
            return Some(&ThinkingLevel::GPT_5_5);
        }
        if model.starts_with("gpt-5") || model.starts_with('o') {
            return Some(&ThinkingLevel::GENERIC_EXPLICIT);
        }
    }
    if (provider == "zai" && model == "glm-5.2") || model == "zai/glm-5.2" {
        return Some(&ThinkingLevel::GLM_5_2);
    }
    None
}

pub(crate) fn default_thinking_levels() -> Vec<ThinkingLevel> {
    vec![ThinkingLevel::Default]
}

pub(crate) fn available_thinking_levels(
    provider: &str,
    model: &str,
    catalog_levels: Option<&[ThinkingLevel]>,
) -> Vec<ThinkingLevel> {
    if let Some(levels) = catalog_levels.filter(|levels| !levels.is_empty()) {
        return normalize_thinking_levels(levels);
    }
    built_in_thinking_levels(provider, model)
        .map(<[ThinkingLevel]>::to_vec)
        .unwrap_or_else(default_thinking_levels)
}

pub(crate) fn normalize_thinking_levels(levels: &[ThinkingLevel]) -> Vec<ThinkingLevel> {
    let mut normalized = Vec::new();
    if !levels.is_empty() {
        normalized.push(ThinkingLevel::Default);
    }
    for candidate in ThinkingLevel::ALL {
        if candidate != ThinkingLevel::Default
            && levels.contains(&candidate)
            && !normalized.contains(&candidate)
        {
            normalized.push(candidate);
        }
    }
    if normalized.is_empty() {
        default_thinking_levels()
    } else {
        normalized
    }
}

pub(crate) fn resolve_thinking_level(
    available: &[ThinkingLevel],
    selected: ThinkingLevel,
) -> ThinkingLevel {
    if available.contains(&selected) {
        selected
    } else {
        ThinkingLevel::Default
    }
}

pub(crate) fn next_thinking_level(
    available: &[ThinkingLevel],
    selected: ThinkingLevel,
) -> Option<ThinkingLevel> {
    if available.len() <= 1 {
        return None;
    }
    let current = available
        .iter()
        .position(|level| *level == selected)
        .unwrap_or(0);
    Some(available[(current + 1) % available.len()])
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
        assert_eq!(
            "xhigh".parse::<ThinkingLevel>().unwrap(),
            ThinkingLevel::XHigh
        );
        assert_eq!("max".parse::<ThinkingLevel>().unwrap(), ThinkingLevel::Max);
        assert_eq!(ThinkingLevel::Medium.to_string(), "medium");
        assert_eq!(ThinkingLevel::XHigh.to_string(), "xhigh");
        assert_eq!(ThinkingLevel::Max.to_string(), "max");
        assert_eq!(ThinkingLevel::High.label(), "High");
        assert_eq!(ThinkingLevel::XHigh.label(), "XHigh");
        assert!("invalid".parse::<ThinkingLevel>().is_err());
        assert_eq!(
            ThinkingLevel::ALL,
            [
                ThinkingLevel::Default,
                ThinkingLevel::Low,
                ThinkingLevel::Medium,
                ThinkingLevel::High,
                ThinkingLevel::XHigh,
                ThinkingLevel::Max,
            ]
        );
    }

    #[test]
    fn built_in_exact_thinking_levels_match_model_capabilities() {
        assert_eq!(
            available_thinking_levels(crate::providers::OPENAI_CODEX_PROVIDER, "gpt-5.5", None),
            vec![
                ThinkingLevel::Default,
                ThinkingLevel::Low,
                ThinkingLevel::Medium,
                ThinkingLevel::High,
                ThinkingLevel::XHigh,
            ]
        );
        assert_eq!(
            available_thinking_levels("zai", "glm-5.2", None),
            vec![
                ThinkingLevel::Default,
                ThinkingLevel::High,
                ThinkingLevel::Max
            ]
        );
        assert_eq!(
            available_thinking_levels("custom", "zai/glm-5.2", None),
            vec![
                ThinkingLevel::Default,
                ThinkingLevel::High,
                ThinkingLevel::Max
            ]
        );
        for model in ["gpt-5", "gpt-5-nano", "o3", "o4-mini"] {
            assert_eq!(
                available_thinking_levels(crate::providers::OPENAI_CODEX_PROVIDER, model, None),
                ThinkingLevel::GENERIC_EXPLICIT
            );
        }
    }

    #[test]
    fn unsupported_models_and_unsupported_selected_levels_fall_back_to_default() {
        let available =
            available_thinking_levels(crate::providers::OPENAI_CODEX_PROVIDER, "gpt-4.1", None);
        assert_eq!(available, vec![ThinkingLevel::Default]);
        assert_eq!(
            available_thinking_levels("custom", "gpt-5", None),
            vec![ThinkingLevel::Default]
        );
        assert_eq!(
            resolve_thinking_level(&available, ThinkingLevel::High),
            ThinkingLevel::Default
        );
        assert_eq!(
            next_thinking_level(&available, ThinkingLevel::Default),
            None
        );
    }

    #[test]
    fn catalog_levels_take_precedence_and_cycle_within_allowed_levels() {
        let available = available_thinking_levels(
            crate::providers::OPENAI_CODEX_PROVIDER,
            "gpt-5.5",
            Some(&[ThinkingLevel::Max, ThinkingLevel::High, ThinkingLevel::High]),
        );
        assert_eq!(
            available,
            vec![
                ThinkingLevel::Default,
                ThinkingLevel::High,
                ThinkingLevel::Max
            ]
        );
        assert_eq!(
            resolve_thinking_level(&available, ThinkingLevel::Max),
            ThinkingLevel::Max
        );
        assert_eq!(
            resolve_thinking_level(&available, ThinkingLevel::XHigh),
            ThinkingLevel::Default
        );
        assert_eq!(
            next_thinking_level(&available, ThinkingLevel::Default),
            Some(ThinkingLevel::High)
        );
        assert_eq!(
            next_thinking_level(&available, ThinkingLevel::High),
            Some(ThinkingLevel::Max)
        );
        assert_eq!(
            next_thinking_level(&available, ThinkingLevel::Max),
            Some(ThinkingLevel::Default)
        );
    }
}
