#[test]
fn documented_custom_theme_example_is_parser_valid() {
    const START: &str = "<!-- runtime-theme-example-start -->";
    const END: &str = "<!-- runtime-theme-example-end -->";
    let docs = include_str!("../../docs/features/runtime-theming.md");
    assert_eq!(
        docs.matches(START).count(),
        1,
        "runtime theming docs must contain exactly one TOML example start marker"
    );
    assert_eq!(
        docs.matches(END).count(),
        1,
        "runtime theming docs must contain exactly one TOML example end marker"
    );
    let source = docs
        .split_once(START)
        .and_then(|(_, rest)| rest.split_once(END).map(|(source, _)| source))
        .expect("runtime theming docs TOML example markers are missing")
        .trim()
        .strip_prefix("```toml\n")
        .and_then(|source| source.strip_suffix("\n```"))
        .expect("runtime theming docs TOML example must be fenced")
        .trim();
    parse_theme_source(source, Some(Path::new("Solarized.toml")))
        .unwrap_or_else(|error| panic!("documented TOML theme is invalid: {error:?}"));
}
#[test]
fn catalog_entries_preserve_declared_variants_and_default_custom_dark() {
    use opaline::ThemeVariant::{Dark, Light};

    let temp = TempDir::new().unwrap();
    let themes = temp.path().join("themes");
    fs::create_dir_all(&themes).unwrap();
    for (filename, source) in [
        (
            "Night.toml",
            complete_theme_source("Midnight").replace("variant = \"dark\"", "variant = \"light\""),
        ),
        ("Day.toml", complete_theme_source("Daylight")),
        (
            "Default.toml",
            complete_theme_source("Light default").replace("variant = \"dark\"\n", ""),
        ),
    ] {
        fs::write(themes.join(filename), source).unwrap();
    }
    let entries = ThemeCatalog::load(temp.path()).entries();
    for (id, variant) in [
        ("matrix-green", Dark),
        ("catppuccin-mocha", Dark),
        ("catppuccin-latte", Light),
        ("custom:Night.toml", Light),
        ("custom:Day.toml", Dark),
        ("custom:Default.toml", Dark),
    ] {
        let entry = entries.iter().find(|entry| entry.id == id).unwrap();
        assert_eq!(entry.variant, variant, "{id}");
    }
}

use super::*;
use crate::config::Settings;
use std::{collections::HashMap, fs, io::Write};
#[cfg(unix)]
use std::{ffi::CString, os::unix::ffi::OsStrExt};
use tempfile::TempDir;

fn empty_theme_file() -> ThemeFile {
    ThemeFile {
        meta: opaline::ThemeMeta::new("bounds"),
        palette: HashMap::new(),
        tokens: HashMap::new(),
        styles: HashMap::new(),
        gradients: HashMap::new(),
    }
}

fn theme_file_with_color_counts(palette_count: usize, token_count: usize) -> ThemeFile {
    let mut theme_file = empty_theme_file();
    for index in 0..palette_count {
        theme_file
            .palette
            .insert(format!("palette-{index}"), "#000000".to_string());
    }
    for index in 0..token_count {
        theme_file
            .tokens
            .insert(format!("token-{index}"), "#000000".to_string());
    }
    theme_file
}

fn theme_file_with_token_chain(length: usize) -> ThemeFile {
    let mut theme_file = empty_theme_file();
    theme_file
        .palette
        .insert("base".to_string(), "#000000".to_string());
    for index in 0..length {
        let reference = if index + 1 == length {
            "base".to_string()
        } else {
            format!("token-{}", index + 1)
        };
        theme_file
            .tokens
            .insert(format!("token-{index}"), reference);
    }
    theme_file
}

#[cfg(unix)]
fn create_fifo(path: &std::path::Path) {
    let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: c_path is a valid, NUL-terminated path that remains alive for
    // the duration of the libc call, and the mode is a valid FIFO mode.
    let result = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
    assert_eq!(
        result,
        0,
        "mkfifo failed: {}",
        std::io::Error::last_os_error()
    );
}

fn complete_theme_source(name: &str) -> String {
    MATRIX_GREEN_TOML.replace("name = \"Matrix Green\"", &format!("name = \"{name}\""))
}

