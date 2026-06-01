use crate::commands::BuiltInCommand;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::tui) enum SubmitDecision {
    Accept,
    IgnoreEmpty,
    RejectActive,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::tui) enum TuiSubmitCommand<'a> {
    Compact(Option<&'a str>),
    Help,
    Login(Option<&'a str>),
    Logout(Option<&'a str>),
    Model(Option<&'a str>),
    Skills,
    Sessions(Option<&'a str>),
    SystemPrompt,
    New,
    PruneSessions(Option<&'a str>),
    Quit,
    Unsupported(&'a str),
    None,
}

impl TuiSubmitCommand<'_> {
    pub(in crate::tui) fn requires_idle(&self) -> bool {
        matches!(
            self,
            Self::Compact(_)
                | Self::Login(_)
                | Self::Logout(_)
                | Self::Model(_)
                | Self::Skills
                | Self::Sessions(_)
                | Self::PruneSessions(_)
                | Self::New
        )
    }

    pub(in crate::tui) fn active_run_error(&self) -> Option<&'static str> {
        match self {
            Self::Compact(_) => Some("cannot compact while a prompt is running"),
            Self::Login(_) => Some("cannot start login while a prompt is running"),
            Self::Logout(_) => Some("cannot logout while a prompt is running"),
            Self::Model(_) => Some("cannot change model while a prompt is running"),
            Self::Skills => Some("cannot manage skills while a prompt is running"),
            Self::Sessions(_) => Some("cannot switch sessions while a prompt is running"),
            Self::PruneSessions(_) => Some("cannot prune sessions while a prompt is running"),
            Self::New => Some("cannot start a new session while a prompt is running"),
            Self::SystemPrompt | Self::Help | Self::Quit | Self::Unsupported(_) | Self::None => {
                None
            }
        }
    }
}

pub(in crate::tui) fn tui_submit_command(prompt: &str) -> TuiSubmitCommand<'_> {
    let Some(token) = slash_command_token(prompt) else {
        return TuiSubmitCommand::None;
    };
    let arg = slash_command_arg(prompt);
    match built_in_command_for_token(token) {
        Some(BuiltInCommand::Help) => TuiSubmitCommand::Help,
        Some(BuiltInCommand::Login) => TuiSubmitCommand::Login(arg),
        Some(BuiltInCommand::Logout) => TuiSubmitCommand::Logout(arg),
        Some(BuiltInCommand::Compact) => TuiSubmitCommand::Compact(arg),
        Some(BuiltInCommand::New) => TuiSubmitCommand::New,
        Some(BuiltInCommand::Model) => TuiSubmitCommand::Model(arg),
        Some(BuiltInCommand::SystemPrompt) => TuiSubmitCommand::SystemPrompt,
        Some(BuiltInCommand::Skills) => TuiSubmitCommand::Skills,
        Some(BuiltInCommand::Sessions) => TuiSubmitCommand::Sessions(arg),
        Some(BuiltInCommand::PruneSessions) => TuiSubmitCommand::PruneSessions(arg),
        Some(BuiltInCommand::Quit) => TuiSubmitCommand::Quit,
        None => TuiSubmitCommand::Unsupported(token),
    }
}

pub(in crate::tui) fn submit_decision(active_run: bool, prompt: &str) -> SubmitDecision {
    if prompt.trim().is_empty() {
        SubmitDecision::IgnoreEmpty
    } else if active_run {
        SubmitDecision::RejectActive
    } else {
        SubmitDecision::Accept
    }
}

pub(in crate::tui) fn slash_command_token(prompt: &str) -> Option<&str> {
    let trimmed = prompt.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    Some(
        trimmed
            .split_once(char::is_whitespace)
            .map(|(command, _)| command)
            .unwrap_or(trimmed),
    )
}

fn slash_command_arg(prompt: &str) -> Option<&str> {
    prompt
        .trim()
        .split_once(char::is_whitespace)
        .map(|(_, arg)| arg.trim())
        .filter(|arg| !arg.is_empty())
}

fn built_in_command_for_token(token: &str) -> Option<BuiltInCommand> {
    let name = token.strip_prefix('/')?;
    BuiltInCommand::ALL
        .iter()
        .copied()
        .find(|command| command.name() == name)
}

#[cfg(test)]
pub(in crate::tui) fn is_new_session_command(prompt: &str) -> bool {
    matches!(tui_submit_command(prompt), TuiSubmitCommand::New)
}

#[cfg(test)]
pub(in crate::tui) fn is_quit_command(prompt: &str) -> bool {
    matches!(tui_submit_command(prompt), TuiSubmitCommand::Quit)
}

#[cfg(test)]
pub(in crate::tui) fn unsupported_slash_command(prompt: &str) -> Option<&str> {
    match tui_submit_command(prompt) {
        TuiSubmitCommand::Unsupported(command) => Some(command),
        TuiSubmitCommand::Compact(_)
        | TuiSubmitCommand::Help
        | TuiSubmitCommand::Login(_)
        | TuiSubmitCommand::Logout(_)
        | TuiSubmitCommand::Model(_)
        | TuiSubmitCommand::Skills
        | TuiSubmitCommand::Sessions(_)
        | TuiSubmitCommand::PruneSessions(_)
        | TuiSubmitCommand::SystemPrompt
        | TuiSubmitCommand::New
        | TuiSubmitCommand::Quit
        | TuiSubmitCommand::None => None,
    }
}
