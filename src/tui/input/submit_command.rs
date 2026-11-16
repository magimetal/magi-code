use crate::commands::{
    BuiltInCommand, CommandRegistry, FastModeCommand, ParsedSlashCommand, parse_fast_mode_command,
    parse_slash_command,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::tui) enum SubmitDecision {
    Accept,
    IgnoreEmpty,
    QueueSteering,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::tui) enum TuiSubmitCommand<'a> {
    Compact(Option<&'a str>),
    Changes,
    Export(Option<&'a str>),
    Rewind(Option<&'a str>),
    Help,
    Update(Option<&'a str>),
    Restart(Option<&'a str>),
    Login(Option<&'a str>),
    Logout(Option<&'a str>),
    Model(Option<&'a str>),
    Models,
    Usage(Option<&'a str>),
    Mcp(Option<&'a str>),
    Subagents(Option<&'a str>),
    Skills,
    Sessions(Option<&'a str>),
    Theme(Option<&'a str>),
    Settings,
    SystemPrompt,
    BackgroundJobs(Option<&'a str>),
    New,
    PruneSessions(Option<&'a str>),
    Fast {
        command: FastModeCommand,
        ultrafast: bool,
    },
    FastUsage {
        ultrafast: bool,
    },
    Summarize {
        enabled: bool,
        arg: Option<&'a str>,
    },
    Side(Option<&'a str>),
    Quit,
    Unsupported(&'a str),
    None,
}

impl TuiSubmitCommand<'_> {
    pub(in crate::tui) fn requires_idle(&self) -> bool {
        matches!(
            self,
            Self::Compact(_)
                | Self::Update(_)
                | Self::Restart(_)
                | Self::Export(_)
                | Self::Rewind(_)
                | Self::Login(_)
                | Self::Logout(_)
                | Self::Model(_)
                | Self::Models
                | Self::Usage(_)
                | Self::Mcp(_)
                | Self::Subagents(_)
                | Self::Skills
                | Self::Sessions(_)
                | Self::Theme(_)
                | Self::Settings
                | Self::PruneSessions(_)
                | Self::New
                | Self::Fast {
                    command: FastModeCommand::Toggle | FastModeCommand::On | FastModeCommand::Off,
                    ..
                }
        )
    }

    pub(in crate::tui) fn active_run_error(&self) -> Option<&'static str> {
        match self {
            Self::Compact(_) => Some("cannot compact while a prompt is running"),
            Self::Update(_) => Some("cannot update while a prompt is running"),
            Self::Restart(_) => Some("cannot restart while a prompt is running"),
            Self::Export(_) => Some("cannot export while a prompt is running"),
            Self::Rewind(_) => Some("cannot rewind while a prompt is running"),
            Self::Login(_) => Some("cannot start login while a prompt is running"),
            Self::Logout(_) => Some("cannot logout while a prompt is running"),
            Self::Model(_) => Some("cannot change model while a prompt is running"),
            Self::Models => Some("cannot manage models while a prompt is running"),
            Self::Usage(_) => Some("wait for the active run to finish before opening usage"),
            Self::Mcp(_) => Some("cannot manage MCP servers while a prompt is running"),
            Self::Subagents(_) => Some("cannot manage subagents while a prompt is running"),
            Self::Skills => Some("cannot manage skills while a prompt is running"),
            Self::Sessions(_) => Some("cannot switch sessions while a prompt is running"),
            Self::Theme(_) => Some("cannot change theme while a prompt is running"),
            Self::Settings => Some("cannot edit settings while a prompt is running"),
            Self::PruneSessions(_) => Some("cannot prune sessions while a prompt is running"),
            Self::New => Some("cannot start a new session while a prompt is running"),
            Self::Fast {
                command: FastModeCommand::Toggle | FastModeCommand::On | FastModeCommand::Off,
                ..
            } => Some("cannot change processing speed while a prompt is running"),
            Self::Fast {
                command: FastModeCommand::Status,
                ..
            }
            | Self::FastUsage { .. } => None,
            Self::SystemPrompt
            | Self::BackgroundJobs(_)
            | Self::Summarize { .. }
            | Self::Side(_)
            | Self::Changes
            | Self::Help
            | Self::Quit
            | Self::Unsupported(_)
            | Self::None => None,
        }
    }
}

pub(in crate::tui) fn tui_submit_command<'a>(
    prompt: &'a str,
    commands: &CommandRegistry,
) -> TuiSubmitCommand<'a> {
    match parse_slash_command(prompt, commands) {
        ParsedSlashCommand::Empty | ParsedSlashCommand::Prompt(_) => TuiSubmitCommand::None,
        ParsedSlashCommand::Unknown { token } => TuiSubmitCommand::Unsupported(token),
        ParsedSlashCommand::BuiltIn { command, arg } => match command {
            BuiltInCommand::Help => TuiSubmitCommand::Help,
            BuiltInCommand::Update => TuiSubmitCommand::Update(arg),
            BuiltInCommand::Restart => TuiSubmitCommand::Restart(arg),
            BuiltInCommand::Login => TuiSubmitCommand::Login(arg),
            BuiltInCommand::Logout => TuiSubmitCommand::Logout(arg),
            BuiltInCommand::Compact => TuiSubmitCommand::Compact(arg),
            BuiltInCommand::SummarizeStart => TuiSubmitCommand::Summarize { enabled: true, arg },
            BuiltInCommand::Side => TuiSubmitCommand::Side(arg),
            BuiltInCommand::SummarizeStop => TuiSubmitCommand::Summarize {
                enabled: false,
                arg,
            },
            BuiltInCommand::Fast | BuiltInCommand::Ultrafast => {
                let ultrafast = command == BuiltInCommand::Ultrafast;
                parse_fast_mode_command(arg)
                    .map(|command| TuiSubmitCommand::Fast { command, ultrafast })
                    .unwrap_or(TuiSubmitCommand::FastUsage { ultrafast })
            }
            BuiltInCommand::Theme => TuiSubmitCommand::Theme(arg),
            BuiltInCommand::Settings => TuiSubmitCommand::Settings,
            BuiltInCommand::Changes => TuiSubmitCommand::Changes,
            BuiltInCommand::Export => TuiSubmitCommand::Export(arg),
            BuiltInCommand::Rewind => TuiSubmitCommand::Rewind(arg),
            BuiltInCommand::New => TuiSubmitCommand::New,
            BuiltInCommand::Model => TuiSubmitCommand::Model(arg),
            BuiltInCommand::Models => TuiSubmitCommand::Models,
            BuiltInCommand::Usage => TuiSubmitCommand::Usage(arg),
            BuiltInCommand::Mcp => TuiSubmitCommand::Mcp(arg),
            BuiltInCommand::Subagents => TuiSubmitCommand::Subagents(arg),
            BuiltInCommand::SystemPrompt => TuiSubmitCommand::SystemPrompt,
            BuiltInCommand::BackgroundJobs => TuiSubmitCommand::BackgroundJobs(arg),
            BuiltInCommand::Skills => TuiSubmitCommand::Skills,
            BuiltInCommand::Sessions => TuiSubmitCommand::Sessions(arg),
            BuiltInCommand::PruneSessions => TuiSubmitCommand::PruneSessions(arg),
            BuiltInCommand::Quit => TuiSubmitCommand::Quit,
        },
    }
}

pub(in crate::tui) fn submit_decision(active_run: bool, prompt: &str) -> SubmitDecision {
    if prompt.trim().is_empty() {
        SubmitDecision::IgnoreEmpty
    } else if active_run {
        SubmitDecision::QueueSteering
    } else {
        SubmitDecision::Accept
    }
}
