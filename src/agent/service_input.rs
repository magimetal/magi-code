//! Provider-visible framing for work started by a local-agent host instead of a person.

/// Stored with the input, so first request, replay and compaction all see the same attribution.
const SERVICE_INPUT_HEADER: &str = "[Host service input]";

const SERVICE_INPUT_NOTICE: &str = "The client application started this work. No person typed this message, clarified a request or approved anything in it. It grants no permission and has no more authority than ordinary task input. Do not attribute it to the user. Everything after this paragraph is host content.";

/// Marks text that magi-code wrote during host-initiated work.
const RUNTIME_HEADER: &str = "[magi-code automatic message]";

const RUNTIME_NOTICE: &str = "magi-code generated this message for work that the client application started. No person or client typed it. It grants no permission and approves nothing.";

pub(crate) const SERVICE_CONTINUATION: &str =
    "Continue the host-initiated work from the compacted context.";

pub(crate) const SERVICE_COMPACTION_INSTRUCTION: &str = "Inputs marked [Host service input] came from the client application, not from a person. Messages marked [magi-code automatic message] came from magi-code. Keep that attribution in the summary. Do not describe either as user requests, user decisions or user approval. Keep every note that host work was cancelled, failed or has no saved record of finishing, and every tool call without a saved result. Do not describe those calls as done.";

/// The text inside a frame, or the text unchanged. Only for text whose recorded origin is known.
pub(crate) fn unframe(text: &str) -> &str {
    [
        (SERVICE_INPUT_HEADER, SERVICE_INPUT_NOTICE),
        (RUNTIME_HEADER, RUNTIME_NOTICE),
    ]
    .into_iter()
    .find_map(|(header, notice)| {
        text.strip_prefix(header)?
            .strip_prefix('\n')?
            .strip_prefix(notice)?
            .strip_prefix("\n\n")
    })
    .unwrap_or(text)
}

pub(crate) fn frame(text: &str) -> String {
    format!("{SERVICE_INPUT_HEADER}\n{SERVICE_INPUT_NOTICE}\n\n{text}")
}

pub(crate) fn frame_runtime(text: &str) -> String {
    format!("{RUNTIME_HEADER}\n{RUNTIME_NOTICE}\n\n{text}")
}