fn complete_theme_source_with_primary(name: &str, color: &str) -> String {
    complete_theme_source(name).replace("primary = \"#d8ffe9\"", &format!("primary = \"{color}\""))
}

fn complete_theme_source_without_magi(name: &str) -> String {
    let mut source = complete_theme_source(name)
        .lines()
        .filter(|line| !line.trim_start().starts_with("\"magi."))
        .collect::<Vec<_>>()
        .join("\n");
    source.push('\n');
    source
}

fn palette_masquerade(source: &str, token: &str, color: &str) -> String {
    let token_line = format!("\"{token}\" = \"primary\"");
    assert!(source.lines().any(|line| line == token_line.as_str()));
    let source = source
        .lines()
        .filter(|line| *line != token_line.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    source.replacen(
        "[palette]\n",
        &format!("[palette]\n\"{token}\" = \"{color}\"\n"),
        1,
    )
}

#[test]
fn required_standard_token_must_be_an_actual_token_not_palette() {
    let source = palette_masquerade(
        &complete_theme_source("Palette"),
        tokens::TEXT_PRIMARY,
        "#abcdef",
    );

    assert!(matches!(
        parse_theme_source(&source, None),
        Err(ThemeLoadFailure::Incomplete)
    ));
}

#[test]
fn optional_magi_token_ignores_palette_masquerade_and_uses_standard_fallback() {
    let source = palette_masquerade(
        &complete_theme_source("Palette extension"),
        "magi.text.primary",
        "#ff00ff",
    );
    let theme = parse_theme_source(&source, None).unwrap();
    let standard = theme.try_color(tokens::TEXT_PRIMARY).unwrap();
    let roles = ThemeRoles::from_theme(&theme);

    assert!(!theme.token_names().contains(&"magi.text.primary"));
    assert_eq!(
        theme.try_color("magi.text.primary"),
        Some(OpalineColor::new(255, 0, 255))
    );
    assert_eq!(roles.text_primary, standard);
}

#[test]
fn complete_custom_theme_without_magi_roles_uses_standard_fallbacks() {
    let source = complete_theme_source_without_magi("Standard only");
    let theme = parse_theme_source(&source, None).unwrap();
    let roles = ThemeRoles::from_theme(&theme);

    assert!(has_standard_theme_contract(&theme));
    assert_eq!(
        roles.text_primary,
        theme.try_color(tokens::TEXT_PRIMARY).unwrap()
    );
    assert_eq!(
        roles.syntax_keyword,
        theme.try_color(tokens::CODE_KEYWORD).unwrap()
    );
    assert!(!roles.gradients.fast.is_empty());
}

#[test]
fn named_fast_gradient_overrides_primary_fallback() {
    let source = complete_theme_source("Fast override").replace(
        "\"magi.gradient.fast\" = [\"accent\", \"accent_secondary\", \"accent_tertiary\"]",
        "\"magi.gradient.fast\" = [\"error\", \"warning\"]",
    );
    let theme = parse_theme_source(&source, None).unwrap();
    let roles = ThemeRoles::from_theme(&theme);
    let error = theme.try_color(tokens::ERROR).unwrap();
    let warning = theme.try_color(tokens::WARNING).unwrap();

    assert_eq!(roles.gradients.fast.stops(), &[error, warning]);
}

#[test]
fn catalog_contains_all_builtins_and_matrix_green() {
    let temp = TempDir::new().unwrap();
    let catalog = ThemeCatalog::load(temp.path());
    for &(id, _) in builtin_names() {
        assert!(catalog.resolve(id).is_some(), "missing builtin {id}");
    }
    assert!(catalog.resolve(DEFAULT_THEME_ID).is_some());
    assert!(
        catalog
            .entries()
            .into_iter()
            .all(|entry| entry.id != "matrix-green.toml")
    );
}

#[test]
fn custom_ids_are_exact_filenames_and_bad_siblings_are_isolated() {
    let temp = TempDir::new().unwrap();
    let themes = temp.path().join("themes");
    fs::create_dir_all(&themes).unwrap();
    fs::write(
        themes.join("Neon.Name.toml"),
        complete_theme_source("Custom"),
    )
    .unwrap();
    fs::write(themes.join("bad.toml"), "not = \"a theme\"").unwrap();

    fs::create_dir(themes.join("nested.toml")).unwrap();
    let catalog = ThemeCatalog::load(temp.path());
    assert!(catalog.resolve("custom:Neon.Name.toml").is_some());
    assert!(catalog.resolve("custom:neon.name.toml").is_none());
    assert!(
        catalog
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.contains("bad.toml"))
    );
    assert!(
        catalog
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.contains("nested.toml"))
    );
}

