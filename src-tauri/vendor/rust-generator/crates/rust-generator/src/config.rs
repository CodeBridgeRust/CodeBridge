//! Configuration types for the code generator.
//!
//! All types here implement `Clone + Debug + Serialize + Deserialize`
//! and are marked with `#[serde(default)]` on each field to support
//! "thin" JSON configs (e.g. `{}`) that collapse to defaults.

use serde::{Deserialize, Serialize};

/// Target-platform configuration.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RustTargetConfig {
    /// Rust edition: 2021 or 2024.
    #[serde(default)]
    pub edition: RustEdition,

    /// Target platform profile.
    #[serde(default)]
    pub profile: TargetProfile,
}

/// Rust language edition.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RustEdition {
    #[default]
    Edition2021,
    Edition2024,
}

/// Target platform profile.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TargetProfile {
    #[default]
    Posix64,
    Windows64,
    Custom(CustomProfile),
}

/// Custom platform profile (used when `TargetProfile::Custom` is selected).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustomProfile {
    pub int_bits: u8,
    pub long_bits: u8,
    pub pointer_bits: u8,
    pub char_signed: bool,
}

/// Generation behavior flags.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GenerationBehavior {
    /// Allow unsupported constructs instead of rejecting the whole AST.
    #[serde(default)]
    pub allow_unsupported: bool,

    /// Policy for unsupported constructs.
    #[serde(default)]
    pub unsupported_policy: UnsupportedPolicy,

    /// Embed diagnostics as comments in the generated code.
    #[serde(default)]
    pub embed_diagnostics_as_comments: bool,

    /// Strategy for `unsafe` blocks.
    #[serde(default)]
    pub unsafe_strategy: UnsafeStrategy,

    /// Strategy for integer overflow.
    #[serde(default)]
    pub overflow_strategy: OverflowStrategy,

    /// Visibility of generated items.
    #[serde(default)]
    pub visibility: Visibility,

    /// Fail with `Err(AstErrorsFailed)` when `ast.errors` is non-empty.
    #[serde(default)]
    pub ast_errors_fail_on_error: bool,

    /// Translate preprocessor directives (include, define, etc.) into
    /// Rust equivalents.
    #[serde(default)]
    pub preprocessor_translation: bool,
}

impl Default for GenerationBehavior {
    fn default() -> Self {
        Self {
            allow_unsupported: false,
            unsupported_policy: UnsupportedPolicy::default(),
            embed_diagnostics_as_comments: false,
            unsafe_strategy: UnsafeStrategy::default(),
            overflow_strategy: OverflowStrategy::default(),
            visibility: Visibility::default(),
            ast_errors_fail_on_error: false,
            preprocessor_translation: true,
        }
    }
}

/// Policy for unsupported constructs.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnsupportedPolicy {
    /// Emit `// TODO: unsupported ...` comment.
    #[default]
    TodoComment,
    /// Emit `compile_error!("...")` that always fails to compile.
    CompileError,
    /// Skip the construct entirely (output is empty for that node).
    Skip,
}

/// Strategy for `unsafe` blocks.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnsafeStrategy {
    /// Generate `unsafe` wherever the C construct implies it (casts, pointer derefs, FFI).
    #[default]
    Strict,
    /// Generate `unsafe` only where absolutely necessary.
    Minimal,
}

/// Strategy for integer overflow.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverflowStrategy {
    /// Use Rust's default wrapping behavior (wrapping ops).
    #[default]
    RustDefault,
    /// Explicit `.wrapping_*()` methods.
    Wrapping,
    /// `.checked_*()` with panic on overflow.
    Checked,
}

/// Visibility of generated items.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    #[default]
    Pub,
    Crate,
    Private,
}

/// Configuration for diagnostics collection.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiagnosticConfig {
    /// Fail generation when any `warning`-level diagnostic is present.
    #[serde(default)]
    pub fail_on_warning: bool,

    /// Maximum number of diagnostics to collect (0 = unlimited).
    #[serde(default = "default_max_diagnostics")]
    pub max_diagnostics: usize,
}

impl Default for DiagnosticConfig {
    fn default() -> Self {
        Self {
            fail_on_warning: false,
            max_diagnostics: default_max_diagnostics(),
        }
    }
}

/// Configuration for code formatting.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FormattingConfig {
    /// Run `rustfmt` on the generated code (requires `rustfmt` in PATH).
    #[serde(default)]
    pub run_rustfmt: bool,

    /// Number of spaces per indentation level.
    #[serde(default = "default_indent_width")]
    pub indent_width: usize,

    /// Maximum line width (for future use).
    #[serde(default = "default_max_width")]
    pub max_width: usize,
}

impl Default for FormattingConfig {
    fn default() -> Self {
        Self {
            run_rustfmt: false,
            indent_width: default_indent_width(),
            max_width: default_max_width(),
        }
    }
}

/// Configuration for naming conventions.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NamingConfig {
    /// Keep original C identifiers as-is instead of renaming.
    #[serde(default = "default_preserve_c_names")]
    pub preserve_c_names: bool,

    /// Suffix to add when a C name conflicts with a Rust keyword.
    #[serde(default = "default_keyword_suffix")]
    pub keyword_suffix: String,
}

impl Default for NamingConfig {
    fn default() -> Self {
        Self {
            preserve_c_names: default_preserve_c_names(),
            keyword_suffix: default_keyword_suffix(),
        }
    }
}

