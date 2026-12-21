//! Error and diagnostic types.

use serde::{Deserialize, Serialize};
use std::fmt;

// ---------------------------------------------------------------------------
// Severity
// ---------------------------------------------------------------------------

/// Diagnostic severity level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Note,
    Info,
}

// ---------------------------------------------------------------------------
// Span
// ---------------------------------------------------------------------------

/// A byte range `[start, end)` into the original source buffer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

// ---------------------------------------------------------------------------
// Diagnostic
// ---------------------------------------------------------------------------

/// A diagnostic produced during generation (non-fatal).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Origin of the diagnostic: `None` — the generator itself;
    /// `Some("c-parser")` — pass-through from `ast.errors[]`
    /// (`docs/diagnostics.md` §2.1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

// ---------------------------------------------------------------------------
// GenerateError — fatal errors returned via `Err(…)`
// ---------------------------------------------------------------------------

/// Fatal errors returned as `Result<GenerateResult, GenerateError>`.
#[derive(Debug)]
pub enum GenerateError {
    /// The AST version is not within any supported range.
    UnsupportedAstVersion {
        found: String,
        supported: Vec<crate::SourceSupport>,
    },
    /// The AST language is not supported by this generator.
    UnsupportedLanguage {
        found: String,
        supported: Vec<crate::SourceSupport>,
    },
    /// AST JSON does not conform to `ast-schema.json` v1.0.
    SchemaValidation(String),
    /// Internal deserialization error (should not happen on valid input).
    Deserialization(String),
    /// `ast_errors_fail_on_error = true` and `ast.errors` is non-empty.
    /// The `String` field contains a brief summary (count + first N codes).
    AstErrorsFailed(String),
    /// Unexpected internal failure (panics are caught and converted here).
    Internal(String),
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedAstVersion { found, .. } => {
                write!(f, "Unsupported AST version: {found}")
            }
            Self::UnsupportedLanguage { found, .. } => {
                write!(f, "Unsupported language: {found}")
            }
            Self::SchemaValidation(msg) => {
                write!(f, "Schema validation error: {msg}")
            }
            Self::Deserialization(msg) => {
                write!(f, "Deserialization error: {msg}")
            }
            Self::AstErrorsFailed(msg) => {
                write!(f, "AST errors failed: {msg}")
            }
            Self::Internal(msg) => {
                write!(f, "Internal error: {msg}")
            }
        }
    }
}

impl std::error::Error for GenerateError {}

// ---------------------------------------------------------------------------
// ValidationError — from `validate_ast_json`
// ---------------------------------------------------------------------------

/// Validation errors returned by `validate_ast_json`.
#[derive(Debug)]
pub enum ValidationError {
    /// The input is not valid JSON.
    InvalidJson(String),
    /// The JSON does not conform to `ast-schema.json` v1.0.
    SchemaMismatch(String),
    /// `(kind, data.type)` mismatch for the given node index.
    KindDataMismatch {
        node_index: usize,
        kind: String,
        data_type: String,
    },
    /// A child index in a `children` array is out of bounds.
    ChildIndexOutOfRange { node_index: usize, child: u32 },
    /// An `ErrorNode.error_index` points beyond `ast.errors`.
    ErrorIndexOutOfRange {
        node_index: usize,
        error_index: u32,
        errors_len: usize,
    },
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson(msg) => write!(f, "Invalid JSON: {msg}"),
            Self::SchemaMismatch(msg) => write!(f, "Schema mismatch: {msg}"),
            Self::KindDataMismatch {
                node_index,
                kind,
                data_type,
            } => write!(
                f,
                "Kind/data mismatch at node {node_index}: kind={kind}, data.type={data_type}"
            ),
            Self::ChildIndexOutOfRange { node_index, child } => {
                write!(
                    f,
                    "Child index out of range at node {node_index}: child index {child}"
                )
            }
            Self::ErrorIndexOutOfRange {
                node_index,
                error_index,
                errors_len,
            } => write!(
                f,
                "ErrorNode {node_index} references error_index={error_index} but ast.errors has {errors_len} entries"
            ),
        }
    }
}

impl std::error::Error for ValidationError {}

// ---------------------------------------------------------------------------
// AstInfo — returned by `validate_ast_json`
// ---------------------------------------------------------------------------

/// Parsed AST summary returned by `validate_ast_json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AstInfo {
    pub version: String,
    pub language: String,
    pub source_length: usize,
    pub node_count: usize,
    pub root: u32,
    pub error_count: usize,
    pub kind_counts: std::collections::BTreeMap<String, usize>,
    pub unknown_kinds: Vec<String>,
    /// Whether `language ∈ supported_sources()` and `version` is in range.
    pub supported: bool,
}

// ---------------------------------------------------------------------------
// DescribeInfo — returned by `describe`
// ---------------------------------------------------------------------------

/// Metadata about the generator (without parsing AST).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DescribeInfo {
    pub generator: String,
    pub version: String,
    pub target_language: String,
    pub supported_sources: Vec<crate::SourceSupport>,
    pub supported_kinds: Vec<String>,
    pub limitations: Vec<String>,
}