#[cfg(unix)]
#[test]
fn custom_utf8_filename_ids_round_trip_without_unsanitized_diagnostics() {
    let temp = TempDir::new().unwrap();
    let themes = temp.path().join("themes");
    fs::create_dir_all(&themes).unwrap();
    let backslash_name = "back\\slash.toml";
    let control_name = "control\u{1}name.toml";
    fs::write(
        themes.join(backslash_name),
        complete_theme_source("Backslash"),
    )
    .unwrap();
    fs::write(themes.join(control_name), complete_theme_source("Control")).unwrap();
    fs::write(themes.join("bad\u{1}.toml"), "not = \"a theme\"").unwrap();

    let catalog = ThemeCatalog::load(temp.path());
    for (file_name, expected_name) in [(backslash_name, "Backslash"), (control_name, "Control")] {
        let id = format!("custom:{file_name}");
        assert!(
            catalog.resolve(&id).is_some(),
            "missing catalog entry {id:?}"
        );
        let selected = load_selected_theme(temp.path(), &id).unwrap().unwrap();
        assert_eq!(selected.meta.name, expected_name);
    }
    assert!(
        catalog
            .diagnostics()
            .iter()
            .all(|diagnostic| !diagnostic.chars().any(char::is_control))
    );
}

// Darwin rejects invalid UTF-8 path bytes before the directory scanner can inspect them.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn custom_non_utf8_filename_is_rejected_without_unsanitized_diagnostics() {
    use std::os::unix::ffi::OsStringExt;

    let temp = TempDir::new().unwrap();
    let themes = temp.path().join("themes");
    fs::create_dir_all(&themes).unwrap();
    let non_utf8_name = std::ffi::OsString::from_vec(b"nonutf8-\xff.toml".to_vec());
    fs::write(
        themes.join(&non_utf8_name),
        complete_theme_source("Non UTF-8"),
    )
    .unwrap();

    let catalog = ThemeCatalog::load(temp.path());
    assert!(
        catalog
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.contains("non-UTF-8 filename"))
    );
    assert!(
        catalog
            .diagnostics()
            .iter()
            .all(|diagnostic| !diagnostic.chars().any(char::is_control))
    );
    assert!(
        catalog
            .entries()
            .iter()
            .all(|entry| !entry.id.contains("nonutf8"))
    );
}

#[test]
fn malformed_custom_candidates_do_not_consume_accepted_theme_limit() {
    let temp = TempDir::new().unwrap();
    let themes = temp.path().join("themes");
    fs::create_dir_all(&themes).unwrap();
    for index in 0..(MAX_CUSTOM_THEME_FILES + 1) {
        fs::write(
            themes.join(format!("bad-{index:03}.toml")),
            "not = \"a theme\"",
        )
        .unwrap();
    }
    fs::write(
        themes.join("zz-valid.toml"),
        complete_theme_source("After malformed candidates"),
    )
    .unwrap();

    let catalog = ThemeCatalog::load(temp.path());
    assert!(catalog.resolve("custom:zz-valid.toml").is_some());
}

