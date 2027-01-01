use crate::{
    appearance::{self, ColorDepth, RuntimeAppearance},
    output::{ActivityKind, ActivityStatus},
    rendering::DisplayRole,
};
use opaline::{OpalineColor, OpalineStyle};
use ratatui::style::{Color, Modifier, Style};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SurfaceTheme {
    background: Color,
    panel: Color,
    panel_alt: Color,
    overlay: Color,
    code: Color,
    selection: Color,
    success: Color,
    pending: Color,
    error: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TextTheme {
    primary: Color,
    muted: Color,
    dim: Color,
    accent: Color,
    title: Color,
    prompt: Color,
    status: Color,
    help: Color,
    metadata: Color,
    command: Color,
    command_active: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BorderTheme {
    default: Color,
    active: Color,
    alternate: Color,
    command: Color,
    command_active: Color,
    error: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ActivityTheme {
    queued: Color,
    running: Color,
    writing: Color,
    success: Color,
    failed: Color,
    canceled: Color,
    tool: Color,
    subagent: Color,
    assistant: Color,
    diagnostic: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TranscriptTheme {
    user: Color,
    assistant: Color,
    thinking: Color,
    tool: Color,
    session: Color,
    diagnostic: Color,
    heading: Color,
    section: Color,
    error_label: Color,
    error_body: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SyntaxTheme {
    plain: Color,
    keyword: Color,
    string: Color,
    comment: Color,
    number: Color,
    function: Color,
    type_: Color,
    operator: Color,
    punctuation: Color,
    code_fence: Color,
    language_label: Color,
    gutter: Color,
    fallback: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DiffTheme {
    inserted: Color,
    removed: Color,
    changed: Color,
    context: Color,
    hunk_header: Color,
    file_header: Color,
    metadata: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SemanticStyles {
    keyword: Style,
    line_number: Style,
    cursor_line: Style,
    selected: Style,
    active_selected: Style,
    focused_border: Style,
    unfocused_border: Style,
    success: Style,
    error: Style,
    warning: Style,
    info: Style,
    dimmed: Style,
    muted: Style,
    inline_code: Style,
    heading: Style,
    user_heading: Style,
    assistant_heading: Style,
    thinking_heading: Style,
    tool_heading: Style,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FastTheme {
    colors: [Color; 7],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MissionControlTheme {
    surfaces: SurfaceTheme,
    text: TextTheme,
    borders: BorderTheme,
    activity: ActivityTheme,
    transcript: TranscriptTheme,
    syntax: SyntaxTheme,
    diff: DiffTheme,
    styles: SemanticStyles,
    fast: FastTheme,
    revision: u64,
}

impl Default for MissionControlTheme {
    fn default() -> Self {
        Self::from_runtime_appearance(&RuntimeAppearance::default(), 0)
    }
}

impl MissionControlTheme {
    pub(crate) fn from_runtime_appearance(appearance: &RuntimeAppearance, revision: u64) -> Self {
        let roles = &appearance.theme.roles;
        let depth = appearance.policy.depth;
        let lower = |color: OpalineColor| lower_color(color, depth);
        let fallback_background = roles.surface_background;
        let fallback_code = roles.surface_code;
        let project_opaline_style = |style: &OpalineStyle, foreground, background, depth| {
            project_opaline_style(
                style,
                foreground,
                background,
                depth,
                appearance.reduced_motion,
            )
        };

        let styles = &roles.standard_styles;
        let styles = SemanticStyles {
            keyword: project_opaline_style(
                &styles.keyword,
                roles.syntax_keyword,
                fallback_code,
                depth,
            ),
            line_number: project_opaline_style(
                &styles.line_number,
                roles.syntax_gutter,
                fallback_code,
                depth,
            ),
            cursor_line: project_opaline_style(
                &styles.cursor_line,
                roles.text_prompt,
                fallback_background,
                depth,
            ),
            selected: project_opaline_style(
                &styles.selected,
                roles.text_primary,
                roles.surface_selection,
                depth,
            ),
            active_selected: project_opaline_style(
                &styles.active_selected,
                roles.text_primary,
                roles.surface_selection,
                depth,
            ),
            focused_border: project_opaline_style(
                &styles.focused_border,
                roles.border_active,
                fallback_background,
                depth,
            ),
            unfocused_border: project_opaline_style(
                &styles.unfocused_border,
                roles.border_default,
                fallback_background,
                depth,
            ),
            success: project_opaline_style(
                &styles.success,
                roles.status_success,
                fallback_background,
                depth,
            ),
            error: project_opaline_style(
                &styles.error,
                roles.status_failed,
                roles.surface_error,
                depth,
            ),
            warning: project_opaline_style(
                &styles.warning,
                roles.status_running,
                fallback_background,
                depth,
            ),
            info: project_opaline_style(
                &styles.info,
                roles.status_diagnostic,
                fallback_background,
                depth,
            ),
            dimmed: project_opaline_style(
                &styles.dimmed,
                roles.text_dim,
                fallback_background,
                depth,
            ),
            muted: project_opaline_style(
                &styles.muted,
                roles.text_muted,
                fallback_background,
                depth,
            ),
            inline_code: project_opaline_style(
                &styles.inline_code,
                roles.syntax_plain,
                fallback_code,
                depth,
            ),
            heading: project_opaline_style(
                &roles.heading_style,
                roles.transcript_heading,
                fallback_background,
                depth,
            ),
            user_heading: project_opaline_style(
                &roles.user_heading_style,
                roles.transcript_user,
                fallback_background,
                depth,
            ),
            assistant_heading: project_opaline_style(
                &roles.assistant_heading_style,
                roles.transcript_assistant,
                fallback_background,
                depth,
            ),
            thinking_heading: project_opaline_style(
                &roles.thinking_heading_style,
                roles.transcript_thinking,
                fallback_background,
                depth,
            ),
            tool_heading: project_opaline_style(
                &roles.tool_heading_style,
                roles.transcript_tool,
                fallback_background,
                depth,
            ),
        };

        let fast_colors = roles.gradients.fast.generate(7);
        let mut fast = [Color::Reset; 7];
        for (index, color) in fast_colors.into_iter().enumerate() {
            fast[index] = lower(color);
        }

        Self {
            surfaces: SurfaceTheme {
                background: lower(roles.surface_background),
                panel: lower(roles.surface_panel),
                panel_alt: lower(roles.surface_panel_alt),
                overlay: lower(roles.surface_overlay),
                code: lower(roles.surface_code),
                selection: lower(roles.surface_selection),
                success: lower(roles.surface_success),
                pending: lower(roles.surface_pending),
                error: lower(roles.surface_error),
            },
            text: TextTheme {
                primary: lower(roles.text_primary),
                muted: lower(roles.text_muted),
                dim: lower(roles.text_dim),
                accent: lower(roles.text_accent),
                title: lower(roles.text_title),
                prompt: lower(roles.text_prompt),
                status: lower(roles.text_status),
                help: lower(roles.text_help),
                metadata: lower(roles.text_metadata),
                command: lower(roles.text_command),
                command_active: lower(roles.text_command_active),
            },
            borders: BorderTheme {
                default: lower(roles.border_default),
                active: lower(roles.border_active),
                alternate: lower(roles.border_alternate),
                command: lower(roles.border_command),
                command_active: lower(roles.border_command_active),
                error: lower(roles.border_error),
            },
            activity: ActivityTheme {
                queued: lower(roles.status_queued),
                running: lower(roles.status_running),
                writing: lower(roles.status_writing),
                success: lower(roles.status_success),
                failed: lower(roles.status_failed),
                canceled: lower(roles.status_canceled),
                tool: lower(roles.status_tool),
                subagent: lower(roles.status_subagent),
                assistant: lower(roles.status_assistant),
                diagnostic: lower(roles.status_diagnostic),
            },
            transcript: TranscriptTheme {
                user: lower(roles.transcript_user),
                assistant: lower(roles.transcript_assistant),
                thinking: lower(roles.transcript_thinking),
                tool: lower(roles.transcript_tool),
                session: lower(roles.transcript_session),
                diagnostic: lower(roles.transcript_diagnostic),
                heading: lower(roles.transcript_heading),
                section: lower(roles.transcript_section),
                error_label: lower(roles.transcript_error_label),
                error_body: lower(roles.transcript_error_body),
            },
            syntax: SyntaxTheme {
                plain: lower(roles.syntax_plain),
                keyword: lower(roles.syntax_keyword),
                string: lower(roles.syntax_string),
                comment: lower(roles.syntax_comment),
                number: lower(roles.syntax_number),
                function: lower(roles.syntax_function),
                type_: lower(roles.syntax_type),
                operator: lower(roles.syntax_operator),
                punctuation: lower(roles.syntax_punctuation),
                code_fence: lower(roles.syntax_code_fence),
                language_label: lower(roles.syntax_language_label),
                gutter: lower(roles.syntax_gutter),
                fallback: lower(roles.syntax_fallback),
            },
            diff: DiffTheme {
                inserted: lower(roles.diff_inserted),
                removed: lower(roles.diff_removed),
                changed: lower(roles.diff_changed),
                context: lower(roles.diff_context),
                hunk_header: lower(roles.diff_hunk_header),
                file_header: lower(roles.diff_file_header),
                metadata: lower(roles.diff_metadata),
            },
            styles,
            fast: FastTheme { colors: fast },
            revision,
        }
    }

    pub(crate) fn revision(self) -> u64 {
        self.revision
    }

    pub(crate) fn presentation_eq(self, other: Self) -> bool {
        let mut left = self;
        let mut right = other;
        left.revision = 0;
        right.revision = 0;
        left == right
    }

    pub(crate) fn fast_mode_rainbow_len(self) -> usize {
        self.fast.colors.len()
    }

    pub(crate) fn fast_mode_rainbow_color(self, index: usize) -> Color {
        self.fast.colors[index % self.fast.colors.len()]
    }

    pub(crate) const fn surface_background(self) -> Color {
        self.surfaces.background
    }

    pub(crate) const fn surface_panel(self) -> Color {
        self.surfaces.panel
    }

    pub(crate) const fn surface_panel_alt(self) -> Color {
        self.surfaces.panel_alt
    }

    pub(crate) const fn surface_overlay(self) -> Color {
        self.surfaces.overlay
    }

    pub(crate) const fn surface_code(self) -> Color {
        self.surfaces.code
    }

    pub(crate) const fn surface_selection(self) -> Color {
        self.surfaces.selection
    }

    pub(crate) const fn surface_success(self) -> Color {
        self.surfaces.success
    }

    pub(crate) const fn surface_pending(self) -> Color {
        self.surfaces.pending
    }

    pub(crate) const fn surface_error(self) -> Color {
        self.surfaces.error
    }

    pub(crate) const fn text_primary(self) -> Color {
        self.text.primary
    }

    pub(crate) const fn text_muted(self) -> Color {
        self.text.muted
    }

    pub(crate) const fn text_dim(self) -> Color {
        self.text.dim
    }

    pub(crate) const fn text_accent(self) -> Color {
        self.text.accent
    }

    pub(crate) const fn text_title(self) -> Color {
        self.text.title
    }

    pub(crate) const fn text_status(self) -> Color {
        self.text.status
    }

    pub(crate) const fn text_command(self) -> Color {
        self.text.command
    }

    pub(crate) const fn text_command_active(self) -> Color {
        self.text.command_active
    }

    pub(crate) const fn border_active(self) -> Color {
        self.borders.active
    }

    pub(crate) const fn border_alternate(self) -> Color {
        self.borders.alternate
    }

    pub(crate) const fn border_command(self) -> Color {
        self.borders.command
    }

    pub(crate) const fn border_command_active(self) -> Color {
        self.borders.command_active
    }

    pub(crate) const fn activity_status_color(self, status: ActivityStatus) -> Color {
        match status {
            ActivityStatus::Queued => self.activity.queued,
            ActivityStatus::Running => self.activity.running,
            ActivityStatus::Writing => self.activity.writing,
            ActivityStatus::Success => self.activity.success,
            ActivityStatus::Failed => self.activity.failed,
            ActivityStatus::Canceled | ActivityStatus::Interrupted => self.activity.canceled,
        }
    }

    pub(crate) const fn transcript_user_color(self) -> Color {
        self.transcript.user
    }

    pub(crate) const fn transcript_tool_color(self) -> Color {
        self.transcript.tool
    }

    pub(crate) const fn transcript_session_color(self) -> Color {
        self.transcript.session
    }

    pub(crate) const fn transcript_error_label_color(self) -> Color {
        self.transcript.error_label
    }

    pub(crate) const fn transcript_error_body_color(self) -> Color {
        self.transcript.error_body
    }

    pub(crate) const fn syntax_string_color(self) -> Color {
        self.syntax.string
    }

    pub(crate) const fn syntax_comment_color(self) -> Color {
        self.syntax.comment
    }

    pub(crate) const fn syntax_number_color(self) -> Color {
        self.syntax.number
    }

    pub(crate) const fn syntax_function_color(self) -> Color {
        self.syntax.function
    }

    pub(crate) const fn syntax_type_color(self) -> Color {
        self.syntax.type_
    }

    pub(crate) const fn syntax_operator_color(self) -> Color {
        self.syntax.operator
    }

    pub(crate) const fn syntax_punctuation_color(self) -> Color {
        self.syntax.punctuation
    }

    pub(crate) const fn syntax_code_fence_color(self) -> Color {
        self.syntax.code_fence
    }

    pub(crate) const fn syntax_language_label_color(self) -> Color {
        self.syntax.language_label
    }

    pub(crate) const fn syntax_fallback_color(self) -> Color {
        self.syntax.fallback
    }

    pub(crate) const fn diff_inserted_color(self) -> Color {
        self.diff.inserted
    }

    pub(crate) const fn diff_removed_color(self) -> Color {
        self.diff.removed
    }

    pub(crate) const fn diff_changed_color(self) -> Color {
        self.diff.changed
    }

    pub(crate) const fn diff_context_color(self) -> Color {
        self.diff.context
    }

    pub(crate) const fn diff_hunk_header_color(self) -> Color {
        self.diff.hunk_header
    }

    pub(crate) const fn diff_file_header_color(self) -> Color {
        self.diff.file_header
    }

    pub(crate) const fn diff_metadata_color(self) -> Color {
        self.diff.metadata
    }

    pub(crate) fn app(self) -> Style {
        Style::new()
            .fg(self.text_primary())
            .bg(self.surface_background())
    }

    pub(crate) fn pane(self) -> Style {
        self.app()
    }

    pub(crate) fn panel_alt(self) -> Style {
        Style::new()
            .fg(self.text_primary())
            .bg(self.surface_panel_alt())
    }

    pub(crate) fn overlay_panel(self) -> Style {
        Style::new()
            .fg(self.text_primary())
            .bg(self.surface_overlay())
    }

    pub(crate) fn border(self, active: bool) -> Style {
        if active {
            self.styles.focused_border
        } else {
            self.styles.unfocused_border
        }
    }

    pub(crate) fn bash_border(self, active: bool) -> Style {
        Style::new()
            .fg(if active {
                self.border_command_active()
            } else {
                self.border_command()
            })
            .bg(self.surface_background())
    }

    pub(crate) fn bash_title(self, active: bool) -> Style {
        Style::new()
            .fg(if active {
                self.text_command_active()
            } else {
                self.text_command()
            })
            .bg(self.surface_background())
            .add_modifier(Modifier::BOLD)
    }

    pub(crate) fn border_alt(self) -> Style {
        Style::new()
            .fg(self.border_alternate())
            .bg(self.surface_panel_alt())
    }

    /// Focused labels keep the border style; unfocused labels use the pane's text and surface.
    pub(crate) fn border_label(self, focused: bool) -> Style {
        if focused {
            Style::default()
        } else {
            Style::new()
                .fg(self.text_primary())
                .bg(self.surface_background())
        }
    }

    pub(crate) fn title(self, active: bool) -> Style {
        Style::new()
            .fg(if active {
                self.text_title()
            } else {
                self.text_muted()
            })
            .bg(self.surface_background())
            .add_modifier(Modifier::BOLD)
    }

    pub(crate) fn title_alt(self) -> Style {
        Style::new()
            .fg(self.text_title())
            .bg(self.surface_overlay())
            .add_modifier(Modifier::BOLD)
    }

    pub(crate) fn muted(self, _active: bool) -> Style {
        self.styles.muted
    }

    pub(crate) fn dim(self, _active: bool) -> Style {
        self.styles.dimmed
    }

    pub(crate) fn prompt(self) -> Style {
        self.pane().fg(self.text.prompt)
    }

    pub(crate) fn cursor_line(self) -> Style {
        self.styles.cursor_line
    }

    pub(crate) fn help(self) -> Style {
        self.pane().fg(self.text.help)
    }

    pub(crate) fn metadata(self) -> Style {
        self.pane().fg(self.text.metadata)
    }

    pub(crate) fn error_border(self) -> Style {
        self.border(true).fg(self.borders.error)
    }

    pub(crate) fn transcript_user_heading(self) -> Style {
        self.styles.user_heading
    }

    pub(crate) fn transcript_assistant_heading(self) -> Style {
        self.styles.assistant_heading
    }

    pub(crate) fn transcript_thinking_heading(self) -> Style {
        self.styles.thinking_heading
    }

    pub(crate) fn transcript_tool_heading(self) -> Style {
        self.styles.tool_heading
    }

    pub(crate) fn transcript_assistant_body(self) -> Style {
        self.pane().fg(self.transcript.assistant)
    }

    pub(crate) fn transcript_thinking_body(self) -> Style {
        self.pane().fg(self.transcript.thinking)
    }

    pub(crate) fn transcript_diagnostic(self) -> Style {
        self.styles.info.fg(self.transcript.diagnostic)
    }

    pub(crate) fn activity_label(self, kind: &ActivityKind, selected: bool, active: bool) -> Style {
        if selected && active {
            return self.label(selected, active);
        }
        let color = match kind {
            ActivityKind::Tool | ActivityKind::Hook | ActivityKind::ProviderContextInjection => {
                self.activity.tool
            }
            ActivityKind::SubagentBatch | ActivityKind::SubagentTask => self.activity.subagent,
            ActivityKind::Assistant => self.activity.assistant,
            ActivityKind::Diagnostic => self.activity.diagnostic,
            ActivityKind::Compaction => self.text.status,
        };
        self.pane().fg(color)
    }

    pub(crate) fn activity_status(self, status: ActivityStatus) -> Style {
        match status {
            ActivityStatus::Success => self.styles.success,
            ActivityStatus::Failed => self.styles.error.add_modifier(Modifier::BOLD),
            ActivityStatus::Running => self.styles.warning.add_modifier(Modifier::BOLD),
            ActivityStatus::Writing => self
                .styles
                .warning
                .fg(self.activity.writing)
                .add_modifier(Modifier::BOLD),
            ActivityStatus::Queued => self.muted(false).fg(self.activity.queued),
            ActivityStatus::Canceled | ActivityStatus::Interrupted => {
                self.dim(false).fg(self.activity.canceled)
            }
        }
    }

    pub(crate) fn accent(self, _active: bool) -> Style {
        Style::new()
            .fg(self.text_accent())
            .bg(self.surface_background())
    }

    pub(crate) fn transcript_user_body(self) -> Style {
        Style::new()
            .fg(self.transcript_user_color())
            .bg(self.surface_panel())
    }

    pub(crate) fn transcript_tool_body(self) -> Style {
        Style::new()
            .fg(self.transcript_tool_color())
            .bg(self.surface_panel())
            .add_modifier(Modifier::DIM)
    }

    pub(crate) fn transcript_session_body(self) -> Style {
        Style::new()
            .fg(self.transcript_session_color())
            .bg(self.surface_panel())
            .add_modifier(Modifier::DIM)
    }

    pub(crate) fn transcript_error_label(self) -> Style {
        Style::new()
            .fg(self.transcript_error_label_color())
            .bg(self.surface_error())
            .add_modifier(Modifier::BOLD)
    }

    pub(crate) fn transcript_error_body(self) -> Style {
        Style::new()
            .fg(self.transcript_error_body_color())
            .bg(self.surface_error())
            .add_modifier(Modifier::DIM)
    }

    pub(crate) fn selection(self) -> Style {
        self.styles.selected
    }

    pub(crate) fn right_column_rail_background(self) -> Style {
        self.app()
    }

    pub(crate) fn right_column_rail_active_tab(self) -> Style {
        self.selection().add_modifier(Modifier::BOLD)
    }

    pub(crate) fn right_column_rail_inactive_tab(self) -> Style {
        self.dim(false)
    }

    pub(crate) fn right_column_rail_separator(self) -> Style {
        self.dim(false)
    }

    pub(crate) fn status(self, status: ActivityStatus, selected: bool, active: bool) -> Style {
        let style = self.activity_status(status);
        if selected && active {
            style.bg(self.surface_selection())
        } else {
            style
        }
    }

    pub(crate) fn label(self, selected: bool, active: bool) -> Style {
        if selected && active {
            self.styles.active_selected
        } else {
            self.pane()
        }
    }

    pub(crate) fn fast_mode_label(self, color_enabled: bool) -> Style {
        let mut style = Style::new()
            .fg(self.text_accent())
            .bg(self.surface_background())
            .add_modifier(Modifier::BOLD);
        if !color_enabled {
            style = style.add_modifier(Modifier::UNDERLINED);
        }
        style
    }

    pub(crate) fn heading_style(self) -> Style {
        self.styles.heading
    }

    pub(crate) fn display_role(self, role: DisplayRole) -> Style {
        match role {
            DisplayRole::Macro => self.display_role(DisplayRole::Function),
            DisplayRole::Attribute => self.display_role(DisplayRole::Number),
            DisplayRole::Lifetime => self.display_role(DisplayRole::Type),
            DisplayRole::Field => self.display_role(DisplayRole::String),
            DisplayRole::Strong => self
                .pane()
                .fg(self.transcript.section)
                .add_modifier(Modifier::BOLD),
            DisplayRole::Emphasis => self
                .pane()
                .fg(self.text_accent())
                .add_modifier(Modifier::ITALIC),
            DisplayRole::Link => self
                .pane()
                .fg(self.text_accent())
                .add_modifier(Modifier::UNDERLINED),
            DisplayRole::Plain => self.pane(),
            DisplayRole::Heading => self.heading_style(),
            DisplayRole::ListMarker => Style::new()
                .fg(self.text_accent())
                .bg(self.surface_background())
                .add_modifier(Modifier::BOLD),
            DisplayRole::BlockQuote => Style::new()
                .fg(self.text_muted())
                .bg(self.surface_background()),
            DisplayRole::InlineCode => self.styles.inline_code,
            DisplayRole::CodeFence => Style::new()
                .fg(self.syntax_code_fence_color())
                .bg(self.surface_code())
                .add_modifier(Modifier::DIM),
            DisplayRole::CodeLanguageLabel => Style::new()
                .fg(self.syntax_language_label_color())
                .bg(self.surface_code())
                .add_modifier(Modifier::DIM),
            DisplayRole::CodeBlockGutter => self.styles.line_number,
            DisplayRole::Keyword => self.styles.keyword,
            DisplayRole::String => Style::new()
                .fg(self.syntax_string_color())
                .bg(self.surface_code()),
            DisplayRole::Comment => Style::new()
                .fg(self.syntax_comment_color())
                .bg(self.surface_code())
                .add_modifier(Modifier::ITALIC),
            DisplayRole::Number => Style::new()
                .fg(self.syntax_number_color())
                .bg(self.surface_code()),
            DisplayRole::Function => Style::new()
                .fg(self.syntax_function_color())
                .bg(self.surface_code()),
            DisplayRole::Type => Style::new()
                .fg(self.syntax_type_color())
                .bg(self.surface_code()),
            DisplayRole::Operator => Style::new()
                .fg(self.syntax_operator_color())
                .bg(self.surface_code()),
            DisplayRole::Punctuation => Style::new()
                .fg(self.syntax_punctuation_color())
                .bg(self.surface_code()),
            DisplayRole::FallbackCode => Style::new()
                .fg(self.syntax_fallback_color())
                .bg(self.surface_code()),
            DisplayRole::DiffInserted => Style::new()
                .fg(self.diff_inserted_color())
                .bg(self.surface_success()),
            DisplayRole::DiffRemoved => Style::new()
                .fg(self.diff_removed_color())
                .bg(self.surface_error()),
            DisplayRole::DiffChanged => Style::new()
                .fg(self.diff_changed_color())
                .bg(self.surface_pending()),
            DisplayRole::DiffContext => Style::new()
                .fg(self.diff_context_color())
                .bg(self.surface_background()),
            DisplayRole::DiffHunkHeader => Style::new()
                .fg(self.diff_hunk_header_color())
                .bg(self.surface_background())
                .add_modifier(Modifier::BOLD),
            DisplayRole::DiffFileHeader => Style::new()
                .fg(self.diff_file_header_color())
                .bg(self.surface_background())
                .add_modifier(Modifier::BOLD),
            DisplayRole::DiffMetadata => Style::new()
                .fg(self.diff_metadata_color())
                .bg(self.surface_background()),
        }
    }
}

pub(crate) fn lower_color(color: OpalineColor, depth: ColorDepth) -> Color {
    match depth {
        ColorDepth::TrueColor => Color::Rgb(color.r, color.g, color.b),
        ColorDepth::Ansi256 => Color::Indexed(appearance::ansi256_index(color)),
        ColorDepth::Ansi16 => ansi16_color(appearance::ansi16_index(color)),
        ColorDepth::None => Color::Reset,
    }
}

fn ansi16_color(index: u8) -> Color {
    match index {
        0 => Color::Black,
        1 => Color::Red,
        2 => Color::Green,
        3 => Color::Yellow,
        4 => Color::Blue,
        5 => Color::Magenta,
        6 => Color::Cyan,
        7 => Color::Gray,
        8 => Color::DarkGray,
        9 => Color::LightRed,
        10 => Color::LightGreen,
        11 => Color::LightYellow,
        12 => Color::LightBlue,
        13 => Color::LightMagenta,
        14 => Color::LightCyan,
        _ => Color::White,
    }
}

fn project_opaline_style(
    style: &OpalineStyle,
    fallback_fg: OpalineColor,
    fallback_bg: OpalineColor,
    depth: ColorDepth,
    reduced_motion: bool,
) -> Style {
    let fg = style
        .fg
        .map(|color| lower_color(color, depth))
        .unwrap_or_else(|| lower_color(fallback_fg, depth));
    let bg = style
        .bg
        .map(|color| lower_color(color, depth))
        .unwrap_or_else(|| lower_color(fallback_bg, depth));
    let mut modifiers = Modifier::empty();
    if style.bold {
        modifiers |= Modifier::BOLD;
    }
    if style.dim {
        modifiers |= Modifier::DIM;
    }
    if style.italic {
        modifiers |= Modifier::ITALIC;
    }
    if style.underline {
        modifiers |= Modifier::UNDERLINED;
    }
    if style.slow_blink && !reduced_motion {
        modifiers |= Modifier::SLOW_BLINK;
    }
    if style.rapid_blink && !reduced_motion {
        modifiers |= Modifier::RAPID_BLINK;
    }
    if style.reversed {
        modifiers |= Modifier::REVERSED;
    }
    if style.hidden {
        modifiers |= Modifier::HIDDEN;
    }
    if style.crossed_out {
        modifiers |= Modifier::CROSSED_OUT;
    }
    Style::new().fg(fg).bg(bg).add_modifier(modifiers)
}
