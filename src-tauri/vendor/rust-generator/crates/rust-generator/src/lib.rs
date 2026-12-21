//! # rust-generator
//!
//! Rust code generator: transforms C AST JSON (per `ast-schema.json` v1.0)
//! into Rust source code. This crate is the library component of the
//! `rust-generator` workspace — it provides a programmatic API that can be
//! used directly, embedded in `code-bridge`, or exposed via the FFI crate
//! (`rust-generator-ffi`).
//!
//! ## Quick start
//!
//! ```rust,no_run
//! use rust_generator::{create_generator, GenerateInput, GeneratorConfig, GeneratorPlugin};
//!
//! fn generate_rust(ast_json: &str) -> Result<String, Box<dyn std::error::Error>> {
//!     let generator = create_generator(GeneratorConfig::default());
//!     let result = generator.generate(GenerateInput {
//!         ast_json,
//!         config: GeneratorConfig::default(),
//!     })?;
//!     Ok(result.code)
//! }
//! ```
//!
//! Full working example: `examples/embed_into_rust.rs`.
//!
//! ## Architecture
//!
//! The crate exposes a single factory function `create_generator` that
//! returns `Box<dyn GeneratorPlugin>`. The trait defines the contract
//! for all generators (N×M compatibility via `supported_sources()`,
//! `target_language()`, `generate()`, `generate_to_writer()`).
//!
//! Internal modules (`mapping/sources/<lang>/`, `emitter/`, `deser/`) are
//! not part of the public API — consumers depend only on the types and
//! functions exported from the crate root.
//!
//! ## Modules
//!
//! - `config` — all configuration types (`GeneratorConfig`, `RustEdition`, …).
//! - `error` — all error and diagnostic types (`GenerateError`, `Diagnostic`, …).
//! - `diagnostics` — machine-readable diagnostic code constants.
//!
//! ## See also
//!
//! - `docs/generator-api.md` — full API contract.
//! - `docs/ast-compatibility.md` — N×M compatibility model.
//! - `docs/diagnostics.md` — diagnostic code catalogue.

use serde::{Deserialize, Serialize};
use std::borrow::Cow;

// Re-export configuration types.
pub mod config;
pub use config::*;

// Re-export error/diagnostic types.
pub mod error;
pub use error::*;

// Re-export diagnostic codes.
pub mod diagnostics;
pub use diagnostics::*;

use diagnostics::collector::DiagnosticCollector;

// AST model and deserialization.
pub mod ast;

// Input pipeline: parse, validate, and index AST JSON.
pub mod input;
pub use input::parse_and_validate;

// Mapping: source-language lowering traits, registry, and IR module.
pub mod mapping;

// Emitter: walks the lowered IR and streams Rust source (see §emitter/mod.rs).
pub mod emitter;

// Cross-cutting helpers: Rust string-literal escaping for preprocessor
// arguments (`docs/codegen-map.md` §3.14).
pub mod util;

// ---------------------------------------------------------------------------
// GenerateInput — the input to `generate`/`generate_to_writer`
// ---------------------------------------------------------------------------

/// Input to `GeneratorPlugin::generate` / `generate_to_writer`.
///
/// Does not own the `ast_json` buffer — the caller must keep it alive
/// for the duration of the call.
pub struct GenerateInput<'a> {
    /// AST JSON string. Must be valid UTF-8. May be invalid JSON —
    /// syntax/schema errors become `Err(GenerateError)` or `Ok(…Status: Error)`.
    pub ast_json: &'a str,
    /// Generator configuration (see §3.2 `generator-api.md`).
    pub config: GeneratorConfig,
}

// ---------------------------------------------------------------------------
// GenerateResult — the successful result of generation
// ---------------------------------------------------------------------------

/// Status of the generation run.
///
/// MVP scope (`docs/diagnostics.md` §2.2): `Ok` is only ever `Success` or
/// `Partial`. A fatal incompatibility never reaches `Ok` — it is returned as
/// `Err(GenerateError)`, so `Ok` ⇔ the code is usable and `Err` ⇔ there is no
/// code. `Status::Error` is reserved for post-MVP strict-mode checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GenerationStatus {
    /// No `Warning` (and no `Error`) diagnostic; all nodes supported.
    Success,
    /// At least one `Warning` diagnostic; code is still generated.
    Partial,
}