#[test]
fn custom_theme_limits_and_diagnostics_are_bounded() {
    let temp = TempDir::new().unwrap();
    let themes = temp.path().join("themes");
    fs::create_dir_all(&themes).unwrap();
    fs::write(
        themes.join("000-too-large.toml"),
        vec![b'x'; MAX_CUSTOM_THEME_BYTES + 1],
    )
    .unwrap();
    for index in 0..(MAX_CUSTOM_THEME_FILES + 2) {
        fs::write(
            themes.join(format!("bad-{index:03}.toml")),
            "not = \"a theme\"",
        )
        .unwrap();
    }

    let catalog = ThemeCatalog::load(temp.path());
    assert!(catalog.diagnostics().len() <= MAX_THEME_DIAGNOSTICS);
    assert!(
        catalog
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.contains("too large"))
    );
    assert!(
        catalog
            .diagnostics()
            .iter()
            .all(|diagnostic| !diagnostic.chars().any(char::is_control))
    );
}

#[test]
fn diagnostic_truncation_keeps_utf8_boundaries() {
    let truncated = truncate_chars("é".repeat(100), 96);
    assert_eq!(truncated.chars().count(), 97);
    assert!(truncated.ends_with('…'));
}

#[cfg(unix)]
#[test]
fn custom_symlinks_are_not_followed() {
    let temp = TempDir::new().unwrap();
    let themes = temp.path().join("themes");
    fs::create_dir_all(&themes).unwrap();
    fs::write(themes.join("valid.toml"), complete_theme_source("Valid")).unwrap();
    std::os::unix::fs::symlink(themes.join("valid.toml"), themes.join("link.toml")).unwrap();
    let catalog = ThemeCatalog::load(temp.path());
    assert!(catalog.resolve("custom:valid.toml").is_some());
    assert!(catalog.resolve("custom:link.toml").is_none());
}

#[test]
fn saved_theme_falls_back_without_changing_settings() {
    let temp = TempDir::new().unwrap();
    let settings = Settings::default();
    let appearance = AppearanceSettings {
        theme: "missing-theme".to_string(),
        ..AppearanceSettings::default()
    };
    let paths = McPaths::from_root(temp.path().join("mc"));
    let resolution = resolve_startup(&paths, &settings, &appearance, None, None, true).unwrap();
    assert_eq!(resolution.appearance.theme.id, DEFAULT_THEME_ID);
    assert!(
        resolution
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.contains("missing-theme"))
    );
    assert_eq!(appearance.theme, "missing-theme");
}

#[test]
fn malformed_saved_custom_theme_falls_back_without_rewriting_settings() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let themes = paths.root.join("themes");
    fs::create_dir_all(&themes).unwrap();
    fs::write(themes.join("broken.toml"), "not = \"a theme\"").unwrap();
    let settings_source = r#"{"appearance":{"theme":"custom:broken.toml"}}"#;
    fs::write(&paths.settings_file, settings_source).unwrap();

    let settings = Settings::default();
    let appearance = AppearanceSettings {
        theme: "custom:broken.toml".to_string(),
        ..AppearanceSettings::default()
    };
    let before = fs::read(&paths.settings_file).unwrap();
    let resolution = resolve_startup(&paths, &settings, &appearance, None, None, true).unwrap();

    assert_eq!(resolution.appearance.theme.id, DEFAULT_THEME_ID);
    assert!(
        resolution
            .diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.contains("saved theme 'custom:broken.toml'") })
    );
    assert_eq!(appearance.theme, "custom:broken.toml");
    assert_eq!(fs::read(&paths.settings_file).unwrap(), before);
}

#[test]
fn saved_theme_fallback_warning_survives_catalog_warning_budget() {
    let temp = TempDir::new().unwrap();
    let themes = temp.path().join("themes");
    fs::create_dir_all(&themes).unwrap();
    for index in 0..(MAX_THEME_DIAGNOSTICS + 2) {
        fs::write(
            themes.join(format!("bad-{index:02}.toml")),
            "not = \"a theme\"",
        )
        .unwrap();
    }
    let settings = Settings::default();
    let appearance = AppearanceSettings {
        theme: "missing-theme".to_string(),
        ..AppearanceSettings::default()
    };
    let paths = McPaths::from_root(temp.path().join("mc"));

    let resolution = resolve_startup(&paths, &settings, &appearance, None, None, true).unwrap();
    assert!(resolution.diagnostics.len() <= MAX_THEME_DIAGNOSTICS);
    assert!(
        resolution
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.contains("saved theme 'missing-theme'"))
    );
}

