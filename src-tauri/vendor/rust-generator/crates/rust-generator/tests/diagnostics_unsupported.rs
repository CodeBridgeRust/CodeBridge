//! Unsupported-construct policy and diagnostics collection
//! (`docs/diagnostics.md` §4.2, §5.1, §8; ТЗ §8, §9.1).
//!
//! Covers:
//! - `behavior.unsupported_policy`: `TodoComment` (default) / `CompileError` / `Skip`
//! - `diagnostics.max_diagnostics`: truncation + terminal `I_DIAGNOSTICS_TRUNCATED`
//! - `GenerationStatus::Error` is never produced in the `Ok` path

use rust_generator::diagnostics::{I_DIAGNOSTICS_TRUNCATED, W_UNSUPPORTED_CONSTRUCT};
use rust_generator::{
    create_generator, GenerateError, GenerateInput, GenerationStatus, GeneratorConfig, Severity,
};

// ===========================================================================
// Helpers
// ===========================================================================

/// A `kind` the schema knows but the C lowering branch has no rule for: at
/// translation-unit level it goes through `unsupported_policy`.
const UNSUPPORTED_KIND: &str = "GotoStatement";

/// AST JSON: `TranslationUnit` (root, index 0) with `children` — one node per
/// entry, in document order. Every node is structural (`data: null`).
fn tu_ast(kinds: &[&str]) -> String {
    let mut nodes = vec![serde_json::json!({
        "kind": "TranslationUnit",
        "span": { "start": 0, "end": 100 },
        "children": (1..=kinds.len()).collect::<Vec<usize>>(),
        "data": null,
    })];
    for (i, kind) in kinds.iter().enumerate() {
        nodes.push(serde_json::json!({
            "kind": kind,
            "span": { "start": 100 + i, "end": 101 + i },
            "children": [],
            "data": null,
        }));
    }
    serde_json::json!({
        "version": "1.0",
        "language": "c",
        "source_length": 100_000,
        "root": 0,
        "nodes": nodes,
        "errors": [],
    })
    .to_string()
}

fn generate(ast_json: &str, config: GeneratorConfig) -> rust_generator::GenerateResult {
    let generator = create_generator(config.clone());
    generator
        .generate(GenerateInput { ast_json, config })
        .expect("warning-only runs must reach the emitter, not Err")
}

fn warnings(result: &rust_generator::GenerateResult) -> Vec<&rust_generator::Diagnostic> {
    result
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .collect()
}

// ===========================================================================
// DoD: 1500 warnings with the default cap → 1000 kept + I_DIAGNOSTICS_TRUNCATED
// ===========================================================================

#[test]
fn truncates_at_default_cap_and_appends_terminal_entry() {
    let ast = tu_ast(&[UNSUPPORTED_KIND; 1500]);
    let result = generate(&ast, GeneratorConfig::default());

    assert_eq!(result.status, GenerationStatus::Partial);
    assert_eq!(result.diagnostics.len(), 1001, "1000 kept + 1 terminal");

    // The first `max_diagnostics` entries are the warnings, in order.
    let kept = &result.diagnostics[..1000];
    assert!(kept.iter().all(|d| d.severity == Severity::Warning));
    assert!(kept.iter().all(|d| d.code == W_UNSUPPORTED_CONSTRUCT));
    assert!(kept
        .iter()
        .all(|d| d.node_kind.as_deref() == Some(UNSUPPORTED_KIND)));

    // The truncation entry is the last one (`docs/diagnostics.md` §8).
    let terminal = result.diagnostics.last().unwrap();
    assert_eq!(terminal.code, I_DIAGNOSTICS_TRUNCATED);
    assert_eq!(terminal.severity, Severity::Info);
    assert_eq!(
        terminal.message,
        "diagnostics truncated at 1000; increase diagnostics.max_diagnostics to see more"
    );
    assert!(terminal.span.is_none() && terminal.node_kind.is_none() && terminal.source.is_none());

    // Dropped entries are gone: the kept ones are nodes 0..=999 by span, and
    // node 1000 (the first dropped one) is absent.
    assert_eq!(kept[0].span.as_ref().unwrap().start, 100);
    assert_eq!(kept[999].span.as_ref().unwrap().start, 1099);
    assert!(!result
        .diagnostics
        .iter()
        .any(|d| d.span.as_ref().is_some_and(|s| s.start == 1100)));
}

/// The terminal entry is `Info`, so it never changes `GenerationStatus`
/// (`docs/diagnostics.md` §2.2): a truncated run is still `Partial`.
#[test]
fn truncation_does_not_change_status() {
    let ast = tu_ast(&[UNSUPPORTED_KIND; 1500]);
    let result = generate(&ast, GeneratorConfig::default());
    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(result.metadata.partial);
}

// ===========================================================================
// `max_diagnostics`
// ===========================================================================

#[test]
fn zero_max_diagnostics_is_unlimited() {
    let mut config = GeneratorConfig::default();
    config.diagnostics.max_diagnostics = 0;

    let ast = tu_ast(&[UNSUPPORTED_KIND; 1500]);
    let result = generate(&ast, config);

    assert_eq!(result.diagnostics.len(), 1500);
    assert!(!result
        .diagnostics
        .iter()
        .any(|d| d.code == I_DIAGNOSTICS_TRUNCATED));
}

