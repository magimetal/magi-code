use crate::{
    context::{count_supported_provider_conversation_item_tokens, token_encoding_family_for_model},
    providers::{OPENAI_CODEX_PROVIDER, ProviderConversationItem},
    sessions::SessionEvent,
};
use cap_fs_ext::{DirEntryExt, DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir as CapDir, File as CapFile, Metadata as CapMetadata, OpenOptions as CapOpenOptions},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    ffi::OsStr,
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

const PROTOTYPE_LABEL: &str = "offline_compression_measurement_v0";
const SCOPE_LABEL: &str = "active_primary_and_subagents";
const MEASUREMENT_UNIT: &str = "unique_stored_tool_results";
pub(crate) const DEFAULT_MAX_FILES: usize = 100;
pub(crate) const MAX_SESSION_FILES: usize = 10_000;
pub(crate) const MIN_MAX_BYTES: u64 = 1024 * 1024;
pub(crate) const DEFAULT_MAX_BYTES: u64 = 128 * 1024 * 1024;
pub(crate) const MAX_MAX_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_CANDIDATE_BYTES: usize = 1024 * 1024;
const MAX_SESSION_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_JSONL_LINE_BYTES: usize = 1024 * 1024;
const MAX_JSONL_LINES: usize = 100_000;
const MAX_TEMPLATE_LINE_BYTES: usize = 4 * 1024;
const MIN_TEMPLATE_LITERAL_BYTES: usize = 4;
const MAX_MODEL_BYTES: usize = 128;
const NON_TEXT_MODALITY_SEGMENTS: &[&str] = &[
    "embedding",
    "embeddings",
    "audio",
    "realtime",
    "transcribe",
    "transcription",
    "tts",
    "image",
    "images",
];

const JSON_GUARANTEE: &str = "lexical_json_value_preserving";
const EXACT_ROUND_TRIP_GUARANTEE: &str = "exact_round_trip";
const LINE_RLE_INSTRUCTION: &str =
    "Concatenate items in order; emit raw once; repeat text count times.";
const TEMPLATE_INSTRUCTION: &str =
    "Concatenate items in order; emit raw once; emit prefix, each value, and suffix.";

const WARNING_ACTIVE_ONLY: &str =
    "scope is limited to active primary sessions and direct subagent sessions";