#[test]
fn explicit_unknown_theme_is_an_error() {
    let temp = TempDir::new().unwrap();
    let settings = Settings::default();
    let appearance = AppearanceSettings::default();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let error =
        resolve_startup(&paths, &settings, &appearance, Some("missing"), None, true).unwrap_err();
    assert!(error.to_string().contains("invalid theme 'missing'"));
}

#[test]
fn color_depth_detection_is_query_free_and_ordered() {
    assert_eq!(
        detect_color_depth(Some("truecolor"), Some("xterm-256color")),
        ColorDepth::TrueColor
    );
    assert_eq!(
        detect_color_depth(Some("24bit"), Some("xterm")),
        ColorDepth::TrueColor
    );
    assert_eq!(
        detect_color_depth(None, Some("screen-256color")),
        ColorDepth::Ansi256
    );
    assert_eq!(detect_color_depth(None, Some("xterm")), ColorDepth::Ansi16);
    assert_eq!(detect_color_depth(None, None), ColorDepth::Ansi16);
}

#[test]
fn color_policy_honors_tty_no_color_and_always_rules() {
    let policy = resolve_color_policy_from_env(
        Some(true),
        None,
        true,
        true,
        Some("truecolor"),
        Some("xterm"),
    );
    assert_eq!(policy.depth, ColorDepth::None);
    assert!(policy.rich_output);

    let forced = resolve_color_policy_from_env(
        Some(true),
        Some(ColorChoice::Always),
        false,
        true,
        None,
        Some("xterm-256color"),
    );
    assert_eq!(forced.depth, ColorDepth::Ansi256);
    assert!(forced.rich_output);

    let dumb =
        resolve_color_policy_from_env(None, None, true, false, Some("truecolor"), Some("dumb"));
    assert_eq!(dumb.depth, ColorDepth::None);
}

#[test]
fn rgb_lowering_is_deterministic_and_uses_expected_primary_entries() {
    assert_eq!(ansi256_index(OpalineColor::new(255, 0, 0)), 196);
    assert_eq!(ansi256_index(OpalineColor::new(0, 255, 0)), 46);
    assert_eq!(ansi256_index(OpalineColor::new(0, 0, 255)), 21);
}

#[test]
fn ansi16_index_is_the_single_shared_palette_projection() {
    for (index, (r, g, b)) in ANSI16_PALETTE.into_iter().enumerate() {
        let color = OpalineColor::new(r, g, b);
        let index = index as u8;
        assert_eq!(ansi16_index(color), index);
    }
}

#[test]
fn matrix_roles_are_app_owned_and_standard_roles_are_projected() {
    let temp = TempDir::new().unwrap();
    let catalog = ThemeCatalog::load(temp.path());
    let theme = catalog.resolve(DEFAULT_THEME_ID).unwrap();
    assert_eq!(theme.id, DEFAULT_THEME_ID);
    assert_ne!(theme.roles.text_primary, OpalineColor::FALLBACK);
    assert_eq!(theme.roles.syntax_keyword, theme.roles.text_accent);
    assert!(!theme.roles.gradients.fast.is_empty());
}

#[test]
fn custom_theme_snapshot_survives_source_removal() {
    let temp = TempDir::new().unwrap();
    let themes = temp.path().join("themes");
    fs::create_dir_all(&themes).unwrap();
    let path = themes.join("snapshot.toml");
    let source = complete_theme_source_with_primary("Snapshot", "#abcdef");
    let mut file = fs::File::create(&path).unwrap();
    file.write_all(source.as_bytes()).unwrap();
    let catalog = ThemeCatalog::load(temp.path());
    let snapshot = Arc::new(catalog.resolve("custom:snapshot.toml").unwrap());
    fs::remove_file(path).unwrap();
    assert_eq!(
        catalog
            .entries()
            .iter()
            .find(|entry| entry.id == "custom:snapshot.toml")
            .unwrap()
            .display_name,
        "Snapshot"
    );
    assert_eq!(
        snapshot.roles.text_primary,
        OpalineColor::new(0xab, 0xcd, 0xef)
    );
}

