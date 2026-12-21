//! Task 6.1 — `ErrorNode` lowering (ТЗ §13.17, `docs/codegen-map.md` §3.10,
//! `docs/diagnostics.md` §4.4).
//!
//! Snapshot tests through the full public pipeline:
//! - `error_node_children_skipped` — an `ErrorNode` contributes a pass-through
//!   diagnostic and (when configured) one comment; its `children` are never
//!   walked, so the struct hanging off it produces no code.
//! - `error_node_unreferenced_entry` — an `ast.errors[]` entry no `ErrorNode`
//!   references is still passed through, with `node_kind: None`.
//! - `error_node_fail_on_error` — with `ast_errors_fail_on_error` an upstream
//!   `error` entry is fatal (`AstErrorsFailed`).
//! - severity pass-through: `error` is downgraded to `Warning` + the mandated
//!   hint, `warning` / `note` keep their level.

use rust_generator::error::Severity;
use rust_generator::{
    create_generator, GenerateError, GenerateInput, GenerateResult, GenerationStatus,
    GeneratorConfig,
};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn generate_with(config: &GeneratorConfig, ast_json: &str) -> GenerateResult {
    create_generator(config.clone())
        .generate(GenerateInput {
            ast_json,
            config: config.clone(),
        })
        .expect("pipeline must not error")
}

/// Comments on, fail-on-error off: the pass-through mode of §4.4.
fn embed_config() -> GeneratorConfig {
    let mut cfg = GeneratorConfig::default();
    cfg.behavior.embed_diagnostics_as_comments = true;
    cfg.behavior.ast_errors_fail_on_error = false;
    cfg
}

/// `ErrorNode` (error_index 0) with a `StructDeclaration` child that must not
/// be lowered, plus a second `ErrorNode` (warning) with its own child.
const ERROR_NODE_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 200, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1,2], "data": null },
        { "kind": "ErrorNode", "span": {"start":10,"end":20}, "children": [3],
          "data": { "type": "ErrorNode", "error_index": 0 } },
        { "kind": "ErrorNode", "span": {"start":40,"end":50}, "children": [4],
          "data": { "type": "ErrorNode", "error_index": 1 } },
        { "kind": "StructDeclaration", "span": {"start":20,"end":30}, "children": [],
          "data": { "type": "StructDef", "name": "NeverLowered" } },
        { "kind": "StructDeclaration", "span": {"start":50,"end":60}, "children": [],
          "data": { "type": "StructDef", "name": "AlsoNeverLowered" } }
    ],
    "errors": [
        { "code": "E_SYNTAX_EXPECTED_SEMICOLON", "message": "expected ';' before '}'",
          "span": {"start":10,"end":20}, "severity": "error" },
        { "code": "W_IMPLICIT_FUNCTION_DECLARATION", "message": "implicit function declaration",
          "span": {"start":40,"end":50}, "severity": "warning" }
    ]
}"#;

/// One referenced entry and one that no `ErrorNode` points at.
const UNREFERENCED_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 200, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":30}, "children": [1], "data": null },
        { "kind": "ErrorNode", "span": {"start":10,"end":20}, "children": [],
          "data": { "type": "ErrorNode", "error_index": 0 } }
    ],
    "errors": [
        { "code": "E_SYNTAX_UNEXPECTED_TOKEN", "message": "unexpected token '}' at EOF",
          "span": {"start":10,"end":20}, "severity": "warning" },
        { "code": "W_UNUSED_VARIABLE", "message": "unused variable 'x'",
          "span": {"start":100,"end":101}, "severity": "note" }
    ]
}"#;

// ---------------------------------------------------------------------------
// error_node_children_skipped
// ---------------------------------------------------------------------------