const WARNING_SAMPLING: &str = "sampling limits excluded eligible active session files";
const WARNING_FEW_RESULTS: &str = "fewer than 100 measured tool results";
const WARNING_FEW_FILES: &str = "fewer than 10 session files considered";
const WARNING_INPUT_SKIPPED: &str = "some session input was malformed or skipped";
const WARNING_ROOT_MISSING: &str = "session root was not present";
const WARNING_INPUT_LIMIT: &str = "some session input reached a measurement limit";
const WARNING_UNSAFE_STORAGE: &str = "session storage layout was unsafe or unreadable";
const WARNING_JSON_LOW: &str = "JSON minification had low applicability";
const WARNING_JSON_NO_WINS: &str = "JSON minification had no strict wins";
const WARNING_RLE_LOW: &str = "line RLE had low applicability";
const WARNING_RLE_NO_WINS: &str = "line RLE had no strict wins";
const WARNING_TEMPLATE_LOW: &str = "template folding had low applicability";
const WARNING_TEMPLATE_NO_WINS: &str = "template folding had no strict wins";

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
struct FileReport {
    considered: u64,
    scanned: u64,
    sampled_out: u64,
    skipped: u64,
    unreadable: u64,
    unstable: u64,
    limit_hit: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
struct JsonlReport {
    lines: u64,
    valid_events: u64,
    malformed: u64,
    oversized: u64,
    limit_hit: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
struct ToolResultReport {
    found: u64,
    measured: u64,
    legacy: u64,
    empty: u64,
    invalid: u64,
    skipped_limit: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
struct TokenReport {
    bytes: u64,
    tokens: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
struct CodecReport {
    guarantee: &'static str,
    attempted: u64,
    applicable_validation_passed: u64,
    baseline_tokens_when_applicable: u64,
    strict_improvements: u64,
    saved_tokens_when_strict_improvement: u64,
    savings_percent: f64,
    selected: u64,
    candidate_tokens_when_applicable: u64,
    saved_tokens_when_selected: u64,
}

impl CodecReport {
    fn new(guarantee: &'static str) -> Self {
        Self {
            guarantee,
            attempted: 0,
            applicable_validation_passed: 0,
            baseline_tokens_when_applicable: 0,
            strict_improvements: 0,
            saved_tokens_when_strict_improvement: 0,
            savings_percent: 0.0,
            selected: 0,
            candidate_tokens_when_applicable: 0,
            saved_tokens_when_selected: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
struct PortfolioReport {
    selected_tokens: u64,
    saved_tokens: u64,
    savings_percent: f64,
    outputs_transformed: u64,
}

impl Default for PortfolioReport {
    fn default() -> Self {
        Self {
            selected_tokens: 0,
            saved_tokens: 0,
            savings_percent: 0.0,
            outputs_transformed: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
struct CodecReports {
    json_minification: CodecReport,
    line_rle: CodecReport,
    template_folding: CodecReport,
}

impl Default for CodecReports {
    fn default() -> Self {
        Self {
            json_minification: CodecReport::new(JSON_GUARANTEE),
            line_rle: CodecReport::new(EXACT_ROUND_TRIP_GUARANTEE),
            template_folding: CodecReport::new(EXACT_ROUND_TRIP_GUARANTEE),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
struct SamplingReport {
    max_files: u64,
    max_bytes: u64,
    discovered_files: u64,
    selected_files: u64,
    sampled_out_files: u64,
    discovered_bytes: u64,
    planned_bytes: u64,
    scanned_bytes: u64,
    sampled_out_bytes: u64,
    unscanned_selected_bytes: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
struct MeasurementReport {
    schema_version: u32,
    prototype: &'static str,
    model: String,
    encoding_family: &'static str,
    scope: &'static str,
    exploratory: bool,
    measurement_unit: &'static str,
    request_weighted: bool,
    replay_compaction_applied: bool,
    sampling: SamplingReport,
    files: FileReport,
    jsonl: JsonlReport,
    tool_results: ToolResultReport,
    baseline: TokenReport,
    codecs: CodecReports,
    portfolio: PortfolioReport,
    warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileSignature {
    len: u64,
    modified: SystemTime,
    #[cfg(any(unix, windows))]
    dev: u64,
    #[cfg(any(unix, windows))]
    ino: u64,
    #[cfg(any(unix, windows))]
    nlink: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DiscoverySignature {
    len: u64,
    modified: SystemTime,
    #[cfg(any(unix, windows))]
    dev: u64,
    #[cfg(any(unix, windows))]
    ino: u64,
    #[cfg(any(unix, windows))]
    nlink: u64,
}

#[derive(Debug)]
struct FileTarget {
    path: PathBuf,
    file: CapFile,
    discovery_signature: DiscoverySignature,
    opened_signature: FileSignature,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct MeasurementLimits {
    pub(crate) max_files: usize,
    pub(crate) max_bytes: u64,
}

impl MeasurementLimits {
    pub(crate) const fn new(max_files: usize, max_bytes: u64) -> Self {
        Self {
            max_files,
            max_bytes,
        }
    }

    pub(crate) const fn is_valid_file_count(value: usize) -> bool {
        value > 0 && value <= MAX_SESSION_FILES
    }

    pub(crate) const fn is_valid_byte_limit(value: u64) -> bool {
        value >= MIN_MAX_BYTES && value <= MAX_MAX_BYTES
    }
}

impl Default for MeasurementLimits {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_FILES, DEFAULT_MAX_BYTES)
    }
}

#[derive(Debug, Default)]
struct Discovery {
    targets: Vec<FileTarget>,
    files: FileReport,
    sampling: SamplingReport,
    root_missing: bool,
    unsafe_storage: bool,
}

#[derive(Debug, Default)]
struct FileAggregate {
    jsonl: JsonlReport,
    tool_results: ToolResultReport,
    baseline: TokenReport,
    codecs: CodecReports,
    portfolio: PortfolioReport,
    limit_hit: bool,
}

#[derive(Debug)]
enum FileScanResult {
    Scanned {
        aggregate: Box<FileAggregate>,
        bytes: u64,
    },
    Unreadable {
        bytes: u64,
    },
    Unstable {
        bytes: u64,
    },
}
#[derive(Debug)]
struct ExtractedToolResult {
    call_id: String,
    content: String,
    legacy: bool,
}

#[derive(Debug)]
struct CandidateBuild {
    output: Option<String>,
    limit_hit: bool,
}

#[derive(Debug)]
struct CandidateEvaluation {
    validation_passed: bool,
    tokens: Option<u64>,
    limit_hit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineEndingClass {
    Lf,
    CrLf,
    NoNewline,
}

impl LineEndingClass {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "lf",
            Self::CrLf => "crlf",
            Self::NoNewline => "none",
        }
    }

    fn from_str(value: &str) -> Option<Self> {
        match value {
            "lf" => Some(Self::Lf),
            "crlf" => Some(Self::CrLf),
            "none" => Some(Self::NoNewline),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LineRleEnvelope {
    marker: String,
    instruction: String,
    items: Vec<LineRleItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum LineRleItem {
    #[serde(rename = "raw")]
    Raw { text: String },
    #[serde(rename = "repeat")]
    Repeat { text: String, count: u32 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TemplateEnvelope {
    marker: String,
    instruction: String,
    items: Vec<TemplateItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum TemplateItem {
    #[serde(rename = "raw")]
    Raw { text: String },
    #[serde(rename = "template")]
    Template {
        prefix: String,
        suffix: String,
        ending: String,
        values: Vec<String>,
    },
}

#[derive(Debug, Clone)]
struct TemplatePattern {
    prefix: String,
    suffix: String,
    ending: LineEndingClass,
}

/// Runs the read-only measurement command and writes one aggregate JSON document.
pub(crate) fn run<W: Write>(
    root: &Path,
    model: &str,
    limits: MeasurementLimits,
    writer: &mut W,
) -> anyhow::Result<()> {
    let report = measure_sessions_with_limits(root, model, limits)?;
    serde_json::to_writer(&mut *writer, &report)
        .map_err(|_| anyhow::anyhow!("could not write compression measurement report"))?;
    writer
        .write_all(b"\n")
        .map_err(|_| anyhow::anyhow!("could not write compression measurement report"))?;
    Ok(())
}

pub(crate) fn is_valid_measurement_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= MAX_MODEL_BYTES
        && !model
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
        && is_supported_measurement_text_model(model)
        && token_encoding_family_for_model(model).is_some()
}

fn is_supported_measurement_text_model(model: &str) -> bool {
    let model = model.to_ascii_lowercase();
    !contains_non_text_modality(&model)
        && (matches_model_family(&model, "gpt-5", true)
            || matches_model_family(&model, "gpt-4.1", false)
            || matches_model_family(&model, "gpt-4o", false)
            || matches_model_family(&model, "gpt-4.5", false)
            || matches_model_family(&model, "o1", false)
            || matches_model_family(&model, "o3", false)
            || matches_model_family(&model, "o4", false)
            || is_codex_measurement_model(&model)
            || matches_model_family(&model, "gpt-4", false)
            || matches_model_family(&model, "gpt-3.5-turbo", false))
}

fn matches_model_family(model: &str, family: &str, allow_dot_suffix: bool) -> bool {
    let Some(suffix) = model.strip_prefix(family) else {
        return false;
    };
    if suffix.is_empty() {
        return true;
    }

    let suffix = if suffix.starts_with('-') || (allow_dot_suffix && suffix.starts_with('.')) {
        &suffix[1..]
    } else {
        return false;
    };
    is_valid_model_identifier(suffix)
}

fn is_codex_measurement_model(model: &str) -> bool {
    model
        .strip_prefix("codex-")
        .is_some_and(is_valid_model_identifier)
}

fn is_valid_model_identifier(identifier: &str) -> bool {
    !identifier.is_empty()
        && identifier.split(['-', '.', '_']).all(|segment| {
            !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

fn contains_non_text_modality(model: &str) -> bool {
    model
        .split(['-', '.', '_'])
        .any(|segment| NON_TEXT_MODALITY_SEGMENTS.contains(&segment))
}

#[cfg(test)]
fn measure_sessions(root: &Path, model: &str) -> anyhow::Result<MeasurementReport> {
    // macOS commonly exposes the temporary directory through `/var`, a system
    // symlink. Use its stable spelling for ordinary fixtures; the explicit
    // ancestor-symlink test below intentionally bypasses this helper.
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    measure_sessions_with_limits(&root, model, MeasurementLimits::default())
}

fn measure_sessions_with_limits(
    root: &Path,
    model: &str,
    limits: MeasurementLimits,
) -> anyhow::Result<MeasurementReport> {
    if !is_valid_measurement_model(model) {
        anyhow::bail!("unsupported model for offline compression measurement");
    }
    if !MeasurementLimits::is_valid_file_count(limits.max_files)
        || !MeasurementLimits::is_valid_byte_limit(limits.max_bytes)
    {
        anyhow::bail!("invalid offline compression measurement limits");
    }
    let family = token_encoding_family_for_model(model)
        .ok_or_else(|| anyhow::anyhow!("unsupported model for offline compression measurement"))?;

    let discovery = discover_files(root, limits);
    let root_missing = discovery.root_missing;
    let unsafe_storage = discovery.unsafe_storage;
    let mut report = MeasurementReport {
        schema_version: 1,
        prototype: PROTOTYPE_LABEL,
        model: model.to_string(),
        encoding_family: family.as_str(),
        scope: SCOPE_LABEL,
        exploratory: true,
        measurement_unit: MEASUREMENT_UNIT,
        request_weighted: false,
        replay_compaction_applied: false,
        sampling: discovery.sampling,
        files: discovery.files,
        jsonl: JsonlReport::default(),
        tool_results: ToolResultReport::default(),
        baseline: TokenReport::default(),
        codecs: CodecReports::default(),
        portfolio: PortfolioReport::default(),
        warnings: Vec::new(),
    };

    for target in discovery.targets {
        match scan_file(&target, model) {
            FileScanResult::Scanned { aggregate, bytes } => {
                report.files.scanned = report.files.scanned.saturating_add(1);
                report.sampling.scanned_bytes = report.sampling.scanned_bytes.saturating_add(bytes);
                merge_file_aggregate(&mut report, *aggregate);
            }
            FileScanResult::Unreadable { bytes } => {
                report.files.unreadable = report.files.unreadable.saturating_add(1);
                report.sampling.unscanned_selected_bytes = report
                    .sampling
                    .unscanned_selected_bytes
                    .saturating_add(bytes);
            }
            FileScanResult::Unstable { bytes } => {
                report.files.unstable = report.files.unstable.saturating_add(1);
                report.sampling.unscanned_selected_bytes = report
                    .sampling
                    .unscanned_selected_bytes
                    .saturating_add(bytes);
            }
        }
    }
    debug_assert_eq!(
        report.sampling.unscanned_selected_bytes,
        report
            .sampling
            .planned_bytes
            .saturating_sub(report.sampling.scanned_bytes)
    );
    finalize_codec_reports(&mut report.codecs);
    if root_missing {
        report.warnings.push(WARNING_ROOT_MISSING.to_string());
    }
    if unsafe_storage {
        report.warnings.push(WARNING_UNSAFE_STORAGE.to_string());
    }
    if report.sampling.sampled_out_files > 0 {
        report.warnings.push(WARNING_SAMPLING.to_string());
    }
    if report.tool_results.measured < 100 {
        report.warnings.push(WARNING_FEW_RESULTS.to_string());
    }
    if report.files.considered < 10 {
        report.warnings.push(WARNING_FEW_FILES.to_string());
    }
    if report.files.limit_hit > 0 || report.jsonl.limit_hit > 0 {
        report.warnings.push(WARNING_INPUT_LIMIT.to_string());
    }
    if report.jsonl.malformed > 0
        || report.jsonl.oversized > 0
        || report.files.skipped > 0
        || report.files.unreadable > 0
        || report.files.unstable > 0
        || report.tool_results.invalid > 0
        || report.tool_results.skipped_limit > 0
    {
        report.warnings.push(WARNING_INPUT_SKIPPED.to_string());
    }
    append_codec_warnings(&mut report.warnings, &report.codecs);
    report.warnings.push(WARNING_ACTIVE_ONLY.to_string());
    report.portfolio.savings_percent =
        savings_percent(report.portfolio.saved_tokens, report.baseline.tokens);
    Ok(report)
}

fn finalize_codec_reports(codecs: &mut CodecReports) {
    for codec in [
        &mut codecs.json_minification,
        &mut codecs.line_rle,
        &mut codecs.template_folding,
    ] {
        codec.savings_percent = savings_percent(
            codec.saved_tokens_when_strict_improvement,
            codec.baseline_tokens_when_applicable,
        );
    }
}

fn append_codec_warnings(warnings: &mut Vec<String>, codecs: &CodecReports) {
    append_one_codec_warnings(
        warnings,
        &codecs.json_minification,
        WARNING_JSON_LOW,
        WARNING_JSON_NO_WINS,
    );
    append_one_codec_warnings(
        warnings,
        &codecs.line_rle,
        WARNING_RLE_LOW,
        WARNING_RLE_NO_WINS,
    );
    append_one_codec_warnings(
        warnings,
        &codecs.template_folding,
        WARNING_TEMPLATE_LOW,
        WARNING_TEMPLATE_NO_WINS,
    );
}

fn append_one_codec_warnings(
    warnings: &mut Vec<String>,
    codec: &CodecReport,
    low_message: &str,
    no_wins_message: &str,
) {
    if codec.attempted == 0
        || codec.applicable_validation_passed.saturating_mul(2) < codec.attempted
    {
        warnings.push(low_message.to_string());
    }
    if codec.strict_improvements == 0 {
        warnings.push(no_wins_message.to_string());
    }
}

fn savings_percent(saved: u64, baseline: u64) -> f64 {
    if baseline == 0 {
        return 0.0;
    }
    // Round half up to two decimal places using integer arithmetic so the JSON
    // report is finite and deterministic across platforms.
    let saved = u128::from(saved.min(baseline));
    let baseline = u128::from(baseline);
    let hundredths = saved
        .saturating_mul(10_000)
        .saturating_add(baseline / 2)
        .checked_div(baseline)
        .unwrap_or(0)
        .min(10_000);
    hundredths as f64 / 100.0
}

fn merge_file_aggregate(report: &mut MeasurementReport, file: FileAggregate) {
    if file.limit_hit {
        report.files.limit_hit = report.files.limit_hit.saturating_add(1);
    }
    merge_jsonl(&mut report.jsonl, &file.jsonl);
    merge_tool_results(&mut report.tool_results, &file.tool_results);
    report.baseline.bytes = report.baseline.bytes.saturating_add(file.baseline.bytes);
    report.baseline.tokens = report.baseline.tokens.saturating_add(file.baseline.tokens);
    merge_codec(
        &mut report.codecs.json_minification,
        &file.codecs.json_minification,
    );
    merge_codec(&mut report.codecs.line_rle, &file.codecs.line_rle);
    merge_codec(
        &mut report.codecs.template_folding,
        &file.codecs.template_folding,
    );
    report.portfolio.selected_tokens = report
        .portfolio
        .selected_tokens
        .saturating_add(file.portfolio.selected_tokens);
    report.portfolio.saved_tokens = report
        .portfolio
        .saved_tokens
        .saturating_add(file.portfolio.saved_tokens);
    report.portfolio.outputs_transformed = report
        .portfolio
        .outputs_transformed
        .saturating_add(file.portfolio.outputs_transformed);
}

fn merge_jsonl(target: &mut JsonlReport, source: &JsonlReport) {
    target.lines = target.lines.saturating_add(source.lines);
    target.valid_events = target.valid_events.saturating_add(source.valid_events);
    target.malformed = target.malformed.saturating_add(source.malformed);
    target.oversized = target.oversized.saturating_add(source.oversized);
    target.limit_hit = target.limit_hit.saturating_add(source.limit_hit);
}

fn merge_tool_results(target: &mut ToolResultReport, source: &ToolResultReport) {
    target.found = target.found.saturating_add(source.found);
    target.measured = target.measured.saturating_add(source.measured);
    target.legacy = target.legacy.saturating_add(source.legacy);
    target.empty = target.empty.saturating_add(source.empty);
    target.invalid = target.invalid.saturating_add(source.invalid);
    target.skipped_limit = target.skipped_limit.saturating_add(source.skipped_limit);
}

fn merge_codec(target: &mut CodecReport, source: &CodecReport) {
    target.attempted = target.attempted.saturating_add(source.attempted);
    target.applicable_validation_passed = target
        .applicable_validation_passed
        .saturating_add(source.applicable_validation_passed);
    target.baseline_tokens_when_applicable = target
        .baseline_tokens_when_applicable
        .saturating_add(source.baseline_tokens_when_applicable);
    target.strict_improvements = target
        .strict_improvements
        .saturating_add(source.strict_improvements);
    target.saved_tokens_when_strict_improvement = target
        .saved_tokens_when_strict_improvement
        .saturating_add(source.saved_tokens_when_strict_improvement);
    target.selected = target.selected.saturating_add(source.selected);
    target.candidate_tokens_when_applicable = target
        .candidate_tokens_when_applicable
        .saturating_add(source.candidate_tokens_when_applicable);
    target.saved_tokens_when_selected = target
        .saved_tokens_when_selected
        .saturating_add(source.saved_tokens_when_selected);
}

fn discover_files(root: &Path, limits: MeasurementLimits) -> Discovery {
    let mut discovery = Discovery {
        sampling: SamplingReport {
            max_files: u64_from_usize(limits.max_files),
            max_bytes: limits.max_bytes,
            ..SamplingReport::default()
        },
        ..Discovery::default()
    };

    let root_directory = match open_root_directory(root) {
        Ok(directory) => directory,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            discovery.root_missing = true;
            return discovery;
        }
        Err(_) => {
            discovery.unsafe_storage = true;
            return discovery;
        }
    };

    let mut selector = CandidateSelector::new(limits);
    collect_directory_entries(
        &root_directory,
        Path::new("primary"),
        false,
        &mut selector,
        &mut discovery,
    );

    match root_directory.open_dir_nofollow("subagents") {
        Ok(subagents) => match subagents.dir_metadata() {
            Ok(metadata) if !metadata_is_unsafe(&metadata) && metadata.is_dir() => {
                collect_directory_entries(
                    &subagents,
                    Path::new("subagents"),
                    true,
                    &mut selector,
                    &mut discovery,
                );
            }
            Ok(_) | Err(_) => {
                discovery.files.skipped = discovery.files.skipped.saturating_add(1);
                discovery.files.unreadable = discovery.files.unreadable.saturating_add(1);
                discovery.unsafe_storage = true;
            }
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => {
            discovery.files.skipped = discovery.files.skipped.saturating_add(1);
            discovery.files.unreadable = discovery.files.unreadable.saturating_add(1);
            discovery.unsafe_storage = true;
        }
    }

    let (targets, sampling) = selector.finish();
    discovery.files.considered = sampling.discovered_files;
    discovery.files.sampled_out = sampling.sampled_out_files;
    discovery.sampling = sampling;
    discovery.targets = targets;
    discovery
}

#[derive(Debug)]
struct CandidateSelector {
    max_files: usize,
    max_bytes: u64,
    targets: Vec<FileTarget>,
    discovered_files: u64,
    discovered_bytes: u64,
}

impl CandidateSelector {
    fn new(limits: MeasurementLimits) -> Self {
        Self {
            max_files: limits.max_files,
            max_bytes: limits.max_bytes,
            targets: Vec::with_capacity(limits.max_files),
            discovered_files: 0,
            discovered_bytes: 0,
        }
    }

    fn consider(&mut self, target: FileTarget) {
        let size = target.opened_signature.len;
        self.discovered_files = self.discovered_files.saturating_add(1);
        self.discovered_bytes = self.discovered_bytes.saturating_add(size);
        // A file larger than the total byte budget can never be selected. Do
        // not let it consume one of the bounded recent-file slots.
        if size > self.max_bytes {
            return;
        }
        if self.targets.len() < self.max_files {
            self.targets.push(target);
            return;
        }
        let Some(worst_index) = self
            .targets
            .iter()
            .enumerate()
            .max_by(|(_, left), (_, right)| compare_targets(left, right))
            .map(|(index, _)| index)
        else {
            return;
        };
        if compare_targets(&target, &self.targets[worst_index]).is_lt() {
            self.targets[worst_index] = target;
        }
    }

    fn finish(mut self) -> (Vec<FileTarget>, SamplingReport) {
        self.targets.sort_by(compare_targets);
        let mut selected = Vec::with_capacity(self.targets.len());
        let mut planned_bytes = 0u64;
        for target in self.targets {
            let size = target.opened_signature.len;
            let remaining = self.max_bytes.saturating_sub(planned_bytes);
            if size <= remaining {
                planned_bytes = planned_bytes.saturating_add(size);
                selected.push(target);
            }
        }
        let selected_files = u64_from_usize(selected.len());
        let sampled_out_files = self.discovered_files.saturating_sub(selected_files);
        let sampled_out_bytes = self.discovered_bytes.saturating_sub(planned_bytes);
        (
            selected,
            SamplingReport {
                max_files: u64_from_usize(self.max_files),
                max_bytes: self.max_bytes,
                discovered_files: self.discovered_files,
                selected_files,
                sampled_out_files,
                discovered_bytes: self.discovered_bytes,
                planned_bytes,
                scanned_bytes: 0,
                sampled_out_bytes,
                unscanned_selected_bytes: 0,
            },
        )
    }
}

fn compare_targets(left: &FileTarget, right: &FileTarget) -> std::cmp::Ordering {
    right
        .opened_signature
        .modified
        .cmp(&left.opened_signature.modified)
        .then_with(|| left.path.cmp(&right.path))
}

fn collect_directory_entries(
    directory: &CapDir,
    scope: &Path,
    is_subagents: bool,
    selector: &mut CandidateSelector,
    discovery: &mut Discovery,
) {
    let iterator = match directory.entries() {
        Ok(iterator) => iterator,
        Err(_) => {
            discovery.files.unreadable = discovery.files.unreadable.saturating_add(1);
            discovery.unsafe_storage = true;
            if is_subagents {
                discovery.files.skipped = discovery.files.skipped.saturating_add(1);
            }
            return;
        }
    };
    for entry in iterator {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                discovery.files.unreadable = discovery.files.unreadable.saturating_add(1);
                discovery.unsafe_storage = true;
                continue;
            }
        };
        let name = entry.file_name();
        if !is_subagents && name == OsStr::new("subagents") {
            continue;
        }
        if !is_active_jsonl_name(&name) {
            // Sidecars, archives, temporary files, and normal metadata are
            // outside the active-session candidate set, not skipped inputs.
            continue;
        }

        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => {
                discovery.files.skipped = discovery.files.skipped.saturating_add(1);
                discovery.files.unreadable = discovery.files.unreadable.saturating_add(1);
                discovery.unsafe_storage = true;
                continue;
            }
        };
        if file_type.is_symlink() || !file_type.is_file() {
            discovery.files.skipped = discovery.files.skipped.saturating_add(1);
            discovery.unsafe_storage = true;
            continue;
        }
        let metadata = match entry.full_metadata() {
            Ok(metadata) => metadata,
            Err(_) => {
                discovery.files.skipped = discovery.files.skipped.saturating_add(1);
                discovery.files.unreadable = discovery.files.unreadable.saturating_add(1);
                discovery.unsafe_storage = true;
                continue;
            }
        };
        let discovery_signature = match discovery_signature_from_metadata(&metadata) {
            Ok(Some(signature)) => signature,
            Ok(None) => {
                discovery.files.skipped = discovery.files.skipped.saturating_add(1);
                discovery.unsafe_storage = true;
                continue;
            }
            Err(_) => {
                discovery.files.skipped = discovery.files.skipped.saturating_add(1);
                discovery.files.unreadable = discovery.files.unreadable.saturating_add(1);
                discovery.unsafe_storage = true;
                continue;
            }
        };

        // The handle is opened relative to the already-held directory
        // capability. The selector uses this handle's signature, never the
        // pathname metadata, as the file's size or identity.
        let file = match open_child_read_only(directory, &name) {
            Ok(file) => file,
            Err(_) => {
                discovery.files.skipped = discovery.files.skipped.saturating_add(1);
                discovery.files.unreadable = discovery.files.unreadable.saturating_add(1);
                discovery.unsafe_storage = true;
                continue;
            }
        };
        let opened_signature = match file_signature_from_handle(&file) {
            Ok(Some(signature)) => signature,
            Ok(None) => {
                discovery.files.skipped = discovery.files.skipped.saturating_add(1);
                discovery.unsafe_storage = true;
                continue;
            }
            Err(_) => {
                discovery.files.skipped = discovery.files.skipped.saturating_add(1);
                discovery.files.unreadable = discovery.files.unreadable.saturating_add(1);
                discovery.unsafe_storage = true;
                continue;
            }
        };
        if !discovery_signature_matches_opened(discovery_signature, opened_signature) {
            discovery.files.skipped = discovery.files.skipped.saturating_add(1);
            discovery.unsafe_storage = true;
            continue;
        }
        if opened_signature.len > MAX_SESSION_FILE_BYTES {
            // The per-file cap is a discovery rejection, not a selected file
            // that was later skipped. It must not enter sampling accounting.
            discovery.files.skipped = discovery.files.skipped.saturating_add(1);
            discovery.files.limit_hit = discovery.files.limit_hit.saturating_add(1);
            continue;
        }

        selector.consider(FileTarget {
            path: scope.join(Path::new(&name)),
            file,
            discovery_signature,
            opened_signature,
        });
    }
}

fn is_active_jsonl_name(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    let Some(id) = name.strip_suffix(".jsonl") else {
        return false;
    };
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

#[cfg(any(unix, windows))]
fn open_root_directory(root: &Path) -> io::Result<CapDir> {
    use std::path::Component;

    let mut components = root.components();
    #[cfg(unix)]
    let mut directory = {
        if !matches!(components.next(), Some(Component::RootDir)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "session root must be an absolute directory path",
            ));
        }
        CapDir::open_ambient_dir(Path::new("/"), ambient_authority())?
    };
    #[cfg(windows)]
    let mut directory = {
        let Some(Component::Prefix(prefix)) = components.next() else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "session root must be an absolute directory path",
            ));
        };
        if !matches!(components.next(), Some(Component::RootDir)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "session root must be an absolute directory path",
            ));
        }
        let mut anchor = PathBuf::from(prefix.as_os_str());
        anchor.push(Path::new("\\"));
        CapDir::open_ambient_dir(anchor, ambient_authority())?
    };

    validate_directory_handle(&directory)?;
    let mut component_count = 0usize;
    for component in components {
        let Component::Normal(name) = component else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "session root contains an unsafe path component",
            ));
        };
        directory = open_directory_child_nofollow(&directory, name)?;
        component_count = component_count.saturating_add(1);
    }
    if component_count == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "session root must have a final directory name",
        ));
    }
    Ok(directory)
}

#[cfg(any(unix, windows))]
fn open_directory_child_nofollow(parent: &CapDir, name: &OsStr) -> io::Result<CapDir> {
    let directory = parent.open_dir_nofollow(Path::new(name))?;
    validate_directory_handle(&directory)?;
    Ok(directory)
}

#[cfg(any(unix, windows))]
fn validate_directory_handle(directory: &CapDir) -> io::Result<()> {
    let metadata = directory.dir_metadata()?;
    if metadata_is_unsafe(&metadata) || !metadata.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "session root is not a safe directory",
        ));
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn open_root_directory(_root: &Path) -> io::Result<CapDir> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "offline measurement requires no-follow directory capabilities on this platform",
    ))
}

fn open_child_read_only(directory: &CapDir, name: &OsStr) -> io::Result<CapFile> {
    let mut options = CapOpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    directory.open_with(Path::new(name), &options)
}

fn scan_file(target: &FileTarget, model: &str) -> FileScanResult {
    let expected_bytes = target.opened_signature.len;
    let before = match file_signature_from_handle(&target.file) {
        Ok(Some(signature)) => signature,
        Ok(None) => {
            return FileScanResult::Unstable {
                bytes: expected_bytes,
            };
        }
        Err(_) => {
            return FileScanResult::Unreadable {
                bytes: expected_bytes,
            };
        }
    };

    // Do not scan a handle whose identity, size, or timestamp changed after
    // discovery. In particular, a growth is rejected before any new bytes can
    // enter the aggregate budget.
    if !discovery_signature_matches_opened(target.discovery_signature, before)
        || !signature_is_unchanged(target.opened_signature, Some(before))
        || before.len > MAX_SESSION_FILE_BYTES
    {
        return FileScanResult::Unstable {
            bytes: expected_bytes,
        };
    }

    let mut aggregate = FileAggregate::default();
    if scan_file_lines(&target.file, before.len, model, &mut aggregate).is_err() {
        return FileScanResult::Unreadable {
            bytes: expected_bytes,
        };
    }

    let after = match file_signature_from_handle(&target.file) {
        Ok(Some(signature)) => signature,
        Ok(None) => {
            return FileScanResult::Unstable {
                bytes: expected_bytes,
            };
        }
        Err(_) => {
            return FileScanResult::Unreadable {
                bytes: expected_bytes,
            };
        }
    };
    if !discovery_signature_matches_opened(target.discovery_signature, after)
        || !signature_is_unchanged(before, Some(after))
    {
        return FileScanResult::Unstable {
            bytes: expected_bytes,
        };
    }
    FileScanResult::Scanned {
        aggregate: Box::new(aggregate),
        bytes: before.len,
    }
}

fn signature_is_unchanged(before: FileSignature, after: Option<FileSignature>) -> bool {
    after == Some(before)
}

#[derive(Debug)]
struct BoundedLine {
    bytes: Vec<u8>,
    oversized: bool,
}

fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
) -> io::Result<Option<BoundedLine>> {
    let mut bytes = Vec::with_capacity(max_bytes.min(8192));
    let mut length = 0usize;
    let mut saw_bytes = false;
    let mut oversized = false;

    loop {
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            if !saw_bytes {
                return Ok(None);
            }
            return Ok(Some(BoundedLine { bytes, oversized }));
        }

        let newline = buffer.iter().position(|byte| *byte == b'\n');
        let consumed = newline.map_or(buffer.len(), |index| index.saturating_add(1));
        let content_len = newline.unwrap_or(buffer.len());
        if !oversized {
            let Some(next_length) = length.checked_add(content_len) else {
                oversized = true;
                bytes.clear();
                length = max_bytes.saturating_add(1);
                reader.consume(consumed);
                saw_bytes = true;
                if newline.is_some() {
                    return Ok(Some(BoundedLine { bytes, oversized }));
                }
                continue;
            };
            if next_length > max_bytes {
                oversized = true;
                bytes.clear();
                length = max_bytes.saturating_add(1);
            } else {
                bytes.extend_from_slice(&buffer[..consumed]);
                length = next_length;
            }
        }
        reader.consume(consumed);
        saw_bytes = true;
        if newline.is_some() {
            return Ok(Some(BoundedLine { bytes, oversized }));
        }
    }
}

fn file_signature_from_handle(file: &CapFile) -> io::Result<Option<FileSignature>> {
    let metadata = file.metadata()?;
    if metadata_is_unsafe(&metadata)
        || !metadata.file_type().is_file()
        || has_unexpected_hard_links(&metadata)
    {
        return Ok(None);
    }
    #[cfg(any(unix, windows))]
    {
        use cap_fs_ext::MetadataExt;
        Ok(Some(FileSignature {
            len: metadata.len(),
            modified: metadata.modified()?.into_std(),
            dev: metadata.dev(),
            ino: metadata.ino(),
            nlink: metadata.nlink(),
        }))
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "offline measurement requires stable file identity on this platform",
        ))
    }
}

