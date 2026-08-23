pub(crate) const DANGLING_TOOL_INTENT_REASON: &str = "dangling_tool_intent";
pub(crate) const DANGLING_TOOL_INTENT_PROMPT: &str = "You said you would invoke tools but emitted no tool call. Invoke the required tools now, or provide a final answer explaining why you cannot.";

use std::collections::HashSet;

pub(crate) fn is_dangling_tool_intent(text: &str, advertised_tool_names: &HashSet<String>) -> bool {
    let text = text.trim();
    if text.is_empty()
        || text
            .chars()
            .any(|character| matches!(character, '"' | '`' | '‘' | '’' | '“' | '”'))
        || text
            .chars()
            .any(|character| character.is_whitespace() && character != ' ')
    {
        return false;
    }

    let Some(text) = text.strip_suffix('.') else {
        return false;
    };
    let tokens = text.split_whitespace().collect::<Vec<_>>();
    if tokens.is_empty() {
        return false;
    }
    let lowered_tokens = tokens
        .iter()
        .map(|token| token.to_ascii_lowercase())
        .collect::<Vec<_>>();
    if lowered_tokens.first().map(String::as_str) == Some("now") {
        let action_index =
            1 + usize::from(lowered_tokens.get(1).map(String::as_str) == Some("actually"));
        if lowered_tokens.get(action_index).map(String::as_str) == Some("running") {
            let target_start = action_index + 1;
            return target_start < tokens.len()
                && matches_tool_target(&tokens[target_start..], advertised_tool_names);
        }
    }

    let Some(prefix_len) = promise_prefix_len(&lowered_tokens) else {
        return false;
    };

    let action_index = prefix_len
        + usize::from(lowered_tokens.get(prefix_len).map(String::as_str) == Some("actually"));
    if !matches!(
        lowered_tokens.get(action_index).map(String::as_str),
        Some("invoke" | "use" | "call")
    ) {
        return false;
    }

    let target_start = action_index + 1;
    let target_end = lowered_tokens.len().saturating_sub(1);
    if target_start >= target_end || lowered_tokens.last().map(String::as_str) != Some("now") {
        return false;
    }

    matches_tool_target(&tokens[target_start..target_end], advertised_tool_names)
}

fn matches_tool_target(target: &[&str], advertised_tool_names: &HashSet<String>) -> bool {
    let mut index = 0;
    if target
        .get(index)
        .is_some_and(|token| is_leading_article(token))
    {
        index += 1;
    }
    if index >= target.len() {
        return false;
    }

    if target[index] == "tool" {
        if index + 1 == target.len() {
            return true;
        }
        return index + 2 == target.len() && target[index + 1].eq_ignore_ascii_case("x");
    }
    if target[index] == "tools" {
        return index + 1 == target.len();
    }

    let Some(first_name) = target.get(index) else {
        return false;
    };
    if !is_advertised_tool(first_name, advertised_tool_names) {
        return false;
    }
    index += 1;

    if index == target.len() {
        return true;
    }
    if index + 1 == target.len() && is_trailing_tool_suffix(target[index]) {
        return true;
    }
    if target.get(index) != Some(&"and") {
        return false;
    }
    index += 1;
    if target
        .get(index)
        .is_some_and(|token| is_leading_article(token))
    {
        index += 1;
    }
    let Some(second_name) = target.get(index) else {
        return false;
    };
    if !is_advertised_tool(second_name, advertised_tool_names) {
        return false;
    }
    index += 1;
    if index == target.len() {
        return first_name != second_name;
    }
    if index + 1 == target.len() && is_trailing_tool_suffix(target[index]) {
        return first_name != second_name;
    }
    false
}

fn is_advertised_tool(token: &str, advertised_tool_names: &HashSet<String>) -> bool {
    advertised_tool_names.contains(token)
}

fn is_trailing_tool_suffix(token: &str) -> bool {
    matches!(token, "tool" | "tools")
}

fn is_leading_article(token: &str) -> bool {
    matches!(token, "a" | "an" | "the")
}

fn starts_with(tokens: &[String], words: &[&str]) -> bool {
    tokens.len() >= words.len() && tokens.iter().zip(words).all(|(token, word)| token == word)
}