#[test]
fn error_node_children_skipped() {
    let result = generate_with(&embed_config(), ERROR_NODE_AST);

    // Only the two comments: neither child struct produced any code.
    assert_eq!(
        result.code,
        "// ERROR: expected ';' before '}'\n\n\
         // WARNING: implicit function declaration\n",
        "children of an ErrorNode are never lowered"
    );

    assert_eq!(result.status, GenerationStatus::Partial);
    assert_eq!(result.diagnostics.len(), 2, "one diagnostic per ErrorNode");

    // Upstream `error` → downgraded `Warning` + the mandated hint.
    let downgraded = &result.diagnostics[0];
    assert_eq!(downgraded.severity, Severity::Warning);
    assert_eq!(downgraded.code, "E_SYNTAX_EXPECTED_SEMICOLON");
    assert_eq!(downgraded.message, "expected ';' before '}'");
    assert_eq!(downgraded.source.as_deref(), Some("c-parser"));
    assert_eq!(downgraded.node_kind.as_deref(), Some("ErrorNode"));
    assert_eq!(
        downgraded.hint.as_deref(),
        Some("Upstream severity was 'error'; downgraded due to ast_errors_fail_on_error=false.")
    );
    // The span is the ErrorNode's own, not the entry's.
    assert_eq!(
        downgraded.span,
        Some(rust_generator::error::Span { start: 10, end: 20 })
    );

    // `warning` passes through unchanged: no hint.
    let warning = &result.diagnostics[1];
    assert_eq!(warning.severity, Severity::Warning);
    assert_eq!(warning.code, "W_IMPLICIT_FUNCTION_DECLARATION");
    assert_eq!(warning.hint, None);
    assert_eq!(warning.source.as_deref(), Some("c-parser"));
    assert_eq!(warning.node_kind.as_deref(), Some("ErrorNode"));
    assert_eq!(
        warning.span,
        Some(rust_generator::error::Span { start: 40, end: 50 })
    );
}

/// Without `embed_diagnostics_as_comments` the diagnostics stay in
/// `GenerateResult::diagnostics` and the code is empty (§3.10).
#[test]
fn error_node_without_comment() {
    let result = generate_with(&GeneratorConfig::default(), ERROR_NODE_AST);

    assert_eq!(result.code, "", "no comment statement in the IR");
    assert_eq!(result.diagnostics.len(), 2);
}

// ---------------------------------------------------------------------------
// error_node_unreferenced_entry
// ---------------------------------------------------------------------------

#[test]
fn error_node_unreferenced_entry() {
    let result = generate_with(&embed_config(), UNREFERENCED_AST);

    assert_eq!(
        result.code, "// WARNING: unexpected token '}' at EOF\n",
        "only the referenced entry has node context to render a comment"
    );

    assert_eq!(result.diagnostics.len(), 2);

    let referenced = result
        .diagnostics
        .iter()
        .find(|d| d.node_kind.as_deref() == Some("ErrorNode"))
        .expect("the referenced entry keeps its node context");
    assert_eq!(
        referenced.span,
        Some(rust_generator::error::Span { start: 10, end: 20 })
    );

    // `note` keeps its severity and has no node context: node_kind is None and
    // the span comes from the entry itself.
    let orphan = result
        .diagnostics
        .iter()
        .find(|d| d.code == "W_UNUSED_VARIABLE")
        .expect("an unreferenced entry is still passed through");
    assert_eq!(orphan.severity, Severity::Note);
    assert_eq!(orphan.code, "W_UNUSED_VARIABLE");
    assert_eq!(orphan.node_kind, None);
    assert_eq!(orphan.hint, None);
    assert_eq!(orphan.source.as_deref(), Some("c-parser"));
    assert_eq!(
        orphan.span,
        Some(rust_generator::error::Span {
            start: 100,
            end: 101
        })
    );
}

// ---------------------------------------------------------------------------
// fail_on_error
// ---------------------------------------------------------------------------

#[test]
fn error_node_fail_on_error() {
    let mut cfg = embed_config();
    cfg.behavior.ast_errors_fail_on_error = true;

    let generator = create_generator(cfg.clone());
    let err = generator
        .generate(GenerateInput {
            ast_json: ERROR_NODE_AST,
            config: cfg,
        })
        .expect_err("an upstream error entry must be fatal when fail_on_error is on");

    assert!(
        matches!(err, GenerateError::AstErrorsFailed(_)),
        "got {err:?}"
    );
}