#[test]
fn truncates_at_custom_cap() {
    let mut config = GeneratorConfig::default();
    config.diagnostics.max_diagnostics = 10;

    let ast = tu_ast(&[UNSUPPORTED_KIND; 15]);
    let result = generate(&ast, config);

    assert_eq!(result.diagnostics.len(), 11);
    assert_eq!(warnings(&result).len(), 10);
    assert_eq!(
        result.diagnostics.last().unwrap().code,
        I_DIAGNOSTICS_TRUNCATED
    );
}

#[test]
fn under_cap_has_no_truncation_entry() {
    let ast = tu_ast(&[UNSUPPORTED_KIND; 3]);
    let result = generate(&ast, GeneratorConfig::default());

    assert_eq!(result.diagnostics.len(), 3);
    assert!(!result
        .diagnostics
        .iter()
        .any(|d| d.code == I_DIAGNOSTICS_TRUNCATED));
}

// ===========================================================================
// `unsupported_policy`
// ===========================================================================

#[test]
fn default_policy_is_todo_comment() {
    assert!(matches!(
        GeneratorConfig::default().behavior.unsupported_policy,
        rust_generator::UnsupportedPolicy::TodoComment
    ));

    let ast = tu_ast(&[UNSUPPORTED_KIND]);
    let result = generate(&ast, GeneratorConfig::default());

    assert!(result
        .code
        .contains(&format!("// TODO: unsupported {UNSUPPORTED_KIND}")));
    assert_eq!(result.status, GenerationStatus::Partial);
    assert_eq!(warnings(&result).len(), 1);
    let diag = warnings(&result)[0];
    assert_eq!(diag.code, W_UNSUPPORTED_CONSTRUCT);
    assert_eq!(diag.node_kind.as_deref(), Some(UNSUPPORTED_KIND));
    assert!(diag.span.is_some(), "per-node diagnostics carry the span");
}

#[test]
fn compile_error_policy() {
    let mut config = GeneratorConfig::default();
    config.behavior.unsupported_policy = rust_generator::UnsupportedPolicy::CompileError;

    let ast = tu_ast(&[UNSUPPORTED_KIND]);
    let result = generate(&ast, config);

    assert!(result.code.contains(&format!(
        "compile_error!(\"unsupported construct: {UNSUPPORTED_KIND}\");"
    )));
    assert!(!result.code.contains("TODO"));
    assert_eq!(result.status, GenerationStatus::Partial);
    assert_eq!(warnings(&result).len(), 1);
}

#[test]
fn skip_policy_emits_nothing_but_still_warns() {
    let mut config = GeneratorConfig::default();
    config.behavior.unsupported_policy = rust_generator::UnsupportedPolicy::Skip;

    let ast = tu_ast(&[UNSUPPORTED_KIND]);
    let result = generate(&ast, config);

    assert!(!result.code.contains("TODO"));
    assert!(!result.code.contains("compile_error!"));
    // `Skip` suppresses the output, not the diagnostic.
    assert_eq!(warnings(&result).len(), 1);
    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(result.metadata.partial);
}

// ===========================================================================
// `GenerationStatus` — `Error` is not produced in `Ok`
// ===========================================================================

#[test]
fn status_is_only_success_or_partial() {
    // Warning-only run → Partial.
    let result = generate(&tu_ast(&[UNSUPPORTED_KIND]), GeneratorConfig::default());
    assert_eq!(result.status, GenerationStatus::Partial);

    // Clean run → Success.
    let clean = generate(&tu_ast(&[]), GeneratorConfig::default());
    assert_eq!(clean.status, GenerationStatus::Success);

    // The MVP enum has exactly two variants: this match is exhaustive at compile
    // time, so `Status::Error` cannot exist in the `Ok` path.
    match clean.status {
        GenerationStatus::Success | GenerationStatus::Partial => {}
    }

    // Fatal input goes through `Err`, not `Ok(Status::Error)`.
    let json = tu_ast(&[]).replace("\"language\":\"c\"", "\"language\":\"cpp\"");
    let err = create_generator(GeneratorConfig::default()).generate(GenerateInput {
        ast_json: &json,
        config: GeneratorConfig::default(),
    });
    assert!(matches!(
        err,
        Err(GenerateError::UnsupportedLanguage { .. })
    ));
}

/// JSON contract: `status` is never `"error"` in the `Ok` path
/// (`docs/diagnostics.md` §7, §11.15).
#[test]
fn json_status_is_never_error_in_ok_path() {
    let result = generate(&tu_ast(&[UNSUPPORTED_KIND]), GeneratorConfig::default());
    let json = serde_json::to_string(&result).unwrap();
    assert!(json.contains("\"status\":\"partial\""), "{json}");
    assert!(!json.contains("\"status\":\"error\""), "{json}");

    let clean = generate(&tu_ast(&[]), GeneratorConfig::default());
    let json = serde_json::to_string(&clean).unwrap();
    assert!(json.contains("\"status\":\"success\""), "{json}");
    assert!(!json.contains("\"status\":\"error\""), "{json}");
}