#[test]
fn catalog_ids_are_sorted() {
    let temp = TempDir::new().unwrap();
    let catalog = ThemeCatalog::load(temp.path());
    let ids = catalog
        .entries()
        .into_iter()
        .map(|entry| entry.id)
        .collect::<Vec<_>>();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);
}
#[test]
fn theme_bounds_allow_combined_palette_and_tokens_at_limit_only() {
    let at_limit = theme_file_with_color_counts(MAX_CUSTOM_THEME_COLORS, 0);
    assert!(validate_theme_file_bounds(&at_limit).is_ok());

    let over_limit = theme_file_with_color_counts(MAX_CUSTOM_THEME_COLORS - 1, 2);
    assert!(matches!(
        validate_theme_file_bounds(&over_limit),
        Err(ThemeLoadFailure::SafetyLimit)
    ));
}

#[test]
fn theme_bounds_allow_styles_at_limit_only() {
    let mut at_limit = empty_theme_file();
    for index in 0..MAX_CUSTOM_THEME_STYLES {
        at_limit
            .styles
            .insert(format!("style-{index}"), opaline::StyleDef::default());
    }
    assert!(validate_theme_file_bounds(&at_limit).is_ok());

    let mut over_limit = empty_theme_file();
    for index in 0..=MAX_CUSTOM_THEME_STYLES {
        over_limit
            .styles
            .insert(format!("style-{index}"), opaline::StyleDef::default());
    }
    assert!(matches!(
        validate_theme_file_bounds(&over_limit),
        Err(ThemeLoadFailure::SafetyLimit)
    ));
}

#[test]
fn theme_bounds_allow_gradient_count_at_limit_only() {
    let mut at_limit = empty_theme_file();
    for index in 0..MAX_CUSTOM_THEME_GRADIENTS {
        at_limit
            .gradients
            .insert(format!("gradient-{index}"), vec!["#000000".to_string()]);
    }
    assert!(validate_theme_file_bounds(&at_limit).is_ok());

    let mut over_limit = empty_theme_file();
    for index in 0..=MAX_CUSTOM_THEME_GRADIENTS {
        over_limit
            .gradients
            .insert(format!("gradient-{index}"), vec!["#000000".to_string()]);
    }
    assert!(matches!(
        validate_theme_file_bounds(&over_limit),
        Err(ThemeLoadFailure::SafetyLimit)
    ));
}

#[test]
fn theme_bounds_allow_total_gradient_stops_at_limit_only() {
    let mut at_limit = empty_theme_file();
    at_limit.gradients.insert(
        "gradient".to_string(),
        (0..MAX_CUSTOM_THEME_GRADIENT_STOPS)
            .map(|_| "#000000".to_string())
            .collect(),
    );
    assert!(validate_theme_file_bounds(&at_limit).is_ok());

    let mut over_limit = empty_theme_file();
    over_limit.gradients.insert(
        "gradient".to_string(),
        (0..=MAX_CUSTOM_THEME_GRADIENT_STOPS)
            .map(|_| "#000000".to_string())
            .collect(),
    );
    assert!(matches!(
        validate_theme_file_bounds(&over_limit),
        Err(ThemeLoadFailure::SafetyLimit)
    ));
}

#[test]
fn theme_bounds_allow_token_reference_depth_at_limit_only() {
    let at_limit = theme_file_with_token_chain(MAX_CUSTOM_THEME_TOKEN_REFERENCE_DEPTH);
    assert!(validate_theme_file_bounds(&at_limit).is_ok());

    let over_limit = theme_file_with_token_chain(MAX_CUSTOM_THEME_TOKEN_REFERENCE_DEPTH + 1);
    assert!(matches!(
        validate_theme_file_bounds(&over_limit),
        Err(ThemeLoadFailure::SafetyLimit)
    ));
}

#[test]
fn custom_theme_byte_limit_rejects_only_over_limit_sources() {
    let at_limit = " ".repeat(MAX_CUSTOM_THEME_BYTES);
    assert!(!matches!(
        parse_theme_source(&at_limit, None),
        Err(ThemeLoadFailure::TooLarge)
    ));

    let over_limit = " ".repeat(MAX_CUSTOM_THEME_BYTES + 1);
    assert!(matches!(
        parse_theme_source(&over_limit, None),
        Err(ThemeLoadFailure::TooLarge)
    ));
}