/// Metadata about a generation run.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GenerationMetadata {
    pub generator: String,
    pub version: String,
    pub target_language: String,
    pub source_language: String,
    pub ast_version: String,
    pub node_count: usize,
    pub partial: bool,
}

/// The result of a successful generation run.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GenerateResult {
    pub status: GenerationStatus,
    /// Generated Rust source code (empty string when `status = Error`).
    pub code: String,
    /// Structured diagnostics (never mixed with the code itself).
    pub diagnostics: Vec<Diagnostic>,
    /// Metadata about the run.
    pub metadata: GenerationMetadata,
}

// ---------------------------------------------------------------------------
// SourceSupport — N×M compatibility contract
// ---------------------------------------------------------------------------

/// Declaration of a generator's compatibility with one source language.
///
/// Each `SourceSupport` covers one source language and a range of AST
/// versions within a single major version branch.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceSupport {
    /// Source language identifier. Must match the `language` field in
    /// the AST JSON exactly (case-sensitive, no prefix matching).
    pub language: Cow<'static, str>,

    /// Minimum supported AST version (inclusive), semver-like `"MAJOR.MINOR")` string.
    pub min_ast_version: Cow<'static, str>,

    /// Maximum supported AST version (inclusive); `None` means open-ended.
    pub max_ast_version: Option<Cow<'static, str>>,
}

// ---------------------------------------------------------------------------
// GeneratorPlugin — the core trait
// ---------------------------------------------------------------------------

/// Trait implemented by all code generators.
///
/// A generator declares:
/// - `target_language()` — the language it produces (e.g. `"rust"`).
/// - `supported_sources()` — which AST source languages it can consume
///   and over what version range (the N×M contract).
/// - `generate()` / `generate_to_writer()` — the actual transformation.
///
/// All methods are `Send + Sync`-safe: a single instance may be called
/// from multiple threads concurrently (no mutable shared state).
pub trait GeneratorPlugin: Send + Sync {
    /// Returns the target language this generator produces.
    /// For this crate: `"rust"`.
    fn target_language(&self) -> &'static str;

    /// Returns the list of source languages and AST version ranges this
    /// generator accepts. For MVP — exactly one element:
    /// `SourceSupport { language: "c", min_ast_version: "1.0", max_ast_version: None }`.
    fn supported_sources(&self) -> &[SourceSupport];