/// Top-level generator configuration.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GeneratorConfig {
    #[serde(default)]
    pub target: RustTargetConfig,
    #[serde(default)]
    pub behavior: GenerationBehavior,
    #[serde(default)]
    pub diagnostics: DiagnosticConfig,
    #[serde(default)]
    pub formatting: FormattingConfig,
    #[serde(default)]
    pub naming: NamingConfig,

    /// Explicit `#include <header>` → Rust translation map.
    ///
    /// A `<>`-form include is lowered to `include!("…")` **only** when an entry
    /// exists here; otherwise the lowering falls back to a TODO comment plus
    /// `W_PREPROCESSOR_DIRECTIVE_FALLBACK` (`docs/codegen-map.md` §3.9). Blind
    /// `include!(concat!(env!("OUT_DIR"), "/…"))` is forbidden in the MVP.
    #[serde(default)]
    pub include_map: std::collections::BTreeMap<String, IncludeTarget>,
}

/// Where an explicitly configured system include points in the generated Rust.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum IncludeTarget {
    /// Relative path substituted into `include!("…")` after escaping.
    Local {
        /// Path relative to the generated file.
        path: String,
    },
}

impl Default for GeneratorConfig {
    /// Defaults that guarantee maximum compatibility with `c-parser` v1.x output.
    /// The generator does not operate on C dialect or preprocessor modes —
    /// those are the parser's responsibility.
    fn default() -> Self {
        Self {
            target: RustTargetConfig {
                edition: RustEdition::Edition2021,
                profile: TargetProfile::Posix64,
            },
            behavior: GenerationBehavior {
                allow_unsupported: false,
                unsupported_policy: UnsupportedPolicy::TodoComment,
                embed_diagnostics_as_comments: false,
                unsafe_strategy: UnsafeStrategy::Strict,
                overflow_strategy: OverflowStrategy::RustDefault,
                visibility: Visibility::Pub,
                ast_errors_fail_on_error: false,
                preprocessor_translation: true,
            },
            diagnostics: DiagnosticConfig {
                fail_on_warning: false,
                max_diagnostics: 1000,
            },
            formatting: FormattingConfig {
                run_rustfmt: false,
                indent_width: 4,
                max_width: 100,
            },
            naming: NamingConfig {
                preserve_c_names: true,
                keyword_suffix: "_".to_string(),
            },
            include_map: std::collections::BTreeMap::new(),
        }
    }
}

// --- Default helpers ---

fn default_max_diagnostics() -> usize {
    1000
}

fn default_indent_width() -> usize {
    4
}

fn default_max_width() -> usize {
    100
}

fn default_preserve_c_names() -> bool {
    true
}

fn default_keyword_suffix() -> String {
    "_".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unit test: `GeneratorConfig::default()` must match all documented defaults.
    #[test]
    fn default_config_all_fields() {
        let cfg = GeneratorConfig::default();

        // Target
        assert!(matches!(cfg.target.edition, RustEdition::Edition2021));
        assert!(matches!(cfg.target.profile, TargetProfile::Posix64));

        // Behavior
        assert!(!cfg.behavior.allow_unsupported);
        assert!(matches!(
            cfg.behavior.unsupported_policy,
            UnsupportedPolicy::TodoComment
        ));
        assert!(!cfg.behavior.embed_diagnostics_as_comments);
        assert!(matches!(
            cfg.behavior.unsafe_strategy,
            UnsafeStrategy::Strict
        ));
        assert!(matches!(
            cfg.behavior.overflow_strategy,
            OverflowStrategy::RustDefault
        ));
        assert!(matches!(cfg.behavior.visibility, Visibility::Pub));
        assert!(!cfg.behavior.ast_errors_fail_on_error);
        assert!(cfg.behavior.preprocessor_translation);

        // Diagnostics
        assert!(!cfg.diagnostics.fail_on_warning);
        assert_eq!(cfg.diagnostics.max_diagnostics, 1000);

        // Formatting
        assert!(!cfg.formatting.run_rustfmt);
        assert_eq!(cfg.formatting.indent_width, 4);
        assert_eq!(cfg.formatting.max_width, 100);

        // Naming
        assert!(cfg.naming.preserve_c_names);
        assert_eq!(cfg.naming.keyword_suffix, "_");

        // Preprocessor
        assert!(cfg.include_map.is_empty());
    }

    #[test]
    fn empty_json_collapse_to_defaults() {
        let json = "{}";
        let cfg: GeneratorConfig = serde_json::from_str(json).unwrap();
        let defaults = GeneratorConfig::default();
        assert_eq!(
            serde_json::to_value(&cfg).unwrap(),
            serde_json::to_value(&defaults).unwrap()
        );
    }

    #[test]
    fn partial_json_preserves_defaults_for_missing_fields() {
        let json = r#"{"target": {"edition": "edition2024"}}"#;
        let cfg: GeneratorConfig = serde_json::from_str(json).unwrap();
        assert!(matches!(cfg.target.edition, RustEdition::Edition2024));
        assert!(matches!(cfg.target.profile, TargetProfile::Posix64));
        assert!(!cfg.behavior.allow_unsupported);
        assert_eq!(cfg.diagnostics.max_diagnostics, 1000);
    }
}