#[test]
fn selected_custom_file_bounds_and_encoding_are_enforced() {
    let temp = TempDir::new().unwrap();
    let themes = temp.path().join("themes");
    fs::create_dir_all(&themes).unwrap();

    let mut exact_source = complete_theme_source("Exact byte limit");
    if !exact_source.ends_with('\n') {
        exact_source.push('\n');
    }
    assert!(exact_source.len() <= MAX_CUSTOM_THEME_BYTES);
    exact_source.push_str(&"#".repeat(MAX_CUSTOM_THEME_BYTES - exact_source.len()));
    assert_eq!(exact_source.len(), MAX_CUSTOM_THEME_BYTES);
    fs::write(themes.join("at-limit.toml"), exact_source).unwrap();
    let selected = load_selected_theme(temp.path(), "custom:at-limit.toml")
        .unwrap()
        .unwrap();
    assert_eq!(selected.meta.name, "Exact byte limit");

    fs::write(
        themes.join("oversized.toml"),
        vec![b'x'; MAX_CUSTOM_THEME_BYTES + 1],
    )
    .unwrap();
    assert!(matches!(
        load_selected_theme(temp.path(), "custom:oversized.toml"),
        Err(ThemeLoadFailure::TooLarge)
    ));

    fs::write(themes.join("invalid-utf8.toml"), [0xff, 0xfe]).unwrap();
    assert!(matches!(
        load_selected_theme(temp.path(), "custom:invalid-utf8.toml"),
        Err(ThemeLoadFailure::InvalidUtf8)
    ));
}

#[test]
fn diagnostic_limit_keeps_exactly_the_allowed_count() {
    let at_limit = vec!["warning".to_string(); MAX_THEME_DIAGNOSTICS];
    assert_eq!(bounded_diagnostics(at_limit).len(), MAX_THEME_DIAGNOSTICS);

    let over_limit = vec!["warning".to_string(); MAX_THEME_DIAGNOSTICS + 1];
    assert_eq!(bounded_diagnostics(over_limit).len(), MAX_THEME_DIAGNOSTICS);
}

#[test]
fn raw_custom_theme_directory_entry_limit_is_reported() {
    let temp = TempDir::new().unwrap();
    let themes = temp.path().join("themes");
    fs::create_dir_all(&themes).unwrap();
    for index in 0..MAX_CUSTOM_THEME_DIRECTORY_ENTRIES {
        fs::write(themes.join(format!("entry-{index:03}.txt")), "ignored").unwrap();
    }

    let at_limit_catalog = ThemeCatalog::load(temp.path());
    assert!(
        !at_limit_catalog
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.contains("directory entry limit reached"))
    );

    fs::write(
        themes.join(format!("entry-{MAX_CUSTOM_THEME_DIRECTORY_ENTRIES:03}.txt")),
        "ignored",
    )
    .unwrap();
    let over_limit_catalog = ThemeCatalog::load(temp.path());
    assert!(
        over_limit_catalog
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.contains("directory entry limit reached"))
    );
}

#[test]
fn eligible_custom_theme_file_limit_is_reported() {
    let temp = TempDir::new().unwrap();
    let themes = temp.path().join("themes");
    fs::create_dir_all(&themes).unwrap();
    for index in 0..MAX_CUSTOM_THEME_FILES {
        fs::write(
            themes.join(format!("theme-{index:03}.toml")),
            complete_theme_source(&format!("Theme {index}")),
        )
        .unwrap();
    }

    let at_limit_catalog = ThemeCatalog::load(temp.path());
    let at_limit_count = at_limit_catalog
        .entries()
        .into_iter()
        .filter(|entry| entry.id.starts_with("custom:"))
        .count();
    assert_eq!(at_limit_count, MAX_CUSTOM_THEME_FILES);
    assert!(
        !at_limit_catalog
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.contains("custom theme file limit reached"))
    );

    fs::write(
        themes.join(format!("theme-{MAX_CUSTOM_THEME_FILES:03}.toml")),
        complete_theme_source("Over limit"),
    )
    .unwrap();
    let over_limit_catalog = ThemeCatalog::load(temp.path());
    let over_limit_count = over_limit_catalog
        .entries()
        .into_iter()
        .filter(|entry| entry.id.starts_with("custom:"))
        .count();
    assert_eq!(over_limit_count, MAX_CUSTOM_THEME_FILES);
    assert!(
        over_limit_catalog
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.contains("custom theme file limit reached"))
    );
}

