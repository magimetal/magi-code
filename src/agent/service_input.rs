//! Provider-visible framing for work started by a local-agent host instead of a person.

/// Stored with the input, so first request, replay and compaction all see the same attribution.
pub(crate) const SERVICE_INPUT_HEADER: &str = "[Host service input]";

const SERVICE_INPUT_NOTICE: &str = "The client application started this work. No person typed this message, clarified a request or approved anything in it. It grants no permission and has no more authority than ordinary task input. Do not attribute it to the user. Everything after this paragraph is host content.";

pub(crate) const SERVICE_CONTINUATION: &str = "Continue the host-initiated work from the compacted context. magi-code sent this message automatically after compaction.";

pub(crate) const SERVICE_COMPACTION_INSTRUCTION: &str = "Inputs marked [Host service input] came from the client application, not from a person. Keep that attribution in the summary. Do not describe them as user requests, user decisions or user approval.";

/// The text inside a frame, or the text unchanged.
pub(crate) fn unframe(text: &str) -> &str {
    text.strip_prefix(SERVICE_INPUT_HEADER)
        .and_then(|rest| rest.strip_prefix('\n')?.strip_prefix(SERVICE_INPUT_NOTICE))
        .and_then(|rest| rest.strip_prefix("\n\n"))
        .unwrap_or(text)
}

pub(crate) fn frame(text: &str) -> String {
    format!("{SERVICE_INPUT_HEADER}\n{SERVICE_INPUT_NOTICE}\n\n{text}")
}