fn metadata_is_unsafe(metadata: &CapMetadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use cap_fs_ext::OsMetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn has_unexpected_hard_links(metadata: &CapMetadata) -> bool {
    #[cfg(any(unix, windows))]
    {
        use cap_fs_ext::MetadataExt;
        metadata.nlink() != 1
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = metadata;
        true
    }
}

fn discovery_signature_from_metadata(
    metadata: &CapMetadata,
) -> io::Result<Option<DiscoverySignature>> {
    if metadata_is_unsafe(metadata) || !metadata.is_file() {
        return Ok(None);
    }
    let modified = metadata.modified()?.into_std();
    #[cfg(any(unix, windows))]
    {
        use cap_fs_ext::MetadataExt;
        let nlink = metadata.nlink();
        if nlink != 1 {
            return Ok(None);
        }
        Ok(Some(DiscoverySignature {
            len: metadata.len(),
            modified,
            dev: metadata.dev(),
            ino: metadata.ino(),
            nlink,
        }))
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "offline measurement requires stable file identity on this platform",
        ))
    }
}

fn discovery_signature_matches_opened(
    discovery: DiscoverySignature,
    opened: FileSignature,
) -> bool {
    if discovery.len != opened.len || discovery.modified != opened.modified {
        return false;
    }
    #[cfg(any(unix, windows))]
    {
        discovery.dev == opened.dev
            && discovery.ino == opened.ino
            && discovery.nlink == opened.nlink
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

fn scan_file_lines(
    file: &CapFile,
    snapshot_len: u64,
    model: &str,
    aggregate: &mut FileAggregate,
) -> io::Result<()> {
    let bounded_file = file
        .try_clone()?
        .take(snapshot_len.min(MAX_SESSION_FILE_BYTES));
    let mut reader = BufReader::new(bounded_file);
    for _ in 0..MAX_JSONL_LINES {
        let Some(line) = read_bounded_line(&mut reader, MAX_JSONL_LINE_BYTES)? else {
            return Ok(());
        };
        aggregate.jsonl.lines = aggregate.jsonl.lines.saturating_add(1);
        if line.oversized {
            aggregate.jsonl.oversized = aggregate.jsonl.oversized.saturating_add(1);
            aggregate.limit_hit = true;
            continue;
        }
        process_jsonl_line(&line.bytes, model, aggregate);
    }
    if !reader.fill_buf()?.is_empty() {
        aggregate.jsonl.limit_hit = aggregate.jsonl.limit_hit.saturating_add(1);
        aggregate.limit_hit = true;
    }
    Ok(())
}

fn process_jsonl_line(line: &[u8], model: &str, aggregate: &mut FileAggregate) {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let event = match parse_session_event(line) {
        Some(event) => event,
        None => {
            aggregate.jsonl.malformed = aggregate.jsonl.malformed.saturating_add(1);
            return;
        }
    };
    aggregate.jsonl.valid_events = aggregate.jsonl.valid_events.saturating_add(1);
    if event.event_type != "tool_result" {
        return;
    }
    aggregate.tool_results.found = aggregate.tool_results.found.saturating_add(1);
    let Some(extracted) = extract_tool_result(&event) else {
        aggregate.tool_results.invalid = aggregate.tool_results.invalid.saturating_add(1);
        return;
    };
    if extracted.legacy {
        aggregate.tool_results.legacy = aggregate.tool_results.legacy.saturating_add(1);
    }
    if extracted.content.is_empty() {
        aggregate.tool_results.empty = aggregate.tool_results.empty.saturating_add(1);
    }
    measure_tool_result(extracted, model, aggregate);
}

/// Parses each JSONL line with the canonical persisted session-event type.
/// Serde accepts additive top-level fields, rejects duplicate fields, and
/// preserves the same required-field behavior as session replay.
fn parse_session_event(line: &[u8]) -> Option<SessionEvent> {
    serde_json::from_slice::<SessionEvent>(line).ok()
}

fn extract_tool_result(event: &SessionEvent) -> Option<ExtractedToolResult> {
    if event.event_type != "tool_result" {
        return None;
    }
    let payload = event.payload.as_object()?;
    let result = payload.get("result")?.as_object()?;
    let call_id = result
        .get("call_id")
        .or_else(|| payload.get("call_id"))
        .and_then(Value::as_str)?;
    if call_id.is_empty() {
        return None;
    }
    let tool_name = result
        .get("tool_name")
        .or_else(|| payload.get("tool_name"))
        .and_then(Value::as_str)?;
    if tool_name.is_empty() {
        return None;
    }
    let _success = result.get("success").and_then(Value::as_bool)?;
    let (content, legacy) = match (result.get("content"), result.get("output")) {
        (Some(content), None) => (content.as_str()?.to_string(), false),
        (None, Some(output)) => (output.as_str()?.to_string(), true),
        _ => return None,
    };
    Some(ExtractedToolResult {
        call_id: call_id.to_string(),
        content,
        legacy,
    })
}

fn measure_tool_result(extracted: ExtractedToolResult, model: &str, aggregate: &mut FileAggregate) {
    if extracted.content.len() > MAX_CANDIDATE_BYTES {
        aggregate.tool_results.skipped_limit =
            aggregate.tool_results.skipped_limit.saturating_add(1);
        aggregate.limit_hit = true;
        return;
    }
    let baseline_item = codex_responses_tool_result_item(&extracted.call_id, &extracted.content);
    let Some(baseline_tokens) = count_item_tokens(model, &baseline_item) else {
        // The model was validated before discovery. If a future tokenizer
        // lookup still fails, fail closed without misreporting a result-cap
        // skip.
        return;
    };
    aggregate.tool_results.measured = aggregate.tool_results.measured.saturating_add(1);
    aggregate.baseline.bytes = aggregate
        .baseline
        .bytes
        .saturating_add(u64_from_usize(extracted.content.len()));
    aggregate.baseline.tokens = aggregate.baseline.tokens.saturating_add(baseline_tokens);

    let json = evaluate_candidate(
        build_json_minification(&extracted.content),
        &baseline_item,
        model,
    );
    let rle = evaluate_candidate(build_line_rle(&extracted.content), &baseline_item, model);
    let template = evaluate_candidate(
        build_template_folding(&extracted.content),
        &baseline_item,
        model,
    );
    aggregate.limit_hit |= json.limit_hit || rle.limit_hit || template.limit_hit;
    record_codec_evaluation(
        &mut aggregate.codecs.json_minification,
        &json,
        baseline_tokens,
    );
    record_codec_evaluation(&mut aggregate.codecs.line_rle, &rle, baseline_tokens);
    record_codec_evaluation(
        &mut aggregate.codecs.template_folding,
        &template,
        baseline_tokens,
    );

    let candidates = [json.tokens, rle.tokens, template.tokens];
    let selected = select_unique_best(&candidates, baseline_tokens);
    let selected_tokens = selected
        .and_then(|index| candidates[index])
        .unwrap_or(baseline_tokens);
    aggregate.portfolio.selected_tokens = aggregate
        .portfolio
        .selected_tokens
        .saturating_add(selected_tokens);
    let saved = baseline_tokens.saturating_sub(selected_tokens);
    aggregate.portfolio.saved_tokens = aggregate.portfolio.saved_tokens.saturating_add(saved);
    if let Some(index) = selected {
        aggregate.portfolio.outputs_transformed =
            aggregate.portfolio.outputs_transformed.saturating_add(1);
        let codec = match index {
            0 => &mut aggregate.codecs.json_minification,
            1 => &mut aggregate.codecs.line_rle,
            _ => &mut aggregate.codecs.template_folding,
        };
        codec.selected = codec.selected.saturating_add(1);
        codec.saved_tokens_when_selected = codec.saved_tokens_when_selected.saturating_add(saved);
    }
}

/// Counts the Codex Responses-style local BPE projection: type, call_id,
/// output, and the standard item framing. It is not a provider billing count.
fn codex_responses_tool_result_item(call_id: &str, output: &str) -> ProviderConversationItem {
    ProviderConversationItem::ResponseItem(serde_json::json!({
        "type": "function_call_output",
        "call_id": call_id,
        "output": output,
    }))
}

fn count_item_tokens(model: &str, item: &ProviderConversationItem) -> Option<u64> {
    count_supported_provider_conversation_item_tokens(OPENAI_CODEX_PROVIDER, model, item)
        .map(u64_from_usize)
}
fn evaluate_candidate(
    candidate: CandidateBuild,
    baseline_item: &ProviderConversationItem,
    model: &str,
) -> CandidateEvaluation {
    let Some(output) = candidate.output else {
        return CandidateEvaluation {
            validation_passed: false,
            tokens: None,
            limit_hit: candidate.limit_hit,
        };
    };
    let candidate_item = item_with_output(baseline_item, &output);
    let tokens = count_item_tokens(model, &candidate_item);
    CandidateEvaluation {
        validation_passed: tokens.is_some(),
        tokens,
        limit_hit: candidate.limit_hit,
    }
}

fn item_with_output(item: &ProviderConversationItem, output: &str) -> ProviderConversationItem {
    let ProviderConversationItem::ResponseItem(value) = item else {
        return item.clone();
    };
    let mut value = value.clone();
    let Some(object) = value.as_object_mut() else {
        return item.clone();
    };
    object.insert("output".to_string(), Value::String(output.to_string()));
    ProviderConversationItem::ResponseItem(value)
}

fn record_codec_evaluation(
    codec: &mut CodecReport,
    evaluation: &CandidateEvaluation,
    baseline_tokens: u64,
) {
    codec.attempted = codec.attempted.saturating_add(1);
    if !evaluation.validation_passed {
        return;
    }
    codec.applicable_validation_passed = codec.applicable_validation_passed.saturating_add(1);
    codec.baseline_tokens_when_applicable = codec
        .baseline_tokens_when_applicable
        .saturating_add(baseline_tokens);
    let Some(tokens) = evaluation.tokens else {
        return;
    };
    codec.candidate_tokens_when_applicable = codec
        .candidate_tokens_when_applicable
        .saturating_add(tokens);
    if tokens < baseline_tokens {
        codec.strict_improvements = codec.strict_improvements.saturating_add(1);
        codec.saved_tokens_when_strict_improvement = codec
            .saved_tokens_when_strict_improvement
            .saturating_add(baseline_tokens.saturating_sub(tokens));
    }
}

fn select_unique_best(candidate_tokens: &[Option<u64>], baseline: u64) -> Option<usize> {
    let mut best: Option<(usize, u64)> = None;
    let mut tied = false;
    for (index, candidate) in candidate_tokens.iter().enumerate() {
        let Some(tokens) = candidate else {
            continue;
        };
        if *tokens >= baseline {
            continue;
        }
        match best {
            None => {
                best = Some((index, *tokens));
                tied = false;
            }
            Some((_, best_tokens)) if *tokens < best_tokens => {
                best = Some((index, *tokens));
                tied = false;
            }
            Some((_, best_tokens)) if *tokens == best_tokens => {
                tied = true;
            }
            Some(_) => {}
        }
    }
    if tied {
        None
    } else {
        best.map(|(index, _)| index)
    }
}

fn build_json_minification(input: &str) -> CandidateBuild {
    if input.len() > MAX_CANDIDATE_BYTES {
        return CandidateBuild {
            output: None,
            limit_hit: true,
        };
    }
    let Some(()) = validate_complete_json(input) else {
        return CandidateBuild {
            output: None,
            limit_hit: false,
        };
    };
    let mut output = Vec::with_capacity(input.len());
    let mut in_string = false;
    let mut escaped = false;
    for byte in input.bytes() {
        if in_string {
            output.push(byte);
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        if byte == b'"' {
            in_string = true;
            output.push(byte);
        } else if !matches!(byte, b' ' | b'\t' | b'\n' | b'\r') {
            output.push(byte);
        }
    }
    let Ok(output) = String::from_utf8(output) else {
        return CandidateBuild {
            output: None,
            limit_hit: false,
        };
    };
    if validate_complete_json(&output).is_none() {
        return CandidateBuild {
            output: None,
            limit_hit: false,
        };
    }
    CandidateBuild {
        output: Some(output),
        limit_hit: false,
    }
}

fn validate_complete_json(input: &str) -> Option<()> {
    use serde::Deserialize;
    use serde::de::IgnoredAny;
    let mut deserializer = serde_json::Deserializer::from_str(input);
    IgnoredAny::deserialize(&mut deserializer).ok()?;
    deserializer.end().ok()?;
    Some(())
}

fn build_line_rle(input: &str) -> CandidateBuild {
    if input.len() > MAX_CANDIDATE_BYTES {
        return CandidateBuild {
            output: None,
            limit_hit: true,
        };
    }
    let chunks = split_lf_chunks(input);
    if chunks.len() > MAX_JSONL_LINES {
        return CandidateBuild {
            output: None,
            limit_hit: true,
        };
    }
    let mut items = Vec::new();
    let mut raw = String::new();
    let mut index = 0;
    let mut has_run = false;
    while index < chunks.len() {
        let mut end = index.saturating_add(1);
        while end < chunks.len() && chunks[end] == chunks[index] {
            end = end.saturating_add(1);
        }
        let run_length = end.saturating_sub(index);
        if run_length >= 2 {
            flush_rle_raw(&mut items, &mut raw);
            let Some(count) = u32::try_from(run_length).ok() else {
                return CandidateBuild {
                    output: None,
                    limit_hit: true,
                };
            };
            items.push(LineRleItem::Repeat {
                text: chunks[index].to_string(),
                count,
            });
            has_run = true;
        } else {
            raw.push_str(chunks[index]);
        }
        index = end;
    }
    flush_rle_raw(&mut items, &mut raw);
    if !has_run {
        return CandidateBuild {
            output: None,
            limit_hit: false,
        };
    }
    let envelope = LineRleEnvelope {
        marker: "magi-line-rle-v0".to_string(),
        instruction: LINE_RLE_INSTRUCTION.to_string(),
        items,
    };
    let Ok(encoded) = serde_json::to_string(&envelope) else {
        return CandidateBuild {
            output: None,
            limit_hit: true,
        };
    };
    if encoded.len() > MAX_CANDIDATE_BYTES || decode_line_rle(&encoded).as_deref() != Some(input) {
        return CandidateBuild {
            output: None,
            limit_hit: encoded.len() > MAX_CANDIDATE_BYTES,
        };
    }
    CandidateBuild {
        output: Some(encoded),
        limit_hit: false,
    }
}

fn flush_rle_raw(items: &mut Vec<LineRleItem>, raw: &mut String) {
    if raw.is_empty() {
        return;
    }
    items.push(LineRleItem::Raw {
        text: std::mem::take(raw),
    });
}

fn split_lf_chunks(input: &str) -> Vec<&str> {
    let mut chunks = Vec::new();
    let mut start = 0;
    for (index, byte) in input.bytes().enumerate() {
        if byte == b'\n' {
            chunks.push(&input[start..index.saturating_add(1)]);
            start = index.saturating_add(1);
        }
    }
    if start < input.len() {
        chunks.push(&input[start..]);
    }
    chunks
}

fn decode_line_rle(encoded: &str) -> Option<String> {
    if encoded.len() > MAX_CANDIDATE_BYTES {
        return None;
    }
    let value = serde_json::from_str::<Value>(encoded).ok()?;
    validate_exact_object_keys(value.as_object()?, &["marker", "instruction", "items"])?;
    let items = value.get("items")?.as_array()?;
    if items.is_empty()
        || items
            .iter()
            .any(|item| validate_line_rle_item(item).is_none())
    {
        return None;
    }
    let envelope = serde_json::from_value::<LineRleEnvelope>(value).ok()?;
    if envelope.marker != "magi-line-rle-v0" || envelope.instruction != LINE_RLE_INSTRUCTION {
        return None;
    }
    let canonical = serde_json::to_string(&envelope).ok()?;
    if canonical != encoded {
        return None;
    }
    let mut output = String::new();
    let mut line_count = 0usize;
    let mut previous_was_raw = false;
    for item in envelope.items {
        match item {
            LineRleItem::Raw { text } => {
                if text.is_empty() || previous_was_raw {
                    return None;
                }
                line_count = line_count.checked_add(split_lf_chunks(&text).len())?;
                if line_count > MAX_JSONL_LINES {
                    return None;
                }
                push_bounded(&mut output, &text, MAX_CANDIDATE_BYTES)?;
                previous_was_raw = true;
            }
            LineRleItem::Repeat { text, count } => {
                if text.is_empty()
                    || !text.ends_with('\n')
                    || split_lf_chunks(&text).len() != 1
                    || count < 2
                {
                    return None;
                }
                let repeat_count = usize::try_from(count).ok()?;
                line_count = line_count.checked_add(repeat_count)?;
                if line_count > MAX_JSONL_LINES {
                    return None;
                }
                for _ in 0..repeat_count {
                    push_bounded(&mut output, &text, MAX_CANDIDATE_BYTES)?;
                }
                previous_was_raw = false;
            }
        }
    }
    Some(output)
}

fn build_template_folding(input: &str) -> CandidateBuild {
    if input.len() > MAX_CANDIDATE_BYTES {
        return CandidateBuild {
            output: None,
            limit_hit: true,
        };
    }
    let chunks = split_lf_chunks(input);
    if chunks.len() > MAX_JSONL_LINES
        || chunks
            .iter()
            .any(|chunk| chunk.len() > MAX_TEMPLATE_LINE_BYTES)
    {
        return CandidateBuild {
            output: None,
            limit_hit: true,
        };
    }
    let mut items = Vec::new();
    let mut raw = String::new();
    let mut index = 0;
    let mut has_template = false;
    while index < chunks.len() {
        if index.saturating_add(1) < chunks.len()
            && let Some((pattern, first, second)) =
                derive_template_pattern(chunks[index], chunks[index.saturating_add(1)])
        {
            let mut values = vec![first, second];
            let mut end = index.saturating_add(2);
            while end < chunks.len() {
                let Some(value) = template_value(&pattern, chunks[end]) else {
                    break;
                };
                values.push(value);
                end = end.saturating_add(1);
            }
            if values.len() >= 2 {
                flush_template_raw(&mut items, &mut raw);
                items.push(TemplateItem::Template {
                    prefix: pattern.prefix,
                    suffix: pattern.suffix,
                    ending: pattern.ending.as_str().to_string(),
                    values,
                });
                has_template = true;
                index = end;
                continue;
            }
        }
        raw.push_str(chunks[index]);
        index = index.saturating_add(1);
    }
    flush_template_raw(&mut items, &mut raw);
    if !has_template {
        return CandidateBuild {
            output: None,
            limit_hit: false,
        };
    }
    let envelope = TemplateEnvelope {
        marker: "magi-line-template-v0".to_string(),
        instruction: TEMPLATE_INSTRUCTION.to_string(),
        items,
    };
    let Ok(encoded) = serde_json::to_string(&envelope) else {
        return CandidateBuild {
            output: None,
            limit_hit: true,
        };
    };
    if encoded.len() > MAX_CANDIDATE_BYTES || decode_template(&encoded).as_deref() != Some(input) {
        return CandidateBuild {
            output: None,
            limit_hit: encoded.len() > MAX_CANDIDATE_BYTES,
        };
    }
    CandidateBuild {
        output: Some(encoded),
        limit_hit: false,
    }
}

fn flush_template_raw(items: &mut Vec<TemplateItem>, raw: &mut String) {
    if raw.is_empty() {
        return;
    }
    items.push(TemplateItem::Raw {
        text: std::mem::take(raw),
    });
}

fn derive_template_pattern(first: &str, second: &str) -> Option<(TemplatePattern, String, String)> {
    if first == second
        || first.len() > MAX_TEMPLATE_LINE_BYTES
        || second.len() > MAX_TEMPLATE_LINE_BYTES
        || ending_class(first) != ending_class(second)
    {
        return None;
    }
    let ending = ending_class(first);
    let min_len = first.len().min(second.len());
    let mut prefix = first
        .bytes()
        .zip(second.bytes())
        .take_while(|(left, right)| left == right)
        .count();
    while prefix > 0 && (!first.is_char_boundary(prefix) || !second.is_char_boundary(prefix)) {
        prefix = prefix.saturating_sub(1);
    }
    let mut suffix = 0usize;
    while suffix < min_len
        && first.as_bytes()[first.len().saturating_sub(1).saturating_sub(suffix)]
            == second.as_bytes()[second.len().saturating_sub(1).saturating_sub(suffix)]
    {
        suffix = suffix.saturating_add(1);
    }
    let max_suffix = min_len.saturating_sub(prefix);
    suffix = suffix.min(max_suffix);
    while suffix > 0
        && (!first.is_char_boundary(first.len().saturating_sub(suffix))
            || !second.is_char_boundary(second.len().saturating_sub(suffix)))
    {
        suffix = suffix.saturating_sub(1);
    }
    let first_end = first.len().saturating_sub(suffix);
    let second_end = second.len().saturating_sub(suffix);
    if prefix > first_end || prefix > second_end {
        return None;
    }
    let first_value = &first[prefix..first_end];
    let second_value = &second[prefix..second_end];
    if first_value == second_value
        || prefix.saturating_add(suffix) < MIN_TEMPLATE_LITERAL_BYTES
        || prefix.saturating_add(suffix).saturating_mul(2) < first.len().max(second.len())
    {
        return None;
    }
    Some((
        TemplatePattern {
            prefix: first[..prefix].to_string(),
            suffix: first[first_end..].to_string(),
            ending,
        },
        first_value.to_string(),
        second_value.to_string(),
    ))
}

fn template_value(pattern: &TemplatePattern, line: &str) -> Option<String> {
    if line.len() > MAX_TEMPLATE_LINE_BYTES
        || ending_class(line) != pattern.ending
        || !line.starts_with(&pattern.prefix)
        || !line.ends_with(&pattern.suffix)
    {
        return None;
    }
    let start = pattern.prefix.len();
    let end = line.len().checked_sub(pattern.suffix.len())?;
    if start > end || !line.is_char_boundary(start) || !line.is_char_boundary(end) {
        return None;
    }
    Some(line[start..end].to_string())
}

fn ending_class(line: &str) -> LineEndingClass {
    if line.ends_with("\r\n") {
        LineEndingClass::CrLf
    } else if line.ends_with('\n') {
        LineEndingClass::Lf
    } else {
        LineEndingClass::NoNewline
    }
}

fn is_single_line_chunk(line: &str, ending: LineEndingClass) -> bool {
    match ending {
        LineEndingClass::Lf | LineEndingClass::CrLf => {
            line.ends_with('\n') && split_lf_chunks(line).len() == 1
        }
        LineEndingClass::NoNewline => !line.contains('\n'),
    }
}

fn decode_template(encoded: &str) -> Option<String> {
    if encoded.len() > MAX_CANDIDATE_BYTES {
        return None;
    }
    let value = serde_json::from_str::<Value>(encoded).ok()?;
    validate_exact_object_keys(value.as_object()?, &["marker", "instruction", "items"])?;
    let items = value.get("items")?.as_array()?;
    if items.is_empty()
        || items
            .iter()
            .any(|item| validate_template_item(item).is_none())
    {
        return None;
    }
    let envelope = serde_json::from_value::<TemplateEnvelope>(value).ok()?;
    if envelope.marker != "magi-line-template-v0" || envelope.instruction != TEMPLATE_INSTRUCTION {
        return None;
    }
    let canonical = serde_json::to_string(&envelope).ok()?;
    if canonical != encoded {
        return None;
    }
    let mut output = String::new();
    let mut line_count = 0usize;
    let mut previous_was_raw = false;
    for item in envelope.items {
        match item {
            TemplateItem::Raw { text } => {
                if text.is_empty() || previous_was_raw {
                    return None;
                }
                line_count = line_count.checked_add(split_lf_chunks(&text).len())?;
                if line_count > MAX_JSONL_LINES {
                    return None;
                }
                push_bounded(&mut output, &text, MAX_CANDIDATE_BYTES)?;
                previous_was_raw = true;
            }
            TemplateItem::Template {
                prefix,
                suffix,
                ending,
                values,
            } => {
                let ending = LineEndingClass::from_str(&ending)?;
                if values.len() < 2
                    || prefix.len().saturating_add(suffix.len()) < MIN_TEMPLATE_LITERAL_BYTES
                {
                    return None;
                }
                if !values.windows(2).any(|pair| pair[0] != pair[1]) {
                    return None;
                }
                for value in values {
                    let line = format!("{prefix}{value}{suffix}");
                    if line.len() > MAX_TEMPLATE_LINE_BYTES
                        || ending_class(&line) != ending
                        || !is_single_line_chunk(&line, ending)
                        || !line.starts_with(&prefix)
                        || !line.ends_with(&suffix)
                    {
                        return None;
                    }
                    line_count = line_count.checked_add(1)?;
                    if line_count > MAX_JSONL_LINES {
                        return None;
                    }
                    push_bounded(&mut output, &line, MAX_CANDIDATE_BYTES)?;
                }
                previous_was_raw = false;
            }
        }
    }
    Some(output)
}

fn validate_line_rle_item(value: &Value) -> Option<()> {
    let object = value.as_object()?;
    match object.get("kind")?.as_str()? {
        "raw" => validate_exact_object_keys(object, &["kind", "text"]),
        "repeat" => validate_exact_object_keys(object, &["kind", "text", "count"]),
        _ => None,
    }
}

fn validate_template_item(value: &Value) -> Option<()> {
    let object = value.as_object()?;
    match object.get("kind")?.as_str()? {
        "raw" => validate_exact_object_keys(object, &["kind", "text"]),
        "template" => {
            validate_exact_object_keys(object, &["kind", "prefix", "suffix", "ending", "values"])
        }
        _ => None,
    }
}

fn validate_exact_object_keys(
    object: &serde_json::Map<String, Value>,
    keys: &[&str],
) -> Option<()> {
    if object.len() != keys.len() || keys.iter().any(|key| !object.contains_key(*key)) {
        return None;
    }
    Some(())
}

fn push_bounded(output: &mut String, value: &str, max_bytes: usize) -> Option<()> {
    let next_len = output.len().checked_add(value.len())?;
    if next_len > max_bytes {
        return None;
    }
    output.push_str(value);
    Some(())
}

fn u64_from_usize(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;
    use std::{
        fs::{self, OpenOptions},
        io::{BufReader, Cursor, Read},
        time::Duration,
    };
    use tempfile::TempDir;

    fn event_with_content(content: &str) -> String {
        serde_json::to_string(&json!({
            "event_type": "tool_result",
            "timestamp": "2025-01-01T00:00:00Z",
            "session_id": "private-session-id",
            "cwd": "/private/session-cwd",
            "payload": {
                "call_id": "private-call-id",
                "result": {
                    "tool_name": "private-tool-name",
                    "success": true,
                    "content": content
                }
            }
        }))
        .unwrap()
    }

    fn event_with_legacy_output(output: &str) -> String {
        serde_json::to_string(&json!({
            "event_type": "tool_result",
            "timestamp": "2025-01-01T00:00:00Z",
            "session_id": "private-session-id",
            "cwd": "/private/session-cwd",
            "payload": {
                "call_id": "private-call-id",
                "result": {
                    "tool_name": "private-tool-name",
                    "success": true,
                    "output": output
                }
            }
        }))
        .unwrap()
    }

    fn event_with_payload(payload: Value) -> String {
        serde_json::to_string(&json!({
            "event_type": "tool_result",
            "timestamp": "2025-01-01T00:00:00Z",
            "session_id": "private-session-id",
            "cwd": "/private/session-cwd",
            "payload": payload
        }))
        .unwrap()
    }

    fn write_session(root: &Path, name: &str, lines: &[String]) {
        fs::create_dir_all(root).unwrap();
        fs::write(root.join(name), format!("{}\n", lines.join("\n"))).unwrap();
    }

    fn generated_text() -> impl Strategy<Value = String> {
        prop::collection::vec(
            prop::sample::select(vec!["", "a", "é", "中", "🙂", ":", "\\", "\""]),
            0..16,
        )
        .prop_map(|parts| parts.join(""))
    }

    fn measure_one(content: &str) -> MeasurementReport {
        let temp = TempDir::new().unwrap();
        let sessions = temp.path().join("sessions");
        write_session(&sessions, "one.jsonl", &[event_with_content(content)]);
        measure_sessions(&sessions, "gpt-4o").unwrap()
    }

    #[test]
    fn bounded_line_reader_does_not_retain_oversized_lines() {
        let mut reader = BufReader::with_capacity(2, Cursor::new(b"abc\ndefg"));

        let first = read_bounded_line(&mut reader, 3).unwrap().unwrap();
        assert_eq!(first.bytes, b"abc\n");
        assert!(!first.oversized);

        let second = read_bounded_line(&mut reader, 3).unwrap().unwrap();
        assert!(second.bytes.is_empty());
        assert!(second.oversized);
        assert!(read_bounded_line(&mut reader, 3).unwrap().is_none());
    }

    #[test]
    fn event_parser_uses_canonical_session_event_deserialization() {
        let valid = serde_json::from_str::<Value>(&event_with_content("ok")).unwrap();
        assert!(parse_session_event(serde_json::to_string(&valid).unwrap().as_bytes()).is_some());

        let mut missing_timestamp = valid.clone();
        missing_timestamp
            .as_object_mut()
            .unwrap()
            .remove("timestamp");
        assert!(
            parse_session_event(
                serde_json::to_string(&missing_timestamp)
                    .unwrap()
                    .as_bytes()
            )
            .is_none()
        );

        let mut unknown = valid;
        unknown
            .as_object_mut()
            .unwrap()
            .insert("private_extra".to_string(), json!(true));
        assert!(parse_session_event(serde_json::to_string(&unknown).unwrap().as_bytes()).is_some());

        let duplicate = br#"{"event_type":"tool_result","event_type":"tool_result","timestamp":"2025-01-01T00:00:00Z","session_id":"private-session-id","cwd":"/private/session-cwd","payload":{}}"#;
        assert!(parse_session_event(duplicate).is_none());
    }

    #[test]
    fn invalid_tool_results_are_counted_without_falling_back_to_ambiguous_fields() {
        let temp = TempDir::new().unwrap();
        let sessions = temp.path().join("sessions");
        let mut malformed =
            serde_json::from_str::<Value>(&event_with_content("malformed")).unwrap();
        malformed.as_object_mut().unwrap().remove("cwd");
        let lines = vec![
            event_with_payload(json!({"call_id":"missing-result"})),
            event_with_payload(json!({
                "call_id":"missing-success",
                "result":{"tool_name":"read","content":"bad"}
            })),
            event_with_payload(json!({
                "call_id":"ambiguous",
                "result":{"tool_name":"read","success":true,"content":"new","output":"old"}
            })),
            event_with_payload(json!({
                "call_id":"valid-failure",
                "result":{"tool_name":"read","success":false,"content":"kept"}
            })),
            serde_json::to_string(&malformed).unwrap(),
        ];
        write_session(&sessions, "one.jsonl", &lines);

        let report = measure_sessions(&sessions, "gpt-4o").unwrap();

        assert_eq!(report.jsonl.lines, 5);
        assert_eq!(report.jsonl.valid_events, 4);
        assert_eq!(report.jsonl.malformed, 1);
        assert_eq!(report.tool_results.found, 4);
        assert_eq!(report.tool_results.invalid, 3);
        assert_eq!(report.tool_results.measured, 1);
    }

    fn synthetic_target(name: &str, size: u64, seconds: u64) -> FileTarget {
        let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        let file = CapFile::from_std(fs::File::open(std::env::current_exe().unwrap()).unwrap());
        let opened_signature = FileSignature {
            len: size,
            modified,
            #[cfg(any(unix, windows))]
            dev: 1,
            #[cfg(any(unix, windows))]
            ino: 1,
            #[cfg(any(unix, windows))]
            nlink: 1,
        };
        let discovery_signature = DiscoverySignature {
            len: size,
            modified,
            #[cfg(any(unix, windows))]
            dev: 1,
            #[cfg(any(unix, windows))]
            ino: 1,
            #[cfg(any(unix, windows))]
            nlink: 1,
        };
        FileTarget {
            path: PathBuf::from(name),
            file,
            discovery_signature,
            opened_signature,
        }
    }

    #[test]
    fn selector_is_deterministic_recent_and_byte_bounded() {
        let target = synthetic_target;
        let mut selector = CandidateSelector::new(MeasurementLimits::new(2, MIN_MAX_BYTES));
        selector.consider(target("old.jsonl", 1, 1));
        selector.consider(target("new.jsonl", 1, 3));
        selector.consider(target("middle.jsonl", 1, 2));

        let (targets, sampling) = selector.finish();

        assert_eq!(
            targets
                .iter()
                .map(|target| target.path.to_str().unwrap().to_string())
                .collect::<Vec<_>>(),
            ["new.jsonl", "middle.jsonl"]
        );
        assert_eq!(sampling.discovered_files, 3);
        assert_eq!(sampling.selected_files, 2);
        assert_eq!(sampling.sampled_out_files, 1);
        assert_eq!(sampling.discovered_bytes, 3);
        assert_eq!(sampling.planned_bytes, 2);
        assert_eq!(sampling.sampled_out_bytes, 1);

        let mut byte_limited = CandidateSelector::new(MeasurementLimits::new(3, MIN_MAX_BYTES));
        byte_limited.consider(target("too-new-to-fit.jsonl", MIN_MAX_BYTES + 1, 3));
        byte_limited.consider(target("newer-fitting.jsonl", MIN_MAX_BYTES / 2, 2));
        byte_limited.consider(target("old-fitting.jsonl", MIN_MAX_BYTES / 2, 1));

        let (targets, sampling) = byte_limited.finish();

        assert_eq!(targets.len(), 2);
        assert_eq!(sampling.discovered_files, 3);
        assert_eq!(sampling.selected_files, 2);
        assert_eq!(sampling.planned_bytes, MIN_MAX_BYTES);
        assert_eq!(sampling.sampled_out_files, 1);
        assert_eq!(sampling.sampled_out_bytes, MIN_MAX_BYTES + 1);
    }

    #[test]
    fn measurement_report_separates_discovered_and_sampled_input() {
        let temp = TempDir::new().unwrap();
        let sessions = temp.path().join("sessions");
        for name in ["first.jsonl", "second.jsonl", "third.jsonl"] {
            write_session(&sessions, name, &[event_with_content("sample")]);
        }

        let sessions = fs::canonicalize(&sessions).unwrap();
        let report = measure_sessions_with_limits(
            &sessions,
            "gpt-4o",
            MeasurementLimits::new(2, MIN_MAX_BYTES),
        )
        .unwrap();

        assert_eq!(report.files.considered, 3);
        assert_eq!(report.files.sampled_out, 1);
        assert_eq!(report.sampling.discovered_files, 3);
        assert_eq!(report.sampling.selected_files, 2);
        assert_eq!(report.sampling.sampled_out_files, 1);
        assert!(report.sampling.planned_bytes <= MIN_MAX_BYTES);
        assert_eq!(
            report.sampling.sampled_out_bytes,
            report
                .sampling
                .discovered_bytes
                .saturating_sub(report.sampling.planned_bytes)
        );
        assert_eq!(report.sampling.scanned_bytes, report.sampling.planned_bytes);
        assert_eq!(report.sampling.unscanned_selected_bytes, 0);
        assert_eq!(
            report.sampling.discovered_bytes,
            report
                .sampling
                .planned_bytes
                .saturating_add(report.sampling.sampled_out_bytes)
        );
        assert_eq!(
            report.files.considered,
            report
                .files
                .scanned
                .saturating_add(report.files.sampled_out)
        );
    }

    #[test]
    fn json_minification_preserves_strings_escapes_duplicates_and_number_spelling() {
        let input = r#" { "a" : "  \"keep\" ", "a" : 1e+02, "escaped": "\\n" } "#;
        let output = build_json_minification(input).output.unwrap();
        assert_eq!(output, r#"{"a":"  \"keep\" ","a":1e+02,"escaped":"\\n"}"#);
        assert!(validate_complete_json(&output).is_some());
    }

    #[test]
    fn json_minification_rejects_malformed_trailing_and_bom() {
        for input in ["{", "{} {}", "\u{feff}{}"] {
            assert!(build_json_minification(input).output.is_none());
        }
    }

    #[test]
    fn line_rle_round_trips_line_endings_and_literal_bytes() {
        for input in [
            "A\nA\nB\nA\n",
            "A\r\nA\r\nlast",
            "\n\n\0\"\\\n\n",
            "A\nB\nA\n",
            "é\r\né\r\n",
        ] {
            let candidate = build_line_rle(input);
            if let Some(encoded) = candidate.output.as_deref() {
                assert_eq!(decode_line_rle(encoded), Some(input.to_string()));
            }
        }
        assert!(build_line_rle("A\nB\nA\n").output.is_none());
    }

    #[test]
    fn line_rle_decoder_rejects_unknown_fields_and_noncanonical_json() {
        let encoded = r#"{"marker":"magi-line-rle-v0","instruction":"Concatenate items in order; emit raw once; repeat text count times.","items":[{"kind":"repeat","text":"x\n","count":2}]}"#;
        assert_eq!(decode_line_rle(encoded), Some("x\nx\n".to_string()));
        assert!(decode_line_rle(
            r#"{"marker":"magi-line-rle-v0","instruction":"Concatenate items in order; emit raw once; repeat text count times.","items":[{"kind":"repeat","text":"x\n","count":2,"extra":1}]}"#
        )
        .is_none());
        assert!(decode_line_rle(
            r#"{ "marker":"magi-line-rle-v0", "instruction":"Concatenate items in order; emit raw once; repeat text count times.", "items":[{"kind":"repeat","text":"x\n","count":2}]}"#
        )
        .is_none());
        assert!(decode_line_rle(
            r#"{"marker":"magi-line-rle-v0","instruction":"Concatenate items in order; emit raw once; repeat text count times.","items":[{"kind":"repeat","text":"x\ny\n","count":2}]}"#
        )
        .is_none());
    }

    #[test]
    fn template_folding_round_trips_adjacent_unicode_and_mixed_endings() {
        for input in [
            "item=one\nitem=two\nitem=three\n",
            "item=one\r\nitem=two\r\nitem=three\r\n",
            "é:one\né:two\nlast",
        ] {
            let candidate = build_template_folding(input);
            assert_eq!(
                candidate
                    .output
                    .as_ref()
                    .and_then(|value| decode_template(value)),
                Some(input.to_string())
            );
        }
    }

    #[test]
    fn template_folding_is_adjacent_and_does_not_group_a_b_a() {
        let input = "kind=A\nother line\nkind=B\n";
        assert!(build_template_folding(input).output.is_none());
        let input = "kind=A\nkind=B\nother line\nkind=C\n";
        let candidate = build_template_folding(input);
        assert_eq!(
            candidate
                .output
                .as_ref()
                .and_then(|value| decode_template(value)),
            Some(input.to_string())
        );
    }

    #[test]
    fn template_folding_rejects_ambiguous_short_literals_and_bounds() {
        assert!(build_template_folding("a\nb\n").output.is_none());
        let long = format!(
            "{}=a\n{}=b\n",
            "x".repeat(MAX_TEMPLATE_LINE_BYTES),
            "x".repeat(MAX_TEMPLATE_LINE_BYTES)
        );
        assert!(build_template_folding(&long).limit_hit);
    }

    #[test]
    fn template_decoder_rejects_unknown_fields_and_mixed_line_endings() {
        assert!(decode_template(
            r#"{"marker":"magi-line-template-v0","instruction":"Concatenate items in order; emit raw once; emit prefix, each value, and suffix.","items":[{"kind":"template","prefix":"item=","suffix":"\n","ending":"lf","values":["one","two"],"extra":true}]}"#
        )
        .is_none());
        assert!(
            build_template_folding("item=one\nitem=two\r\n")
                .output
                .is_none()
        );
        assert!(
            build_template_folding("é-value=one\né-value=two\n")
                .output
                .is_some()
        );

        let encoded = build_template_folding("item=one\nitem=two\n")
            .output
            .unwrap();
        let mut value = serde_json::from_str::<Value>(&encoded).unwrap();
        value["instruction"] = json!("wrong instruction");
        assert!(decode_template(&serde_json::to_string(&value).unwrap()).is_none());
        value.as_object_mut().unwrap().remove("instruction");
        assert!(decode_template(&serde_json::to_string(&value).unwrap()).is_none());
    }

    #[test]
    fn empty_tool_result_is_found_empty_and_measured_without_codec_candidate() {
        let report = measure_one("");

        assert_eq!(report.tool_results.found, 1);
        assert_eq!(report.tool_results.empty, 1);
        assert_eq!(report.tool_results.measured, 1);
        assert!(report.baseline.tokens > 0);
        assert_eq!(report.portfolio.outputs_transformed, 0);
        assert_eq!(report.portfolio.saved_tokens, 0);
        assert_eq!(report.portfolio.selected_tokens, report.baseline.tokens);
        for codec in [
            &report.codecs.json_minification,
            &report.codecs.line_rle,
            &report.codecs.template_folding,
        ] {
            assert_eq!(codec.attempted, 1);
            assert_eq!(codec.applicable_validation_passed, 0);
        }
    }

    #[test]
    fn codex_response_output_count_ignores_tool_name_metadata() {
        let short_name = ProviderConversationItem::ResponseItem(json!({
            "type": "function_call_output",
            "call_id": "call-1",
            "tool_name": "a",
            "output": "same output"
        }));
        let long_name = ProviderConversationItem::ResponseItem(json!({
            "type": "function_call_output",
            "call_id": "call-1",
            "tool_name": "a-tool-name-that-must-not-affect-counting",
            "output": "same output"
        }));

        assert_eq!(
            count_item_tokens("gpt-4o", &short_name),
            count_item_tokens("gpt-4o", &long_name)
        );
        assert_eq!(
            codex_responses_tool_result_item("call-1", "same output"),
            ProviderConversationItem::ResponseItem(json!({
                "type": "function_call_output",
                "call_id": "call-1",
                "output": "same output"
            }))
        );
    }

    #[test]
    fn envelope_overhead_keeps_short_repetition_as_baseline() {
        let report = measure_one("A\nA\n");

        assert_eq!(report.codecs.line_rle.applicable_validation_passed, 1);
        assert!(report.codecs.line_rle.candidate_tokens_when_applicable > report.baseline.tokens);
        assert_eq!(report.portfolio.outputs_transformed, 0);
        assert_eq!(report.portfolio.saved_tokens, 0);
        assert_eq!(report.portfolio.selected_tokens, report.baseline.tokens);
    }

    #[test]
    fn portfolio_selection_uses_only_independent_candidates() {
        let content = "fixed\nfixed\nitem=one\nitem=two\nitem=three\n";
        let item = ProviderConversationItem::ResponseItem(serde_json::json!({
            "type": "function_call_output",
            "call_id": "private-call-id",
            "output": content,
        }));
        let baseline = count_item_tokens("gpt-4o", &item).unwrap();
        let candidates = [
            evaluate_candidate(build_json_minification(content), &item, "gpt-4o").tokens,
            evaluate_candidate(build_line_rle(content), &item, "gpt-4o").tokens,
            evaluate_candidate(build_template_folding(content), &item, "gpt-4o").tokens,
        ];
        let expected = select_unique_best(&candidates, baseline)
            .and_then(|index| candidates[index])
            .unwrap_or(baseline);

        let report = measure_one(content);

        assert_eq!(report.tool_results.measured, 1);
        assert_eq!(report.portfolio.selected_tokens, expected);
        assert!(report.codecs.line_rle.applicable_validation_passed > 0);
        assert!(report.codecs.template_folding.applicable_validation_passed > 0);
    }

    #[test]
    fn long_repetition_has_one_independent_strict_winner() {
        let report = measure_one(&"repeated tool row\n".repeat(512));

        assert_eq!(report.codecs.line_rle.strict_improvements, 1);
        assert_eq!(report.codecs.line_rle.selected, 1);
        assert_eq!(report.portfolio.outputs_transformed, 1);
        assert!(report.portfolio.saved_tokens > 0);
        assert!(report.portfolio.selected_tokens < report.baseline.tokens);
    }

    #[test]
    fn oversized_file_is_skipped_without_inventing_a_tool_result_skip() {
        let temp = TempDir::new().unwrap();
        let sessions = temp.path().join("sessions");
        fs::create_dir_all(&sessions).unwrap();
        let file = fs::File::create(sessions.join("large.jsonl")).unwrap();
        file.set_len(MAX_SESSION_FILE_BYTES + 1).unwrap();

        let report = measure_sessions(&sessions, "gpt-4o").unwrap();

        assert_eq!(report.files.considered, 0);
        assert_eq!(report.files.scanned, 0);
        assert_eq!(report.files.skipped, 1);
        assert_eq!(report.files.limit_hit, 1);
        assert_eq!(report.sampling.discovered_files, 0);
        assert_eq!(report.sampling.selected_files, 0);
        assert_eq!(report.sampling.planned_bytes, 0);
        assert_eq!(report.sampling.scanned_bytes, 0);
        assert!(
            report
                .warnings
                .iter()
                .any(|warning| warning == WARNING_INPUT_LIMIT)
        );
        assert_eq!(report.sampling.sampled_out_bytes, 0);
        assert_eq!(report.sampling.unscanned_selected_bytes, 0);
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn selected_handle_growth_is_rejected_before_scan_budget() {
        let temp = TempDir::new().unwrap();
        let sessions = temp.path().join("sessions");
        let path = sessions.join("growing.jsonl");
        write_session(&sessions, "growing.jsonl", &[event_with_content("short")]);
        let sessions = fs::canonicalize(&sessions).unwrap();

        let discovery = discover_files(&sessions, MeasurementLimits::new(1, MIN_MAX_BYTES));
        let planned_bytes = discovery.sampling.planned_bytes;
        let target = discovery.targets.into_iter().next().unwrap();
        assert_eq!(planned_bytes, target.opened_signature.len);

        let writer = OpenOptions::new().write(true).open(&path).unwrap();
        writer.set_len(MIN_MAX_BYTES + 1).unwrap();

        assert!(matches!(
            scan_file(&target, "gpt-4o"),
            FileScanResult::Unstable { bytes } if bytes == planned_bytes
        ));
    }
    #[test]
    fn scanner_reads_primary_and_child_only_and_keeps_report_private() {
        let temp = TempDir::new().unwrap();
        let sessions = temp.path().join("sessions");
        let primary = event_with_content("private-secret-content\nprivate/path\n");
        let legacy = event_with_legacy_output("legacy-output");
        write_session(&sessions, "primary.jsonl", &[primary]);
        write_session(&sessions.join("subagents"), "child.jsonl", &[legacy]);
        fs::write(sessions.join("archive.jsonl.tmp"), b"not used").unwrap();
        fs::write(sessions.join("child.metadata.json"), b"not used").unwrap();
        fs::create_dir_all(sessions.join(".history")).unwrap();
        fs::write(sessions.join(".history").join("old.jsonl"), b"not used").unwrap();

        let report = measure_sessions(&sessions, "gpt-4o").unwrap();
        let output = serde_json::to_string(&report).unwrap();
        assert_eq!(report.files.considered, 2);
        assert_eq!(report.files.scanned, 2);
        assert_eq!(report.files.skipped, 0);
        assert!(
            !report
                .warnings
                .iter()
                .any(|warning| warning == WARNING_INPUT_SKIPPED)
        );
        assert_eq!(report.tool_results.found, 2);
        assert_eq!(report.tool_results.legacy, 1);
        assert!(!output.contains("private-secret-content"));
        assert!(!output.contains("private/path"));
        assert!(!output.contains("private-call-id"));
        assert!(!output.contains("private-tool-name"));
        assert!(!output.contains("primary.jsonl"));
        assert_eq!(
            serde_json::to_value(&report).unwrap(),
            serde_json::from_str::<Value>(&output).unwrap()
        );
    }
    #[test]
    fn scanner_counts_malformed_and_oversized_lines_without_leaking_them() {
        let temp = TempDir::new().unwrap();
        let sessions = temp.path().join("sessions");
        fs::create_dir_all(&sessions).unwrap();
        let oversized = "secret-oversized-content".to_string() + &"x".repeat(MAX_JSONL_LINE_BYTES);
        let content = format!("{oversized}\n{}\n{{bad\n", event_with_content("ok"));
        fs::write(sessions.join("one.jsonl"), content).unwrap();
        let report = measure_sessions(&sessions, "gpt-4o").unwrap();
        let output = serde_json::to_string(&report).unwrap();
        assert_eq!(report.jsonl.lines, 3);
        assert_eq!(report.jsonl.oversized, 1);
        assert_eq!(report.jsonl.malformed, 1);
        assert_eq!(report.tool_results.found, 1);
        assert!(!output.contains("secret-oversized-content"));
    }

    #[test]
    fn scanner_missing_root_is_zero_and_read_only() {
        let temp = TempDir::new().unwrap();
        let root = fs::canonicalize(temp.path()).unwrap().join("missing");
        let report = measure_sessions(&root, "gpt-4o").unwrap();
        assert_eq!(report.files, FileReport::default());
        assert!(
            report
                .warnings
                .iter()
                .any(|warning| warning == WARNING_ROOT_MISSING)
        );
        assert!(!root.exists());
    }

    #[test]
    fn unsupported_model_fails_before_scanning() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("does-not-matter");
        let error = measure_sessions(&root, "unsupported-model").unwrap_err();
        assert_eq!(
            error.to_string(),
            "unsupported model for offline compression measurement"
        );
        assert!(!root.exists());
    }

    #[test]
    fn measurement_model_validation_accepts_text_families_and_rejects_near_misses() {
        for model in [
            "gpt-5",
            "gpt-5.5",
            "gpt-5-mini",
            "gpt-4.1",
            "gpt-4.1-mini",
            "gpt-4.1-2025-04-14",
            "gpt-4o",
            "gpt-4o-mini",
            "gpt-4o-2024-08-06",
            "gpt-4.5-preview",
            "o1",
            "o1-mini",
            "o3",
            "o3-mini",
            "o4",
            "o4-mini",
            "codex-mini-latest",
            "gpt-4",
            "gpt-4-turbo",
            "gpt-4-0613",
            "gpt-3.5-turbo",
            "gpt-3.5-turbo-0125",
        ] {
            assert!(is_valid_measurement_model(model), "{model}");
        }
        for model in [
            "text-embedding-ada-002",
            "text-embedding-3-small",
            "text-embedding-3-large",
            "gpt-4evil",
            "o123",
            "gpt-5-embedding",
            "codex-",
            "gpt-5-",
            "gpt-4.1evil",
            "gpt-4oevil",
            "gpt-4.5evil",
            "gpt-3.5-turbosomething",
            "codex--mini",
            "codex-embedding",
            "gpt-4o-audio-preview",
            "gpt-4o-realtime-preview",
            "gpt-4o-mini-transcribe",
            "gpt-4o-mini-tts",
            "gpt-4o-image-preview",
        ] {
            assert!(!is_valid_measurement_model(model), "{model}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn scanner_excludes_symlinked_files_and_subagent_directory() {
        use std::os::unix::fs::symlink;
        let temp = TempDir::new().unwrap();
        let sessions = temp.path().join("sessions");
        fs::create_dir_all(&sessions).unwrap();
        fs::write(sessions.join("real.jsonl"), event_with_content("real")).unwrap();
        symlink(sessions.join("real.jsonl"), sessions.join("link.jsonl")).unwrap();
        symlink(sessions.join("real.jsonl"), sessions.join("subagents")).unwrap();
        let report = measure_sessions(&sessions, "gpt-4o").unwrap();
        assert_eq!(report.files.considered, 1);
        assert_eq!(report.files.scanned, 1);
        assert!(report.files.skipped >= 2);
        assert!(
            report
                .warnings
                .iter()
                .any(|warning| warning == WARNING_INPUT_SKIPPED)
        );
        assert!(
            report
                .warnings
                .iter()
                .any(|warning| warning == WARNING_UNSAFE_STORAGE)
        );
    }

    #[test]
    #[cfg(unix)]
    fn scanner_rejects_symlinked_ancestor_without_scanning_target() {
        use std::os::unix::fs::symlink;

        let temp = TempDir::new().unwrap();
        let base = fs::canonicalize(temp.path()).unwrap();
        let real_root = base.join("real-parent").join("sessions");
        fs::create_dir_all(&real_root).unwrap();
        fs::write(real_root.join("one.jsonl"), event_with_content("private")).unwrap();
        let symlinked_parent = base.join("symlinked-parent");
        symlink(base.join("real-parent"), &symlinked_parent).unwrap();

        let report = measure_sessions_with_limits(
            &symlinked_parent.join("sessions"),
            "gpt-4o",
            MeasurementLimits::default(),
        )
        .unwrap();

        assert_eq!(report.files, FileReport::default());
        assert!(
            report
                .warnings
                .iter()
                .any(|warning| warning == WARNING_UNSAFE_STORAGE)
        );
        assert!(
            !report
                .warnings
                .iter()
                .any(|warning| warning == WARNING_ROOT_MISSING)
        );
        assert!(!serde_json::to_string(&report).unwrap().contains("private"));
    }

    #[cfg(unix)]
    #[test]
    fn held_parent_handle_survives_path_swap() {
        let temp = TempDir::new().unwrap();
        let base = fs::canonicalize(temp.path()).unwrap();
        let original = base.join("mc-home");
        let replacement = base.join("replacement");
        fs::create_dir_all(original.join("sessions")).unwrap();
        fs::create_dir_all(replacement.join("sessions")).unwrap();
        fs::write(original.join("sessions/one.jsonl"), "original").unwrap();
        fs::write(replacement.join("sessions/one.jsonl"), "replacement").unwrap();

        let anchor = CapDir::open_ambient_dir(&base, ambient_authority()).unwrap();
        let held_parent = open_directory_child_nofollow(&anchor, OsStr::new("mc-home")).unwrap();
        fs::rename(&original, base.join("old-mc-home")).unwrap();
        fs::rename(&replacement, &original).unwrap();

        let sessions = held_parent.open_dir_nofollow("sessions").unwrap();
        let mut file = sessions.open("one.jsonl").unwrap();
        let mut content = String::new();
        file.read_to_string(&mut content).unwrap();

        assert_eq!(content, "original");
    }

    #[test]
    fn savings_percentage_is_finite_and_rounded_deterministically() {
        assert_eq!(savings_percent(0, 0), 0.0);
        assert_eq!(savings_percent(1, 3), 33.33);
        assert_eq!(savings_percent(2, 3), 66.67);
        assert_eq!(savings_percent(4, 3), 100.0);
        assert!(savings_percent(u64::MAX, u64::MAX).is_finite());
    }

    #[test]
    fn file_limit_does_not_invent_tool_result_skips() {
        let mut report = MeasurementReport {
            schema_version: 1,
            prototype: PROTOTYPE_LABEL,
            model: "gpt-4o".to_string(),
            encoding_family: "o200k_base",
            scope: SCOPE_LABEL,
            exploratory: true,
            measurement_unit: MEASUREMENT_UNIT,
            request_weighted: false,
            replay_compaction_applied: false,
            sampling: SamplingReport::default(),
            files: FileReport::default(),
            jsonl: JsonlReport::default(),
            tool_results: ToolResultReport::default(),
            baseline: TokenReport::default(),
            codecs: CodecReports::default(),
            portfolio: PortfolioReport::default(),
            warnings: Vec::new(),
        };
        let file = FileAggregate {
            limit_hit: true,
            ..FileAggregate::default()
        };
        merge_file_aggregate(&mut report, file);
        assert_eq!(report.files.limit_hit, 1);
        assert_eq!(report.tool_results.skipped_limit, 0);
    }

    #[test]
    fn codec_merge_keeps_independent_metrics_and_recomputes_savings() {
        let mut target = CodecReport::new(EXACT_ROUND_TRIP_GUARANTEE);
        target.attempted = 1;
        target.applicable_validation_passed = 1;
        target.baseline_tokens_when_applicable = 10;
        target.strict_improvements = 1;
        target.saved_tokens_when_strict_improvement = 2;
        target.selected = 1;
        target.candidate_tokens_when_applicable = 8;
        target.saved_tokens_when_selected = 2;

        let mut source = CodecReport::new(EXACT_ROUND_TRIP_GUARANTEE);
        source.attempted = 2;
        source.applicable_validation_passed = 1;
        source.baseline_tokens_when_applicable = 20;
        source.candidate_tokens_when_applicable = 21;
        source.selected = 1;

        merge_codec(&mut target, &source);

        assert_eq!(target.attempted, 3);
        assert_eq!(target.applicable_validation_passed, 2);
        assert_eq!(target.baseline_tokens_when_applicable, 30);
        assert_eq!(target.strict_improvements, 1);
        assert_eq!(target.saved_tokens_when_strict_improvement, 2);
        assert_eq!(target.selected, 2);
        assert_eq!(target.candidate_tokens_when_applicable, 29);
        assert_eq!(target.saved_tokens_when_selected, 2);

        let mut reports = CodecReports {
            line_rle: target,
            ..CodecReports::default()
        };
        finalize_codec_reports(&mut reports);
    }

    #[cfg(unix)]
    #[test]
    fn file_growth_is_rejected_by_open_handle_signature() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("growing.jsonl");
        fs::write(&path, b"short").unwrap();
        let file = CapFile::from_std(fs::File::open(&path).unwrap());
        let before = file_signature_from_handle(&file).unwrap().unwrap();

        let writer = OpenOptions::new().write(true).open(&path).unwrap();
        writer.set_len(before.len + 1).unwrap();
        let after = file_signature_from_handle(&file).unwrap();

        assert!(!signature_is_unchanged(before, after));
    }

    #[test]
    fn signature_decision_rejects_changed_or_missing_files() {
        let before = FileSignature {
            len: 17,
            modified: SystemTime::UNIX_EPOCH,
            #[cfg(any(unix, windows))]
            dev: 1,
            #[cfg(any(unix, windows))]
            ino: 1,
            #[cfg(any(unix, windows))]
            nlink: 1,
        };
        assert!(signature_is_unchanged(before, Some(before)));
        assert!(!signature_is_unchanged(
            before,
            Some(FileSignature { len: 18, ..before })
        ));
        assert!(!signature_is_unchanged(before, None));
    }

    proptest! {
        #[test]
        fn line_rle_round_trips_bounded_generated_lines(
            lines in prop::collection::vec(generated_text(), 0..64),
            ending in prop::sample::select(vec!["\n", "\r\n"]),
            final_newline in any::<bool>(),
        ) {
            let mut input = lines.join(ending);
            if final_newline && !lines.is_empty() {
                input.push_str(ending);
            }
            let candidate = build_line_rle(&input);
            prop_assert!(!candidate.limit_hit);
            if let Some(encoded) = candidate.output {
                prop_assert_eq!(decode_line_rle(&encoded), Some(input));
            }
        }

        #[test]
        fn template_round_trips_bounded_generated_lines(
            prefix in proptest::string::string_regex("[A-Za-z]{2,8}").unwrap(),
            suffix in proptest::string::string_regex("[=:,; ]{2,8}").unwrap(),
            values in prop::collection::vec(generated_text(), 2..32),
            ending in prop::sample::select(vec!["\n", "\r\n"]),
            final_newline in any::<bool>(),
        ) {
            let mut input = values
                .iter()
                .map(|value| format!("{prefix}{value}{suffix}{ending}"))
                .collect::<String>();
            if !final_newline {
                input.truncate(input.len().saturating_sub(ending.len()));
            }
            let candidate = build_template_folding(&input);
            prop_assert!(!candidate.limit_hit);
            if let Some(encoded) = candidate.output {
                prop_assert_eq!(decode_template(&encoded), Some(input));
            }
        }
    }
}