fn promise_prefix_len(tokens: &[String]) -> Option<usize> {
    if starts_with(tokens, &["okay,", "i'll"]) {
        Some(2)
    } else if tokens.first().map(String::as_str) == Some("i'll") {
        Some(1)
    } else if starts_with(tokens, &["let", "me"]) || starts_with(tokens, &["i", "will"]) {
        Some(2)
    } else if starts_with(tokens, &["i'm", "going", "to"]) {
        Some(3)
    } else if starts_with(tokens, &["i", "am", "going", "to"]) {
        Some(4)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::is_dangling_tool_intent;
    use std::collections::HashSet;

    fn advertised(names: &[&str]) -> HashSet<String> {
        names.iter().map(|name| (*name).to_string()).collect()
    }

    fn standard_tools() -> HashSet<String> {
        advertised(&["browser", "hash_edit", "read", "subagents"])
    }

    #[test]
    fn accepts_exact_generic_and_advertised_targets() {
        let advertised_tools = standard_tools();
        for text in [
            "Let me actually invoke the browser and subagents tools now.",
            "I'll invoke tool X now.",
            "I'll invoke tool now.",
            "I'll invoke tools now.",
            "I'll invoke browser now.",
            "I'll invoke the read now.",
            "I'll invoke the read tool now.",
            "I'll invoke read tools now.",
            "I'll invoke browser and subagents now.",
            "I'll invoke the browser and the subagents tools now.",
            "Okay, I'll use hash_edit now.",
        ] {
            assert!(
                is_dangling_tool_intent(text, &advertised_tools),
                "expected match: {text}"
            );
        }
    }

    #[test]
    fn accepts_fronted_running_tool_announcements() {
        let advertised_tools = standard_tools();
        for text in [
            "Now running the browser tool.",
            "Now actually running the browser tool.",
        ] {
            assert!(
                is_dangling_tool_intent(text, &advertised_tools),
                "expected match: {text}"
            );
        }
    }

    #[test]
    fn fronted_running_tool_announcements_are_strict() {
        let advertised_tools = standard_tools();
        for text in [
            "Now actually running unknown tool.",
            "Now actually running the browser tool later.",
            "Now actually running the browser tool because it is needed.",
            "The process is now running the browser tool.",
            "Now explaining the browser tool.",
            "Now run the browser tool.",
            "Now actually running the browser tool",
            "Now actually running the browser tool!",
            "\"Now actually running the browser tool.\"",
            "`Now actually running the browser tool.`",
            "Now actually running the browser\n tool.",
            "Now actually running the browser\ttool.",
        ] {
            assert!(
                !is_dangling_tool_intent(text, &advertised_tools),
                "unexpected match: {text}"
            );
        }

        let browser_disabled = advertised(&["hash_edit", "read", "subagents"]);
        assert!(!is_dangling_tool_intent(
            "Now actually running the browser tool.",
            &browser_disabled
        ));
    }

    #[test]
    fn dynamic_provider_tool_names_are_exact_matches() {
        let advertised_tools = advertised(&["mcp__server__search"]);

        assert!(is_dangling_tool_intent(
            "I'll invoke mcp__server__search now.",
            &advertised_tools
        ));
        for text in [
            "I'll invoke mcp__other__search now.",
            "I'll invoke arbitrary_tool now.",
            "I'll invoke shell now.",
        ] {
            assert!(
                !is_dangling_tool_intent(text, &advertised_tools),
                "unexpected match: {text}"
            );
        }
    }

    #[test]
    fn generic_targets_are_bounded_and_prose_is_rejected() {
        let advertised_tools = standard_tools();
        for text in [
            "I'll invoke tool documentation now.",
            "I'll invoke documentation about the browser tool now.",
            "I'll invoke the documentation about the browser tool now.",
            "I'll invoke tool browser because now.",
            "I'll invoke tool functions now.",
            "I'll invoke tool X and read now.",
            "I'll invoke tools X now.",
            "I'll invoke tool tool now.",
            "I'll invoke the tool read now.",
            "I'll invoke the browser because now.",
            "I'll invoke the browser to explain now.",
            "I'll invoke browser and subagents and read now.",
            "I'll invoke browser and browser now.",
            "I'll invoke the browser tool tool now.",
            "I'll invoke browser later.",
            "I'll invoke browser now, because the next step is important.",
            "I'll invoke browser now. This explains the next step.",
            "I need to inspect the file. I'll invoke browser now.",
            "\"I'll invoke browser now.\"",
            "I'll invoke `browser` now.",
            "```\nI'll invoke browser now.\n```",
            "I'll invoke browser now!",
            "I'll invoke browser, now.",
            "I'll invoke browser now..",
        ] {
            assert!(
                !is_dangling_tool_intent(text, &advertised_tools),
                "unexpected match: {text}"
            );
        }
    }
}
