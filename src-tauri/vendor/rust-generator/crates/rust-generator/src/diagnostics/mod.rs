//! Diagnostic code constants.
//!
//! These are the machine-readable `Diagnostic.code` values used across the
//! crate. Open codes are listed in `docs/diagnostics.md` §9.1.
//!
//! `collector` is the collection side of the subsystem: it enforces
//! `diagnostics.max_diagnostics` and appends the terminal
//! `I_DIAGNOSTICS_TRUNCATED` entry (`docs/diagnostics.md` §8).

pub mod collector;

/// Schema validation: unknown node `kind` in AST.
pub const E_UNKNOWN_NODE_KIND: &str = "E_UNKNOWN_NODE_KIND";

/// Schema validation: unsupported construct (feature not yet implemented).
pub const W_UNSUPPORTED_CONSTRUCT: &str = "W_UNSUPPORTED_CONSTRUCT";

/// Schema validation: unknown (unrecognised) node `kind`.
pub const W_UNKNOWN_NODE_KIND: &str = "W_UNKNOWN_NODE_KIND";

/// Preprocessor directive could not be translated (fallback).
pub const W_PREPROCESSOR_DIRECTIVE_FALLBACK: &str = "W_PREPROCESSOR_DIRECTIVE_FALLBACK";

/// Invalid char literal (lossy / multi-byte narrow char without wide prefix).
pub const W_UNSUPPORTED_CHAR_LITERAL: &str = "W_UNSUPPORTED_CHAR_LITERAL";

/// Lossy UTF-8 in a string literal.
pub const W_STRING_LITERAL_LOSSY_UTF8: &str = "W_STRING_LITERAL_LOSSY_UTF8";

/// Invalid configuration value (from env layer).
pub const W_CONFIG_INVALID_ENV: &str = "W_CONFIG_INVALID_ENV";

/// Unknown key in TOML config.
pub const W_CONFIG_UNKNOWN_KEY: &str = "W_CONFIG_UNKNOWN_KEY";

/// C-parser error codes (passthrough from `ast.errors[]`).
pub const E_C_PARSER_SYNTAX: &str = "E_C_PARSER_SYNTAX";
pub const E_C_PARSER_SEMANTIC: &str = "E_C_PARSER_SEMANTIC";
pub const W_C_PARSER_STYLE: &str = "W_C_PARSER_STYLE";

/// `restrict` qualifier dropped: Rust raw pointers have no `restrict`
/// equivalent (info, ТЗ §13.8).
pub const I_RESTRICT_IGNORED: &str = "I_RESTRICT_IGNORED";

/// Anonymous `struct`/`union`/`enum` received a generated name
/// (`AnonStructN` / `AnonUnionN` / `AnonEnumN`) — info, docs/diagnostics.md §4.3.
pub const I_ANON_TYPE_GENERATED: &str = "I_ANON_TYPE_GENERATED";

/// A C escape that is invalid in Rust (`\a`, `\v`, `\?`) was converted to the
/// Rust equivalent (`\a` → `\u{07}`, `\v` → `\u{0B}`, `\?` → `?`) — info,
/// `docs/diagnostics.md` §4.3.
pub const I_STRING_ESCAPE_CONVERTED: &str = "I_STRING_ESCAPE_CONVERTED";

/// `StringContext` could not be resolved from the parent node and the emitter
/// fell back to `c"..."` — info, `docs/diagnostics.md` §4.3.
pub const I_STRING_CONTEXT_ASSUMED: &str = "I_STRING_CONTEXT_ASSUMED";

/// Internal: panic caught at FFI boundary.
pub const E_INTERNAL_PANIC: &str = "E_INTERNAL_PANIC";

/// Invalid argument passed to FFI function.
pub const E_INVALID_ARGUMENT: &str = "E_INVALID_ARGUMENT";

/// Invalid UTF-8 in FFI input.
pub const E_INVALID_UTF8: &str = "E_INVALID_UTF8";

/// Invalid configuration JSON.
pub const E_INVALID_CONFIG: &str = "E_INVALID_CONFIG";

/// AST version major mismatch (fatal, generation stops).
pub const E_AST_VERSION_MISMATCH: &str = "E_AST_VERSION_MISMATCH";

/// AST version minor mismatch (informational, generation continues).
/// Info-level code: the `I_` prefix is mandated by `docs/diagnostics.md` §4.3.
pub const I_MINOR_VERSION_MISMATCH: &str = "I_MINOR_VERSION_MISMATCH";

/// AST language not supported by this generator.
pub const E_UNSUPPORTED_LANGUAGE: &str = "E_UNSUPPORTED_LANGUAGE";

/// JSON schema validation error during generation.
pub const E_SCHEMA_VALIDATION: &str = "E_SCHEMA_VALIDATION";

/// JSON deserialization error during generation.
pub const E_DESERIALIZATION: &str = "E_DESERIALIZATION";

/// AST errors present and ast_errors_fail_on_error is true.
pub const E_AST_ERRORS_FAILED: &str = "E_AST_ERRORS_FAILED";

/// `switch` with fallthrough translated to the `'sw: loop` +
/// `if __sw == C` chain (info, ТЗ §13.12, docs/codegen-map.md §3.6).
pub const I_SWITCH_FALLTHROUGH_TRANSLATED: &str = "I_SWITCH_FALLTHROUGH_TRANSLATED";

/// `goto` / labels translated to the function-local `__state` state machine
/// (info, ТЗ §13.13, docs/codegen-map.md §3.6).
pub const I_GOTO_TRANSLATED_STATE_MACHINE: &str = "I_GOTO_TRANSLATED_STATE_MACHINE";

/// Signed integer arithmetic where C overflow UB and Rust panic / wrap
/// semantics diverge (warning, docs/diagnostics.md, ТЗ §13.7).
pub const W_SEMANTIC_LOSS_SIGNED_OVERFLOW: &str = "W_SEMANTIC_LOSS_SIGNED_OVERFLOW";

/// Diagnostics were truncated at `diagnostics.max_diagnostics` — the terminal
/// entry appended by `collector::DiagnosticCollector` (info,
/// `docs/diagnostics.md` §4.3 / §8).
pub const I_DIAGNOSTICS_TRUNCATED: &str = "I_DIAGNOSTICS_TRUNCATED";

/// A C identifier collided with a Rust keyword and got the configured
/// keyword suffix (`match` → `match_`) — info, docs/diagnostics.md
/// (formerly `W_KEYWORD_RENAMED`).
pub const I_KEYWORD_RENAMED: &str = "I_KEYWORD_RENAMED";
