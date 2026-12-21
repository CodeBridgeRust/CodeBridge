//! CLI configuration resolution.
//!
//! Priority (`ТЗ §8`, `docs/generator-api.md` §6): **CLI > env > TOML > defaults**,
//! merged per-field, not replaced.
//!
//! - TOML path: `--config <FILE>` or `RUST_GENERATOR_CONFIG`.
//! - Env layer: `RUST_GENERATOR_*` (`docs/generator-api.md` §6.2). Invalid values
//!   produce `W_CONFIG_INVALID_ENV` and fall back to the next lower layer.
//! - Unknown TOML keys produce `W_CONFIG_UNKNOWN_KEY` and are ignored.
//!
//! The library itself never reads env/TOML (determinism); this module is the CLI
//! layer that builds the `GeneratorConfig` handed to the library.

use std::path::{Path, PathBuf};

use rust_generator::config::*;
use rust_generator::diagnostics::{W_CONFIG_INVALID_ENV, W_CONFIG_UNKNOWN_KEY};
use rust_generator::error::{Diagnostic, Severity};

/// Verbosity of the CLI stderr stream. Affects printing only, never the exit
/// code (`docs/diagnostics.md` §5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl LogLevel {
    pub const DEFAULT: LogLevel = LogLevel::Warn;

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "error" => Some(Self::Error),
            "warn" => Some(Self::Warn),
            "info" => Some(Self::Info),
            "debug" => Some(Self::Debug),
            "trace" => Some(Self::Trace),
            _ => None,
        }
    }

    /// Whether a diagnostic of this severity is printed to stderr.
    pub fn prints(&self, severity: Severity) -> bool {
        let rank = match severity {
            Severity::Error => 0,
            Severity::Warning => 1,
            // `Note` sits between `Warning` and `Info` (`docs/diagnostics.md` §2.1).
            Severity::Note => 2,
            Severity::Info => 2,
        };
        rank <= *self as u8
    }
}

/// Values supplied by the command line — the highest-priority layer.
#[derive(Clone, Debug, Default)]
pub struct Overrides {
    pub config_path: Option<PathBuf>,
    pub log_level: Option<LogLevel>,
    pub edition: Option<RustEdition>,
    pub profile: Option<TargetProfile>,
    pub allow_unsupported: Option<bool>,
    pub fail_on_warning: Option<bool>,
    pub embed_diagnostics_as_comments: Option<bool>,
    pub unsafe_strategy: Option<UnsafeStrategy>,
    pub overflow_strategy: Option<OverflowStrategy>,
    pub visibility: Option<Visibility>,
    pub run_rustfmt: Option<bool>,
}

/// A resolved configuration plus the CLI-side warnings produced while resolving.
#[derive(Clone, Debug)]
pub struct Resolved {
    pub config: GeneratorConfig,
    pub log_level: LogLevel,
    pub warnings: Vec<Diagnostic>,
}

/// Resolve the four layers in priority order.
///
/// `Err` is a fatal configuration failure (unreadable/invalid TOML file).
pub fn resolve(overrides: &Overrides) -> Result<Resolved, String> {
    let mut warnings = Vec::new();

    // Layer 4: defaults.
    let mut config = GeneratorConfig::default();

    // Layer 3: TOML.
    let toml_path = overrides
        .config_path
        .clone()
        .or_else(|| env_var("RUST_GENERATOR_CONFIG").map(PathBuf::from));
    if let Some(path) = &toml_path {
        apply_toml(path, &mut config, &mut warnings)?;
    }

    // Layer 2: env.
    let mut log_level = apply_env(&mut config, &mut warnings);

    // Layer 1: CLI.
    apply_cli(overrides, &mut config);
    if let Some(level) = overrides.log_level {
        log_level = Some(level);
    }

    Ok(Resolved {
        config,
        log_level: log_level.unwrap_or(LogLevel::DEFAULT),
        warnings,
    })
}

// ---------------------------------------------------------------------------
// TOML layer
// ---------------------------------------------------------------------------

/// Sections and keys of `GeneratorConfig`; anything else in the TOML file is an
/// unknown key (`W_CONFIG_UNKNOWN_KEY`, `docs/generator-api.md` §6.3).
const KNOWN_KEYS: &[(&str, &[&str])] = &[
    ("target", &["edition", "profile"]),
    (
        "behavior",
        &[
            "allow_unsupported",
            "unsupported_policy",
            "embed_diagnostics_as_comments",
            "unsafe_strategy",
            "overflow_strategy",
            "visibility",
            "ast_errors_fail_on_error",
            "preprocessor_translation",
        ],
    ),
    ("diagnostics", &["fail_on_warning", "max_diagnostics"]),
    ("formatting", &["run_rustfmt", "indent_width", "max_width"]),
    ("naming", &["preserve_c_names", "keyword_suffix"]),
    // `include_map` is a free-form map of header names.
    ("include_map", &[]),
];

