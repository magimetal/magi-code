//! Codebase DNA fingerprint generator.
//!
//! Walks a directory tree, classifies files by language, counts lines and
//! structural symbols, then renders a deterministic ASCII-art DNA double-helix
//! whose rungs encode the language distribution. Same codebase → same helix.

use crate::hash::stable_hash;
use ignore::{Walk, WalkBuilder};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Write},
    path::Path,
};

/// Supported language classification for DNA analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Lang {
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Go,
    Markdown,
    Json,
    Yaml,
    Toml,
    Shell,
    Html,
    Css,
    C,
    Cpp,
    Java,
    Other,
}

impl Lang {
    fn from_path(path: &Path) -> Self {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        match ext {
            "rs" => Self::Rust,
            "ts" => Self::TypeScript,
            "tsx" => Self::Tsx,
            "js" | "mjs" | "cjs" => Self::JavaScript,
            "py" => Self::Python,
            "go" => Self::Go,
            "md" | "markdown" => Self::Markdown,
            "json" => Self::Json,
            "yaml" | "yml" => Self::Yaml,
            "toml" => Self::Toml,
            "sh" | "bash" | "zsh" => Self::Shell,
            "html" | "htm" => Self::Html,
            "css" | "scss" | "sass" => Self::Css,
            "c" | "h" => Self::C,
            "cpp" | "cc" | "cxx" | "hpp" | "hxx" => Self::Cpp,
            "java" => Self::Java,
            _ => Self::Other,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::TypeScript => "TypeScript",
            Self::Tsx => "TSX",
            Self::JavaScript => "JavaScript",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::Markdown => "Markdown",
            Self::Json => "JSON",
            Self::Yaml => "YAML",
            Self::Toml => "TOML",
            Self::Shell => "Shell",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::Java => "Java",
            Self::Other => "Other",
        }
    }

    /// Single-char code used in the helix rung legend and fingerprint.
    fn code(self) -> char {
        match self {
            Self::Rust => 'r',
            Self::TypeScript => 't',
            Self::Tsx => 'x',
            Self::JavaScript => 'j',
            Self::Python => 'p',
            Self::Go => 'g',
            Self::Markdown => 'm',
            Self::Json => 'n',
            Self::Yaml => 'y',
            Self::Toml => 'o',
            Self::Shell => 's',
            Self::Html => 'h',
            Self::Css => 'c',
            Self::C => 'C',
            Self::Cpp => '+',
            Self::Java => 'J',
            Self::Other => '.',
        }
    }
}

#[derive(Debug, Default)]
struct LangStats {
    files: usize,
    lines: usize,
}

#[derive(Debug)]
pub(crate) struct DnaReport {
    fingerprint: String,
    total_files: usize,
    total_lines: usize,
    total_size: u64,
    language_counts: BTreeMap<Lang, LangStats>,
    max_depth: usize,
    root_name: String,
}

const MAX_FILES: usize = 50_000;

pub(crate) fn analyze(root: &Path) -> io::Result<DnaReport> {
    let walker: Walk = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_exclude(true)
        .build();

    let root_name = root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(".")
        .to_string();

    let mut language_counts: BTreeMap<Lang, LangStats> = BTreeMap::new();
    let mut total_files = 0usize;
    let mut total_lines = 0usize;
    let mut total_size = 0u64;
    let mut max_depth = 0usize;
    let mut hash_input = Vec::with_capacity(8192);
    let mut files_scanned = 0usize;

    for entry in walker {
        if files_scanned >= MAX_FILES {
            break;
        }
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        files_scanned += 1;
        let path = entry.path();
        let lang = Lang::from_path(path);
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .to_string();

        let depth = rel.matches('/').count();
        if depth > max_depth {
            max_depth = depth;
        }

        let meta = entry.metadata().map(|m| m.len()).unwrap_or(0);
        total_size += meta;

        // Hash key components: relative path + size for deterministic fingerprint.
        hash_input.extend_from_slice(rel.as_bytes());
        hash_input.extend_from_slice(&meta.to_le_bytes());

        let line_count = count_lines(path).unwrap_or(0);

        let stats = language_counts.entry(lang).or_default();
        stats.files += 1;
        stats.lines += line_count;
        total_files += 1;
        total_lines += line_count;
    }

    // Incorporate aggregate counts into the fingerprint for structural identity.
    hash_input.extend_from_slice(&total_files.to_le_bytes());
    hash_input.extend_from_slice(&total_lines.to_le_bytes());
    for (lang, stats) in &language_counts {
        hash_input.push(lang.code() as u8);
        hash_input.extend_from_slice(&stats.files.to_le_bytes());
        hash_input.extend_from_slice(&stats.lines.to_le_bytes());
    }

    let raw_hash = stable_hash(&hash_input);
    let fingerprint = format!("{raw_hash:016x}");

    Ok(DnaReport {
        fingerprint,
        total_files,
        total_lines,
        total_size,
        language_counts,
        max_depth,
        root_name,
    })
}

