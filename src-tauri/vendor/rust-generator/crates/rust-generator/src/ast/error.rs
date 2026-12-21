//! `ast.errors[]` entries — the upstream parser's diagnostics array.
//!
//! Step-1 model only: the fields mirror `ast-schema.json` `$defs.Error`
//! (`code`, `message`, `span`, `severity`). `severity` stays the raw JSON
//! string here; the pass-through mapping to `crate::error::Severity` happens
//! in `mapping/sources/c/error_node.rs` (`docs/diagnostics.md` §4.4).

use serde::Deserialize;

use super::Span;
use crate::error::Severity;

/// One entry of the `errors` array.
#[derive(Debug, Clone, Deserialize)]
pub struct AstError {
    /// Stable machine-readable code of the upstream parser, e.g.
    /// `"E_SYNTAX_EXPECTED_SEMICOLON"`. Pass-through: not part of the
    /// generator's own code catalogue.
    #[serde(default)]
    pub code: String,

    #[serde(default)]
    pub message: String,

    #[serde(default)]
    pub span: Span,

    /// Raw severity string: `error` | `warning` | `note` | `info`.
    #[serde(default)]
    pub severity: String,
}

/// Map an upstream severity string to the generator's `Severity`.
///
/// Full parity with `c_parser::Severity` (`docs/diagnostics.md` §4.5); an
/// unrecognised value falls back to `Warning` so a pass-through diagnostic can
/// never be silently dropped.
pub fn severity_from_str(s: &str) -> Severity {
    match s {
        "error" => Severity::Error,
        "warning" => Severity::Warning,
        "note" => Severity::Note,
        "info" => Severity::Info,
        _ => Severity::Warning,
    }
}