    /// Full generation: parses AST JSON and produces Rust source code.
    ///
    /// Returns `Err` only for fatal errors:
    /// - incompatible AST version
    /// - unsupported source language
    /// - schema validation failure
    /// - internal panic (caught)
    /// - `AstErrorsFailed` when `ast_errors_fail_on_error = true`
    ///
    /// All syntactic issues and unsupported constructs end up in
    /// `GenerateResult::diagnostics`.
    fn generate(&self, input: GenerateInput<'_>) -> Result<GenerateResult, GenerateError>;

    /// Streaming variant: writes generated code into `writer` as it is emitted.
    ///
    /// The result is identical to `generate()` except that `code` in the
    /// returned `GenerateResult` is always an empty string. This avoids
    /// holding the entire generated code in memory for large ASTs.
    fn generate_to_writer(
        &self,
        input: GenerateInput<'_>,
        writer: &mut dyn std::io::Write,
    ) -> Result<GenerateResult, GenerateError>;
}

// ---------------------------------------------------------------------------
// Factory and convenience functions
// ---------------------------------------------------------------------------

/// Creates a new generator with the given configuration.
///
/// Returns `Box<dyn GeneratorPlugin>` — the exact object that is registered
/// in `code-bridge` (see §7 `generator-api.md`).
pub fn create_generator(_config: GeneratorConfig) -> Box<dyn GeneratorPlugin> {
    // TODO: Implement the actual generator on the next stage.
    // This will contain:
    //  - Deserialization of AST JSON → RawNode → NodeKind + NodeData
    //  - Lowering: mapping/sources/c/*
    //  - Emission: IR → Rust source
    Box::new(RustGenerator {})
}

/// Convenient free-standing wrapper with default config.
///
/// Equivalent to `create_generator(GeneratorConfig::default()).generate(input)`.
pub fn generate(input: GenerateInput<'_>) -> Result<GenerateResult, GenerateError> {
    let generator = create_generator(input.config.clone());
    generator.generate(input)
}

/// Validates AST JSON against `ast-schema.json` v1.0 and returns a summary.
///
/// Does not perform code generation — useful for pre-flight checks,
/// `code-bridge` matching, and CLI `validate` command.
///
/// Returns `Err(ValidationError)` on malformed JSON or structural mismatches.
/// Returns `Ok(AstInfo)` on success, including whether the AST is supported
/// by this generator.
pub fn validate_ast_json(json: &str) -> Result<AstInfo, ValidationError> {
    // Full input pipeline: schema validation, two-step deserialization,
    // domain validation (spans / child indices / error indices) and AstInfo
    // construction — identical to what `generate` runs internally.
    let parsed = crate::input::parse_and_validate(json).map_err(|e| match e {
        GenerateError::SchemaValidation(msg) => ValidationError::SchemaMismatch(msg),
        GenerateError::Deserialization(msg) => ValidationError::InvalidJson(msg),
        other => ValidationError::SchemaMismatch(other.to_string()),
    })?;

    let mut info = parsed.info;
    // `supported` is not an input-pipeline concern: compute it against this
    // generator's declared `supported_sources()` (N×M contract, §7.1).
    let gen = RustGenerator;
    info.supported = gen.supported_sources().iter().any(|s| {
        s.language == info.language
            && RustGenerator::ast_version_in_range(
                &info.version,
                s.min_ast_version.as_ref(),
                s.max_ast_version.as_deref(),
            )
    });
    Ok(info)
}

/// Returns metadata about the generator without parsing AST.
///
/// Used by `code-bridge` for pre-flight matching and by the CLI
/// `describe` command. Does not depend on any input AST.
pub fn describe(_config: &GeneratorConfig) -> DescribeInfo {
    // TODO: Populate supported_kinds from codegen-map on next stage.
    // For now, return a minimal metadata object.
    DescribeInfo {
        generator: "rust-generator".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        target_language: "rust".to_string(),
        supported_sources: vec![SourceSupport {
            language: Cow::Owned("c".to_string()),
            min_ast_version: Cow::Owned("1.0".to_string()),
            max_ast_version: None,
        }],
        supported_kinds: Vec::new(),
        limitations: vec![
            "Only C source language is supported (MVP scope)".to_string(),
            "Preprocessor translation: includes supported, defines/fallback to TODO".to_string(),
            "Char literals with lossy UTF-8 produce type-appropriate stubs".to_string(),
        ],
    }
}

// ---------------------------------------------------------------------------
// Internal placeholder: RustGenerator
// ---------------------------------------------------------------------------

/// Placeholder implementation of `GeneratorPlugin`.
///
/// All methods delegate to `todo!()` stubs — the real implementation
/// will be added in the next stage.
struct RustGenerator;

impl GeneratorPlugin for RustGenerator {
    fn target_language(&self) -> &'static str {
        "rust"
    }

    fn supported_sources(&self) -> &[SourceSupport] {
        // MVP: exactly one source support entry for C, AST 1.x.
        static SUPPORTED: [SourceSupport; 1] = [SourceSupport {
            language: Cow::Borrowed("c"),
            min_ast_version: Cow::Borrowed("1.0"),
            max_ast_version: None,
        }];
        &SUPPORTED
    }

    fn generate(&self, input: GenerateInput<'_>) -> Result<GenerateResult, GenerateError> {
        match self.lower_to_ir(&input) {
            LowerOutcome::Fatal(err) => Err(err),
            LowerOutcome::Early(result) => Ok(result),
            LowerOutcome::Lowered {
                parsed,
                ir,
                mut diagnostics,
            } => {
                let mut sink: Vec<u8> = Vec::new();
                crate::emitter::emit_module(&ir, &input.config, &mut sink)
                    .map_err(|e| GenerateError::Internal(format!("emitter I/O error: {e}")))?;
                let code = String::from_utf8_lossy(&sink).into_owned();
                Ok(Self::build_result_with_parsed(
                    &parsed,
                    &code,
                    &mut diagnostics,
                ))
            }
        }
    }