fn count_lines(path: &Path) -> io::Result<usize> {
    let file = std::fs::File::open(path)?;
    let reader = io::BufReader::new(file);
    let mut count = 0usize;
    for line in reader.lines() {
        match line {
            Ok(l) => {
                if !l.trim().is_empty() {
                    count += 1;
                }
            }
            Err(_) => break,
        }
    }
    Ok(count)
}

impl DnaReport {
    pub(crate) fn render<W: Write>(&self, writer: &mut W) -> io::Result<()> {
        writeln!(writer)?;
        writeln!(writer, "  ┌─────────────────────────────────────────────┐")?;
        writeln!(
            writer,
            "  │  {} CODEBASE DNA",
            self.root_name
                .chars()
                .take(22)
                .collect::<String>()
                .to_uppercase()
        )?;
        writeln!(writer, "  ├─────────────────────────────────────────────┤")?;
        writeln!(writer, "  │  Fingerprint: {}", self.fingerprint)?;
        writeln!(
            writer,
            "  │  Files: {:<7}  Lines: {:<8}  Size: {}",
            self.total_files,
            self.total_lines,
            format_size(self.total_size)
        )?;
        writeln!(
            writer,
            "  │  Max depth: {:<3}   Languages: {}",
            self.max_depth,
            self.language_counts.len()
        )?;
        writeln!(writer, "  └─────────────────────────────────────────────┘")?;
        writeln!(writer)?;

        self.render_helix(writer)?;
        writeln!(writer)?;

        self.render_language_table(writer)?;

        Ok(())
    }

    fn render_helix<W: Write>(&self, writer: &mut W) -> io::Result<()> {
        // Build the rung sequence from language distribution.
        // Each language gets a number of rungs proportional to its file share.
        let total_langs = self.language_counts.len().max(1);
        let rung_count = 16.max(total_langs * 2).min(40);

        let total_files = self.total_files.max(1) as f64;
        let mut distribution: Vec<(Lang, usize)> = self
            .language_counts
            .iter()
            .map(|(&lang, stats)| {
                let share = (stats.files as f64 / total_files) * rung_count as f64;
                (lang, share.round().max(1.0) as usize)
            })
            .collect();

        // Normalize to exactly rung_count rungs.
        let assigned: usize = distribution.iter().map(|(_, c)| *c).sum();
        if assigned < rung_count
            && let Some(first) = distribution.first_mut()
        {
            first.1 += rung_count - assigned;
        }

        let mut rungs: Vec<Lang> = Vec::with_capacity(rung_count);
        for (lang, count) in &distribution {
            for _ in 0..*count {
                rungs.push(*lang);
            }
        }
        // Pad or truncate to exact rung_count.
        while rungs.len() < rung_count {
            rungs.push(Lang::Other);
        }
        rungs.truncate(rung_count);

        // DNA double-helix with sinusoidal width variation to simulate 3D twist.
        // The gap between the two strands oscillates from 1 to 7 chars,
        // with rungs connecting them. Strand characters change by phase.
        let helix_rows = rungs.len();
        for (i, &rung_lang) in rungs.iter().enumerate().take(helix_rows) {
            let angle = i as f64 * std::f64::consts::TAU / 12.0;
            let sin_val = angle.sin();
            let cos_val = angle.cos();

            // Gap between strands: 1..=7
            let gap = (((sin_val + 1.0) / 2.0) * 6.0).round() as usize + 1;
            let rung_char = rung_lang.code();
            let rung_fill = "─".repeat(gap);

            // Which strand is in front determines bracket direction.
            let front_is_left = cos_val >= 0.0;
            let (left, right) = if front_is_left {
                ('[', ']')
            } else {
                ('{', '}')
            };

            // Outer dots represent the sugar-phosphate backbone fading in/out.
            let outer = if cos_val.abs() < 0.3 { "·" } else { "│" };

            writeln!(
                writer,
                "  {}{}{}{}{}{}{}   {}",
                outer,
                left,
                rung_char,
                rung_fill,
                rung_char,
                right,
                outer,
                self.rung_legend(i)
            )?;
        }

        Ok(())
    }