fn apply_toml(
    path: &Path,
    config: &mut GeneratorConfig,
    warnings: &mut Vec<Diagnostic>,
) -> Result<(), String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read config {}: {e}", path.display()))?;

    let table: toml::Table =
        toml::from_str(&text).map_err(|e| format!("invalid config {}: {e}", path.display()))?;

    for (key, value) in &table {
        match KNOWN_KEYS
            .iter()
            .find(|(section, _)| *section == key.as_str())
        {
            Some((_, [])) => {}
            Some((_, keys)) => {
                if let Some(inner) = value.as_table() {
                    for inner_key in inner.keys() {
                        if !keys.contains(&inner_key.as_str()) {
                            warnings.push(config_warning(format!(
                                "unknown config key: {key}.{inner_key}"
                            )));
                        }
                    }
                }
            }
            None => warnings.push(config_warning(format!("unknown config key: {key}"))),
        }
    }

    let parsed: GeneratorConfig =
        toml::from_str(&text).map_err(|e| format!("invalid config {}: {e}", path.display()))?;
    *config = parsed;
    Ok(())
}

fn config_warning(message: String) -> Diagnostic {
    Diagnostic {
        severity: Severity::Warning,
        code: W_CONFIG_UNKNOWN_KEY.to_string(),
        message,
        span: None,
        node_kind: None,
        hint: Some("Remove the key or fix its name".into()),
        source: None,
    }
}

// ---------------------------------------------------------------------------
// Env layer
// ---------------------------------------------------------------------------

fn env_var(name: &str) -> Option<String> {
    match std::env::var(name) {
        Ok(v) if !v.is_empty() => Some(v),
        _ => None,
    }
}

fn env_warning(name: &str, value: &str, allowed: &str) -> Diagnostic {
    Diagnostic {
        severity: Severity::Warning,
        code: W_CONFIG_INVALID_ENV.to_string(),
        message: format!("invalid value for {name}: {value}"),
        span: None,
        node_kind: None,
        hint: Some(format!("expected one of: {allowed}")),
        source: None,
    }
}

fn apply_env(config: &mut GeneratorConfig, warnings: &mut Vec<Diagnostic>) -> Option<LogLevel> {
    let mut log_level = None;

    if let Some(v) = env_var("RUST_GENERATOR_EDITION") {
        match v.as_str() {
            "2021" => config.target.edition = RustEdition::Edition2021,
            "2024" => config.target.edition = RustEdition::Edition2024,
            _ => warnings.push(env_warning("RUST_GENERATOR_EDITION", &v, "2021, 2024")),
        }
    }

    if let Some(v) = env_var("RUST_GENERATOR_PROFILE") {
        match v.as_str() {
            "posix64" => config.target.profile = TargetProfile::Posix64,
            "windows64" => config.target.profile = TargetProfile::Windows64,
            _ => warnings.push(env_warning(
                "RUST_GENERATOR_PROFILE",
                &v,
                "posix64, windows64",
            )),
        }
    }

    if let Some(v) = env_var("RUST_GENERATOR_ALLOW_UNSUPPORTED") {
        match parse_bool(&v) {
            Some(b) => config.behavior.allow_unsupported = b,
            None => warnings.push(env_warning("RUST_GENERATOR_ALLOW_UNSUPPORTED", &v, "0, 1")),
        }
    }

    if let Some(v) = env_var("RUST_GENERATOR_UNSAFE_STRATEGY") {
        match v.as_str() {
            "strict" => config.behavior.unsafe_strategy = UnsafeStrategy::Strict,
            "minimal" => config.behavior.unsafe_strategy = UnsafeStrategy::Minimal,
            _ => warnings.push(env_warning(
                "RUST_GENERATOR_UNSAFE_STRATEGY",
                &v,
                "strict, minimal",
            )),
        }
    }

    if let Some(v) = env_var("RUST_GENERATOR_OVERFLOW_STRATEGY") {
        match v.as_str() {
            "rust_default" => config.behavior.overflow_strategy = OverflowStrategy::RustDefault,
            "wrapping" => config.behavior.overflow_strategy = OverflowStrategy::Wrapping,
            "checked" => config.behavior.overflow_strategy = OverflowStrategy::Checked,
            _ => warnings.push(env_warning(
                "RUST_GENERATOR_OVERFLOW_STRATEGY",
                &v,
                "rust_default, wrapping, checked",
            )),
        }
    }

    if let Some(v) = env_var("RUST_GENERATOR_FAIL_ON_WARNING") {
        match parse_bool(&v) {
            Some(b) => config.diagnostics.fail_on_warning = b,
            None => warnings.push(env_warning("RUST_GENERATOR_FAIL_ON_WARNING", &v, "0, 1")),
        }
    }

    if let Some(v) = env_var("RUST_GENERATOR_RUSTFMT") {
        match parse_bool(&v) {
            Some(b) => config.formatting.run_rustfmt = b,
            None => warnings.push(env_warning("RUST_GENERATOR_RUSTFMT", &v, "0, 1")),
        }
    }

    if let Some(v) = env_var("RUST_GENERATOR_LOG_LEVEL") {
        match LogLevel::parse(&v) {
            Some(level) => log_level = Some(level),
            None => warnings.push(env_warning(
                "RUST_GENERATOR_LOG_LEVEL",
                &v,
                "error, warn, info, debug, trace",
            )),
        }
    }

    log_level
}

