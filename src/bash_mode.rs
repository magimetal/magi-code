#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BashModePrompt<'a> {
    pub(crate) original: &'a str,
    pub(crate) command: &'a str,
}

pub(crate) fn parse_bash_mode_prompt(prompt: &str) -> Option<BashModePrompt<'_>> {
    prompt.strip_prefix('!').map(|command| BashModePrompt {
        original: prompt,
        command,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bash_mode_parses_only_leading_bang_and_preserves_remainder() {
        for (input, expected_command) in [
            ("!git status", Some("git status")),
            ("!", Some("")),
            ("! cat file.md\n", Some(" cat file.md\n")),
            ("hello !git status", None),
            ("/help", None),
        ] {
            let parsed = parse_bash_mode_prompt(input);
            assert_eq!(
                parsed.map(|parsed| parsed.command),
                expected_command,
                "{input:?}"
            );
            if let Some(parsed) = parsed {
                assert_eq!(parsed.original, input, "{input:?}");
            }
        }
    }
}