    fn rung_legend(&self, index: usize) -> &'static str {
        // Print a legend marker every 8 rungs.
        if index == 0 {
            "← strand start"
        } else if index == 7 {
            "← half-turn"
        } else if index == 15 {
            "← full turn"
        } else {
            ""
        }
    }

    fn render_language_table<W: Write>(&self, writer: &mut W) -> io::Result<()> {
        writeln!(writer, "  LANGUAGE DISTRIBUTION")?;
        writeln!(writer, "  ───────────────────────────────────────────")?;

        let mut sorted: Vec<_> = self.language_counts.iter().collect();
        sorted.sort_by_key(|(_, s)| std::cmp::Reverse(s.files));

        let max_files = sorted
            .iter()
            .map(|(_, s)| s.files)
            .max()
            .unwrap_or(1)
            .max(1);
        let bar_width = 24usize;

        for (&lang, stats) in sorted {
            let bar_len = ((stats.files as f64 / max_files as f64 * bar_width as f64).round()
                as usize)
                .max(1);
            let bar = "█".repeat(bar_len);
            let bar_pad = "·".repeat(bar_width - bar_len);

            writeln!(
                writer,
                "  {} {:<11} {:>5} files  {:>7} lines  {}{}",
                lang.code(),
                lang.label(),
                stats.files,
                stats.lines,
                bar,
                bar_pad
            )?;
        }

        Ok(())
    }
}

fn format_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn analyze_cwd_produces_report() {
        let cwd = env::current_dir().unwrap();
        let report = analyze(&cwd).unwrap();
        assert!(!report.fingerprint.is_empty());
        assert_eq!(report.fingerprint.len(), 16);
        assert!(report.total_files > 0);
        // Rust is the primary language in this repo.
        assert!(report.language_counts.contains_key(&Lang::Rust));
    }

    #[test]
    fn fingerprint_is_deterministic() {
        let cwd = env::current_dir().unwrap();
        let report_a = analyze(&cwd).unwrap();
        let report_b = analyze(&cwd).unwrap();
        assert_eq!(report_a.fingerprint, report_b.fingerprint);
    }

    #[test]
    fn lang_classification() {
        assert_eq!(Lang::from_path(Path::new("foo.rs")), Lang::Rust);
        assert_eq!(Lang::from_path(Path::new("bar.py")), Lang::Python);
        assert_eq!(Lang::from_path(Path::new("baz.ts")), Lang::TypeScript);
        assert_eq!(Lang::from_path(Path::new("qux.tsx")), Lang::Tsx);
        assert_eq!(Lang::from_path(Path::new("weird.zzz")), Lang::Other);
        assert_eq!(Lang::from_path(Path::new("noext")), Lang::Other);
    }

    #[test]
    fn render_produces_output() {
        let cwd = env::current_dir().unwrap();
        let report = analyze(&cwd).unwrap();
        let mut buf = Vec::new();
        report.render(&mut buf).unwrap();
        let output = String::from_utf8(buf).unwrap();
        assert!(output.contains("CODEBASE DNA"));
        assert!(output.contains("Fingerprint:"));
        assert!(output.contains("LANGUAGE DISTRIBUTION"));
    }
}