fn parse_bool(v: &str) -> Option<bool> {
    match v {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// CLI layer
// ---------------------------------------------------------------------------

fn apply_cli(overrides: &Overrides, config: &mut GeneratorConfig) {
    if let Some(edition) = overrides.edition {
        config.target.edition = edition;
    }
    if let Some(profile) = &overrides.profile {
        config.target.profile = profile.clone();
    }
    if let Some(v) = overrides.allow_unsupported {
        config.behavior.allow_unsupported = v;
    }
    if let Some(v) = overrides.fail_on_warning {
        config.diagnostics.fail_on_warning = v;
    }
    if let Some(v) = overrides.embed_diagnostics_as_comments {
        config.behavior.embed_diagnostics_as_comments = v;
    }
    if let Some(v) = overrides.unsafe_strategy {
        config.behavior.unsafe_strategy = v;
    }
    if let Some(v) = overrides.overflow_strategy {
        config.behavior.overflow_strategy = v;
    }
    if let Some(v) = overrides.visibility {
        config.behavior.visibility = v;
    }
    if let Some(v) = overrides.run_rustfmt {
        config.formatting.run_rustfmt = v;
    }
}

/// `--target-profile custom` without an explicit profile definition falls back
/// to the POSIX x86-64 layout documented in `docs/codegen-map.md`.
pub fn custom_default() -> CustomProfile {
    CustomProfile {
        int_bits: 32,
        long_bits: 64,
        pointer_bits: 64,
        char_signed: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_fixture(name: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("rust-generator-cli-config-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    /// CLI > env > TOML > defaults, merged per field. Env is process-global, so
    /// both the priority order and the invalid-value fallback are exercised in
    /// one test to avoid racing with the parallel test harness.
    #[test]
    fn priority_layers_and_invalid_env_fallback() {
        let toml = write_fixture(
            "priority.toml",
            "[behavior]\nallow_unsupported = true\n[diagnostics]\nfail_on_warning = true\n",
        );

        // TOML alone beats defaults.
        let resolved = resolve(&Overrides {
            config_path: Some(toml.clone()),
            ..Default::default()
        })
        .unwrap();
        assert!(resolved.config.behavior.allow_unsupported);
        assert!(resolved.config.diagnostics.fail_on_warning);

        std::env::set_var("RUST_GENERATOR_ALLOW_UNSUPPORTED", "0");
        std::env::set_var("RUST_GENERATOR_FAIL_ON_WARNING", "0");

        // env beats TOML.
        let resolved = resolve(&Overrides {
            config_path: Some(toml.clone()),
            ..Default::default()
        })
        .unwrap();
        assert!(!resolved.config.behavior.allow_unsupported);
        assert!(!resolved.config.diagnostics.fail_on_warning);

        // CLI beats env.
        let resolved = resolve(&Overrides {
            config_path: Some(toml),
            allow_unsupported: Some(true),
            fail_on_warning: Some(true),
            ..Default::default()
        })
        .unwrap();
        assert!(resolved.config.behavior.allow_unsupported);
        assert!(resolved.config.diagnostics.fail_on_warning);

        // An invalid env value warns and falls back to the next lower layer.
        let invalid_toml = write_fixture(
            "invalid_env.toml",
            "[diagnostics]\nfail_on_warning = true\nunknown_key = 1\n",
        );
        std::env::set_var("RUST_GENERATOR_FAIL_ON_WARNING", "maybe");
        let resolved = resolve(&Overrides {
            config_path: Some(invalid_toml),
            ..Default::default()
        })
        .unwrap();
        assert!(resolved.config.diagnostics.fail_on_warning);
        assert!(resolved
            .warnings
            .iter()
            .any(|d| d.code == W_CONFIG_INVALID_ENV));
        assert!(resolved
            .warnings
            .iter()
            .any(|d| d.code == W_CONFIG_UNKNOWN_KEY));

        std::env::remove_var("RUST_GENERATOR_ALLOW_UNSUPPORTED");
        std::env::remove_var("RUST_GENERATOR_FAIL_ON_WARNING");
    }
}