#[cfg(unix)]
#[test]
fn static_symlinked_themes_directory_is_not_followed() {
    let temp = TempDir::new().unwrap();
    let mc_home = temp.path().join("mc-home");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&mc_home).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(
        outside.join("outside.toml"),
        complete_theme_source("Outside"),
    )
    .unwrap();
    std::os::unix::fs::symlink(&outside, mc_home.join("themes")).unwrap();

    assert!(matches!(
        open_themes_directory(&mc_home),
        Err("themes directory is not a safe directory")
    ));
    let catalog = ThemeCatalog::load(&mc_home);
    assert!(catalog.resolve("custom:outside.toml").is_none());
    assert!(
        catalog
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.contains("safe directory"))
    );
    assert!(matches!(
        load_selected_theme(&mc_home, "custom:outside.toml"),
        Err(ThemeLoadFailure::DirectoryUnsafe)
    ));
}

#[cfg(unix)]
#[test]
fn selected_custom_symlink_is_rejected_without_following() {
    let temp = TempDir::new().unwrap();
    let mc_home = temp.path().join("mc-home");
    let themes = mc_home.join("themes");
    let outside = temp.path().join("outside.toml");
    fs::create_dir_all(&themes).unwrap();
    fs::write(&outside, complete_theme_source("Outside")).unwrap();
    std::os::unix::fs::symlink(&outside, themes.join("link.toml")).unwrap();

    let catalog = ThemeCatalog::load(&mc_home);
    assert!(catalog.resolve("custom:link.toml").is_none());
    assert!(matches!(
        load_selected_theme(&mc_home, "custom:link.toml"),
        Err(ThemeLoadFailure::Link)
    ));
}

#[test]
fn selected_custom_directory_is_rejected_as_nonregular() {
    let temp = TempDir::new().unwrap();
    let themes = temp.path().join("themes");
    fs::create_dir_all(&themes).unwrap();
    fs::create_dir(themes.join("directory.toml")).unwrap();

    assert!(matches!(
        load_selected_theme(temp.path(), "custom:directory.toml"),
        Err(ThemeLoadFailure::NonRegular)
    ));
}

#[cfg(unix)]
#[test]
fn selected_custom_fifo_is_rejected_as_nonregular() {
    let temp = TempDir::new().unwrap();
    let themes = temp.path().join("themes");
    fs::create_dir_all(&themes).unwrap();
    create_fifo(&themes.join("pipe.toml"));

    assert!(matches!(
        load_selected_theme(temp.path(), "custom:pipe.toml"),
        Err(ThemeLoadFailure::NonRegular)
    ));
}

#[cfg(unix)]
#[test]
fn opened_themes_handle_stays_on_original_directory_after_replacement() {
    let temp = TempDir::new().unwrap();
    let mc_home = temp.path().join("mc-home");
    let themes = mc_home.join("themes");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&themes).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(
        themes.join("selected.toml"),
        complete_theme_source("Inside"),
    )
    .unwrap();
    fs::write(
        outside.join("selected.toml"),
        complete_theme_source("Outside"),
    )
    .unwrap();

    let opened = open_themes_directory(&mc_home).unwrap().unwrap();
    fs::rename(&themes, mc_home.join("themes-original")).unwrap();
    std::os::unix::fs::symlink(&outside, mc_home.join("themes")).unwrap();

    let loaded = read_custom_theme(&opened, "selected.toml").unwrap();
    assert_eq!(loaded.meta.name, "Inside");
    assert!(matches!(
        load_selected_theme(&mc_home, "custom:selected.toml"),
        Err(ThemeLoadFailure::DirectoryUnsafe)
    ));
}