    fn generate_to_writer(
        &self,
        input: GenerateInput<'_>,
        writer: &mut dyn std::io::Write,
    ) -> Result<GenerateResult, GenerateError> {
        match self.lower_to_ir(&input) {
            LowerOutcome::Fatal(err) => Err(err),
            LowerOutcome::Early(result) => Ok(result),
            LowerOutcome::Lowered {
                parsed,
                ir,
                mut diagnostics,
            } => {
                crate::emitter::emit_module(&ir, &input.config, writer)
                    .map_err(|e| GenerateError::Internal(format!("emitter I/O error: {e}")))?;
                // Streaming variant: the generated code lives in `writer`, so the
                // returned `code` is empty but diagnostics/metadata are filled.
                Ok(Self::build_result_with_parsed(
                    &parsed,
                    "",
                    &mut diagnostics,
                ))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// RustGenerator — helper methods
// ---------------------------------------------------------------------------

/// Outcome of the shared parse → validate → lower pipeline (stages 1–6).
///
/// - `Fatal`  — a fatal `GenerateError` (bad version / language / internal).
/// - `Early`  — a fully-built `GenerateResult` produced by diagnostics-only
///   stages (deserialization / schema failures); no IR exists, so nothing is
///   emitted and `code` stays empty.
/// - `Lowered` — the parsed AST, its `IrModule`, and accumulated diagnostics;
///   the caller runs the emitter over the IR.
enum LowerOutcome {
    Fatal(GenerateError),
    Early(GenerateResult),
    Lowered {
        // Boxed: `ParsedAst` is the largest payload and the enum itself lives
        // on the stack in `lower_to_ir` (clippy::large_enum_variant).
        parsed: Box<crate::input::ParsedAst>,
        ir: crate::mapping::ir::IrModule,
        diagnostics: crate::diagnostics::collector::DiagnosticCollector,
    },
}

impl RustGenerator {
    /// Run stages 1–6: extract raw info, validate version/language, schema
    /// validate, select the lowering branch, and produce an `IrModule`.
    ///
    /// Shared by `generate` and `generate_to_writer`; the emitter stage is left
    /// to the callers so one can stream to a `writer` and the other to a `String`.
    fn lower_to_ir(&self, input: &GenerateInput<'_>) -> LowerOutcome {
        // Every diagnostic of the run goes through the collector, which enforces
        // `diagnostics.max_diagnostics` (`docs/diagnostics.md` §8).
        let mut collector = crate::diagnostics::collector::DiagnosticCollector::new(
            input.config.diagnostics.max_diagnostics,
        );

        // ---- Stage 1: Extract RawAstInfo from raw JSON ----
        let raw_info = match Self::extract_raw_ast_info(input.ast_json) {
            Ok(info) => info,
            Err(GenerateError::Deserialization(msg)) => {
                collector.push(Diagnostic {
                    severity: crate::error::Severity::Error,
                    code: diagnostics::E_DESERIALIZATION.to_string(),
                    message: msg,
                    span: None,
                    node_kind: None,
                    hint: Some("Verify the AST JSON is well-formed".into()),
                    source: None,
                });
                return LowerOutcome::Early(Self::build_result(
                    Self::borrow(input),
                    &mut collector,
                ));
            }
            Err(GenerateError::SchemaValidation(msg)) => {
                collector.push(Diagnostic {
                    severity: crate::error::Severity::Error,
                    code: diagnostics::E_SCHEMA_VALIDATION.to_string(),
                    message: msg,
                    span: None,
                    node_kind: None,
                    hint: Some("Check AST JSON against ast-schema.json v1.0".into()),
                    source: None,
                });
                return LowerOutcome::Early(Self::build_result(
                    Self::borrow(input),
                    &mut collector,
                ));
            }
            Err(e) => return LowerOutcome::Fatal(e),
        };

        // ---- Stage 2: Validate RawAstInfo non-empty ----
        if raw_info.version.is_none() || raw_info.version.as_ref().map_or(true, |v| v.is_empty()) {
            return LowerOutcome::Fatal(GenerateError::SchemaValidation(
                "AST 'version' is missing or empty".to_string(),
            ));
        }
        if raw_info.language.is_none() || raw_info.language.as_ref().map_or(true, |l| l.is_empty())
        {
            return LowerOutcome::Fatal(GenerateError::SchemaValidation(
                "AST 'language' is missing or empty".to_string(),
            ));
        }
        let language = raw_info.language.unwrap();

        // ---- Stage 3: Language ∈ supported_sources() ----
        let supported = self.supported_sources();
        if !supported.iter().any(|s| s.language == language) {
            return LowerOutcome::Fatal(GenerateError::UnsupportedLanguage {
                found: language,
                supported: supported.to_vec(),
            });
        }

        // ---- Stage 4: ast_version ∈ [min, max] ----
        let version = raw_info.version.unwrap();
        let mut in_range = false;
        for s in supported {
            if Self::ast_version_in_range(
                &version,
                s.min_ast_version.as_ref(),
                s.max_ast_version.as_deref(),
            ) {
                in_range = true;
                // Minor version mismatch → Info diagnostic, continue
                if Self::has_minor_mismatch(&version, s.min_ast_version.as_ref()) {
                    collector.push(Diagnostic {
                        severity: crate::error::Severity::Info,
                        code: diagnostics::I_MINOR_VERSION_MISMATCH.to_string(),
                        message: format!(
                            "AST minor version {} is outside the recommended range [{}..{}], generation may be incomplete",
                            version, s.min_ast_version,
                            s.max_ast_version.as_deref().unwrap_or("latest"),
                        ),
                        span: None,
                        node_kind: None,
                        hint: Some("Upgrade the parser to produce a matching AST version".into()),
                        source: None,
                    });
                }
                break;
            }
        }
        if !in_range {
            return LowerOutcome::Fatal(GenerateError::UnsupportedAstVersion {
                found: version,
                supported: supported.to_vec(),
            });
        }

        // ---- Stage 5: Schema validation + deserialization ----
        let parsed = match crate::input::parse_and_validate(input.ast_json) {
            Ok(p) => p,
            Err(GenerateError::SchemaValidation(msg)) => {
                collector.push(Diagnostic {
                    severity: crate::error::Severity::Error,
                    code: diagnostics::E_SCHEMA_VALIDATION.to_string(),
                    message: msg,
                    span: None,
                    node_kind: None,
                    hint: Some("Check AST JSON against ast-schema.json v1.0".into()),
                    source: None,
                });
                return LowerOutcome::Early(Self::build_result(
                    Self::borrow(input),
                    &mut collector,
                ));
            }
            Err(GenerateError::Deserialization(msg)) => {
                collector.push(Diagnostic {
                    severity: crate::error::Severity::Error,
                    code: diagnostics::E_DESERIALIZATION.to_string(),
                    message: msg,
                    span: None,
                    node_kind: None,
                    hint: Some("Verify the AST JSON is well-formed".into()),
                    source: None,
                });
                return LowerOutcome::Early(Self::build_result(
                    Self::borrow(input),
                    &mut collector,
                ));
            }
            Err(GenerateError::AstErrorsFailed(msg)) => {
                collector.push(Diagnostic {
                    severity: crate::error::Severity::Error,
                    code: diagnostics::E_AST_ERRORS_FAILED.to_string(),
                    message: msg,
                    span: None,
                    node_kind: None,
                    hint: Some(
                        "Set ast_errors_fail_on_error = false to continue generation".into(),
                    ),
                    source: None,
                });
                return LowerOutcome::Early(Self::build_result(
                    Self::borrow(input),
                    &mut collector,
                ));
            }
            Err(GenerateError::Internal(e)) => {
                return LowerOutcome::Fatal(GenerateError::Internal(e))
            }
            Err(e) => return LowerOutcome::Fatal(e),
        };

        // ---- Stage 6: Select lowering branch and run it ----
        let lowering = match crate::mapping::sources::select_lowering(&parsed.info.language) {
            Some(l) => l,
            None => {
                return LowerOutcome::Fatal(GenerateError::UnsupportedLanguage {
                    found: parsed.info.language.clone(),
                    supported: self.supported_sources().to_vec(),
                })
            }
        };

        let ir_module = match lowering.lower(&parsed, &input.config, &mut collector) {
            Ok(m) => m,
            // `AstErrorsFatal` keeps its own error variant so the caller can
            // still tell a fail-on-error run from an internal lowering bug.
            Err(e) => return LowerOutcome::Fatal(GenerateError::from(e)),
        };

        LowerOutcome::Lowered {
            parsed: Box::new(parsed),
            ir: ir_module,
            diagnostics: collector,
        }
    }

    /// Re-borrow a `GenerateInput` (its `ast_json` is `Copy`; config is cloned)
    /// so the pipeline can hand an owned input to `build_result`.
    fn borrow<'a>(input: &GenerateInput<'a>) -> GenerateInput<'a> {
        GenerateInput {
            ast_json: input.ast_json,
            config: input.config.clone(),
        }
    }

    /// Extract raw AST metadata (version, language) from the JSON string.
    ///
    /// Does NOT require valid JSON (uses lightweight parsing).
    fn extract_raw_ast_info(json: &str) -> Result<crate::input::RawAstInfo, GenerateError> {
        let value: serde_json::Value = serde_json::from_str(json)
            .map_err(|e| GenerateError::Deserialization(format!("Invalid JSON: {e}")))?;

        let obj = value.as_object().ok_or_else(|| {
            GenerateError::SchemaValidation("AST JSON root must be an object".to_string())
        })?;

        let version = obj
            .get("version")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let language = obj
            .get("language")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        Ok(crate::input::RawAstInfo { version, language })
    }

    /// Check if `version` falls within `[min_version, max_version]`.
    ///
    /// - Parsed as `MAJOR.MINOR` (semver-like, not full semver).
    /// - Major versions must match; minor is checked against range.
    fn ast_version_in_range(version: &str, min_version: &str, max_version: Option<&str>) -> bool {
        let parse = |v: &str| -> Option<(u64, u64)> {
            let parts: Vec<&str> = v.split('.').collect();
            if parts.len() != 2 {
                return None;
            }
            Some((parts[0].parse::<u64>().ok()?, parts[1].parse::<u64>().ok()?))
        };

        let (v_major, v_minor) = match parse(version) {
            Some(pair) => pair,
            None => return false,
        };
        let (min_major, min_minor) = match parse(min_version) {
            Some(pair) => pair,
            None => return false,
        };

        // Major versions must match
        if v_major != min_major {
            return false;
        }

        // Within range: v_minor >= min_minor, and optionally <= max
        let in_min = v_minor >= min_minor;
        let in_max = max_version.map_or(true, |max| {
            parse(max).is_some_and(|(_, max_minor)| v_minor <= max_minor)
        });
        in_min && in_max
    }

    /// Check if the minor version differs from the minimum supported minor.
    fn has_minor_mismatch(version: &str, min_version: &str) -> bool {
        let parse = |v: &str| -> Option<u64> { v.split('.').nth(1)?.parse().ok() };
        match (parse(version), parse(min_version)) {
            (Some(v_minor), Some(min_minor)) => v_minor != min_minor,
            _ => false,
        }
    }

    /// `docs/diagnostics.md` §2.2: a run that reached the emitter is `Success`
    /// when it has no `Warning`, `Partial` when it has one. An `Error`-severity
    /// diagnostic can only appear in `Ok` as a defense-in-depth leftover (a
    /// schema failure the pipeline continued past); such a run is reported as
    /// `Partial`, because `Status::Error` is not part of the MVP `Ok` contract.
    fn status_from(diagnostics: &[Diagnostic]) -> GenerationStatus {
        if diagnostics.iter().any(|d| {
            matches!(
                d.severity,
                crate::error::Severity::Warning | crate::error::Severity::Error
            )
        }) {
            GenerationStatus::Partial
        } else {
            GenerationStatus::Success
        }
    }

    /// Build `GenerateResult` from input + the collected diagnostics.
    fn build_result(
        input: GenerateInput<'_>,
        collector: &mut DiagnosticCollector,
    ) -> GenerateResult {
        let diagnostics = collector.finalize();
        let status = Self::status_from(&diagnostics);

        let raw_info = Self::extract_raw_ast_info(input.ast_json).unwrap_or_else(|_| {
            crate::input::RawAstInfo {
                version: Some("1.0".into()),
                language: Some("c".into()),
            }
        });

        let metadata = GenerationMetadata {
            generator: "rust-generator".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            target_language: "rust".into(),
            source_language: raw_info.language.unwrap_or_default(),
            ast_version: raw_info.version.unwrap_or_default(),
            node_count: 0,
            partial: status == GenerationStatus::Partial,
        };

        GenerateResult {
            status,
            code: String::new(),
            diagnostics,
            metadata,
        }
    }

    /// Build `GenerateResult` from a lowered AST + emitted code + diagnostics.
    fn build_result_with_parsed(
        parsed: &crate::input::ParsedAst,
        code: &str,
        collector: &mut DiagnosticCollector,
    ) -> GenerateResult {
        let diagnostics = collector.finalize();
        let status = Self::status_from(&diagnostics);

        let metadata = GenerationMetadata {
            generator: "rust-generator".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            target_language: "rust".into(),
            source_language: parsed.info.language.clone(),
            ast_version: parsed.info.version.clone(),
            node_count: parsed.info.node_count,
            partial: status == GenerationStatus::Partial,
        };

        GenerateResult {
            status,
            code: code.to_string(),
            diagnostics,
            metadata,
        }
    }
}
