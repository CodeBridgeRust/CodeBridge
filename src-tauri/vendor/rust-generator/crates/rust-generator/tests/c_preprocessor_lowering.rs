//! Task — `Preprocessor*` lowering (ТЗ §13.16, `docs/codegen-map.md` §3.9 /
//! §3.14, `docs/architecture.md` §7.5).
//!
//! Snapshot tests (AST JSON → emitted Rust) through the full public pipeline:
//! - `include_angle_fallback`   — `<stdio.h>` becomes a TODO comment, **never**
//!   `include!(concat!(env!("OUT_DIR"), "/stdio.h"))`.
//! - `include_quoted_local`     — `"x.h"` → `include!("x.h");`.
//! - `include_angle_mapped`     — `<>` translated only via `include_map`.
//! - `include_macro_fallback`   — a bare macro → fallback with `unresolved_macro`.
//! - `include_unbalanced_quotes_fallback`, `include_absolute_path_fallback`
//! - `include_escaped`          — control characters never reach the output raw.
//! - `define_const`, `define_const_string`, `define_macro_fallback`
//! - `undef_ignored`, `pragma_once`, `pragma_pack_fallback`, `line_ignored`,
//!   `error_compile_error`, `warning_diagnostic`
//! - `ifdef_simple`, `ifdef_else_split`, `if_1`, `elif_chain`,
//!   `if_complex_fallback`, `if_complex_fallback_keeps_items`,
//!   `endif_empty_argument`
//! - `fallback_hint_is_mandatory` — every fallback carries a non-empty `hint`.
//!
//! `pub const NAME: _ = value;` is the spec-mandated placeholder form
//! (`docs/codegen-map.md` §3.9); it parses but is not type-checked by `rustc`,
//! so the define fixtures assert text, not compilation. `include!("x.h")` is
//! likewise not compiled: the header file does not exist in the test crate.

use rust_generator::{
    create_generator, GenerateInput, GenerateResult, GenerationStatus, GeneratorConfig,
    IncludeTarget, Severity, W_PREPROCESSOR_DIRECTIVE_FALLBACK,
};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn generate(ast_json: &str) -> GenerateResult {
    generate_with(GeneratorConfig::default(), ast_json)
}

fn generate_with(config: GeneratorConfig, ast_json: &str) -> GenerateResult {
    create_generator(config.clone())
        .generate(GenerateInput { ast_json, config })
        .expect("pipeline must not error")
}

/// A `TranslationUnit` with one preprocessor node (`children` of the TU).
fn single_directive_ast(kind: &str, directive: &str, argument: &str) -> String {
    serde_json::json!({
        "version": "1.0", "language": "c", "source_length": 200, "root": 0,
        "nodes": [
            { "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1], "data": null },
            { "kind": kind, "span": {"start":0,"end":40}, "children": [],
              "data": { "type": "PreprocessorDirective",
                        "directive": directive, "argument": argument } }
        ],
        "errors": []
    })
    .to_string()
}

/// Fallback diagnostics: the code and the mandatory `hint`.
fn fallback_diag(result: &GenerateResult) -> &rust_generator::Diagnostic {
    let diag = result
        .diagnostics
        .iter()
        .find(|d| d.code == W_PREPROCESSOR_DIRECTIVE_FALLBACK)
        .expect("fallback must report W_PREPROCESSOR_DIRECTIVE_FALLBACK");
    let hint = diag.hint.as_deref().expect("hint is mandatory");
    assert!(!hint.is_empty(), "hint must not be empty: {diag:?}");
    diag
}

// ---------------------------------------------------------------------------
// `#include`
// ---------------------------------------------------------------------------

/// `#include <stdio.h>` — system header: fallback comment, no `OUT_DIR` guess.
#[test]
fn include_angle_fallback() {
    let result = generate(&single_directive_ast(
        "PreprocessorInclude",
        "include",
        "<stdio.h>",
    ));

    assert_eq!(
        result.code,
        "// TODO: system include <stdio.h> requires manual mapping to Rust FFI bindings\n"
    );
    assert!(
        !result.code.contains("include!("),
        "system include must not become `include!` in the MVP: {}",
        result.code
    );
    assert!(
        !result.code.contains("OUT_DIR"),
        "no blind `env!(\"OUT_DIR\")` mapping: {}",
        result.code
    );
    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(
        fallback_diag(&result)
            .hint
            .as_deref()
            .unwrap()
            .contains("unsupported_include_form"),
        "hint must name the reason: {:?}",
        result.diagnostics
    );
}

/// `#include "local.h"` — relative quoted path: `include!("local.h");`.
#[test]
fn include_quoted_local() {
    let result = generate(&single_directive_ast(
        "PreprocessorInclude",
        "include",
        "\"local.h\"",
    ));

    assert_eq!(result.code, "include!(\"local.h\");\n");
    assert_eq!(result.status, GenerationStatus::Success);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
}

/// `#include <stdio.h>` with an explicit `include_map` entry: translated, with
/// the configured path escaped.
#[test]
fn include_angle_mapped() {
    let mut config = GeneratorConfig::default();
    config.include_map.insert(
        "stdio.h".to_string(),
        IncludeTarget::Local {
            path: "bindings/stdio.h".to_string(),
        },
    );

    let result = generate_with(
        config,
        &single_directive_ast("PreprocessorInclude", "include", "<stdio.h>"),
    );

    assert_eq!(result.code, "include!(\"bindings/stdio.h\");\n");
    assert_eq!(result.status, GenerationStatus::Success);
}

/// `#include HEADER_MACRO` — unexpanded macro: fallback with `unresolved_macro`.
#[test]
fn include_macro_fallback() {
    let result = generate(&single_directive_ast(
        "PreprocessorInclude",
        "include",
        "HEADER_MACRO",
    ));

    assert_eq!(
        result.code,
        "// TODO: cannot translate #include HEADER_MACRO\n"
    );
    assert_eq!(result.status, GenerationStatus::Partial);
    let diag = fallback_diag(&result);
    let hint = diag.hint.as_deref().unwrap();
    assert!(hint.contains("unresolved_macro"), "hint: {hint}");
    assert!(
        hint.contains("#include HEADER_MACRO"),
        "hint must quote the original directive: {hint}"
    );
}

/// `#include "a" "b.h"` — multiple unrelated quotes: `unbalanced_quotes`.
#[test]
fn include_unbalanced_quotes_fallback() {
    let result = generate(&single_directive_ast(
        "PreprocessorInclude",
        "include",
        "\"a\" \"b.h\"",
    ));

    assert!(
        result
            .code
            .starts_with("// TODO: cannot translate #include "),
        "{}",
        result.code
    );
    assert!(
        fallback_diag(&result)
            .hint
            .as_deref()
            .unwrap()
            .contains("unbalanced_quotes"),
        "{:?}",
        result.diagnostics
    );
}

/// An absolute path is not relative to the generated file: fallback.
#[test]
fn include_absolute_path_fallback() {
    let result = generate(&single_directive_ast(
        "PreprocessorInclude",
        "include",
        "\"/abs/x.h\"",
    ));

    assert_eq!(
        result.code,
        "// TODO: cannot translate #include \"/abs/x.h\"\n"
    );
    assert!(
        fallback_diag(&result)
            .hint
            .as_deref()
            .unwrap()
            .contains("non_encodable_argument"),
        "{:?}",
        result.diagnostics
    );
}

/// Escaping is mandatory: `\` and `"` reach the literal escaped, and a control
/// character in the argument can never split the output line.
#[test]
fn include_escaped() {
    // C source: `#include "a\b.h"` — argument holds a real backslash.
    let result = generate(&single_directive_ast(
        "PreprocessorInclude",
        "include",
        "\"a\\b.h\"",
    ));
    assert_eq!(result.code, "include!(\"a\\\\b.h\");\n");

    // A newline inside the path: not `include!`-safe, and the fallback comment
    // stays a single line because the control char became a `\n` escape.
    let result = generate(&single_directive_ast(
        "PreprocessorInclude",
        "include",
        "\"a\nb.h\"",
    ));
    assert_eq!(
        result.code, "// TODO: cannot translate #include \"a\\nb.h\"\n",
        "the newline must not split the comment"
    );
    assert_eq!(result.code.lines().count(), 1);
}

// ---------------------------------------------------------------------------
// `#define` / `#undef`
// ---------------------------------------------------------------------------

/// `#define MAX 100`, `#define MASK 0x1F` (verbatim), `#define OLDMAC 0777`
/// (C octal → decimal), `#define SUFFIXED 42UL` (suffix dropped).
#[test]
fn define_const() {
    let ast = serde_json::json!({
        "version": "1.0", "language": "c", "source_length": 200, "root": 0,
        "nodes": [
            { "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1,2,3,4], "data": null },
            { "kind": "PreprocessorDefine", "span": {"start":0,"end":14}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "define", "argument": "MAX 100" } },
            { "kind": "PreprocessorDefine", "span": {"start":15,"end":31}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "define", "argument": "MASK 0x1F" } },
            { "kind": "PreprocessorDefine", "span": {"start":32,"end":48}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "define", "argument": "OLDMAC 0777" } },
            { "kind": "PreprocessorDefine", "span": {"start":49,"end":60}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "define", "argument": "SUFFIXED 42UL" } }
        ],
        "errors": []
    })
    .to_string();

    let result = generate(&ast);
    assert_eq!(
        result.code,
        "pub const MAX: _ = 100;\n\n\
         pub const MASK: _ = 0x1F;\n\n\
         pub const OLDMAC: _ = 511;\n\n\
         pub const SUFFIXED: _ = 42;\n"
    );
    assert_eq!(result.status, GenerationStatus::Success);
}

/// `#define TEXT "a\"b"` — string body, escaped into a Rust literal.
#[test]
fn define_const_string() {
    let result = generate(&single_directive_ast(
        "PreprocessorDefine",
        "define",
        "TEXT \"a\\\"b\"",
    ));

    // The C body `"a\"b"` (a backslash-escaped quote) becomes the Rust literal
    // `"a\\\"b"` — same value, valid Rust.
    assert_eq!(result.code, "pub const TEXT: _ = \"a\\\\\\\"b\";\n");
    assert_eq!(result.status, GenerationStatus::Success);
}

/// Functional / variadic / stringify / paste macros have no constant to emit.
#[test]
fn define_macro_fallback() {
    for argument in [
        "MAX(a, b) ((a) > (b) ? (a) : (b))",
        "VARADIC(...) __VA_ARGS__",
        "STR(x) #x",
        "PASTE(a, b) a ## b",
        "NOTHING",
        "EXPR 1 + 2",
    ] {
        let result = generate(&single_directive_ast(
            "PreprocessorDefine",
            "define",
            argument,
        ));
        assert_eq!(
            result.code,
            format!("// TODO: cannot translate #define {}\n", argument),
            "fallback for `{argument}`"
        );
        assert_eq!(result.status, GenerationStatus::Partial);
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == W_PREPROCESSOR_DIRECTIVE_FALLBACK),
            "{argument}"
        );
    }
}

/// `#undef MAX` — no Rust equivalent: comment plus an info diagnostic.
#[test]
fn undef_ignored() {
    let result = generate(&single_directive_ast("PreprocessorUndef", "undef", "MAX"));

    assert_eq!(result.code, "// #undef MAX (ignored)\n");
    assert_eq!(
        result.status,
        GenerationStatus::Success,
        "{:?}",
        result.diagnostics
    );
    assert_eq!(
        fallback_diag(&result).severity,
        Severity::Info,
        "`#undef` is informational"
    );
}

// ---------------------------------------------------------------------------
// `#pragma` / `#line` / `#error` / `#warning`
// ---------------------------------------------------------------------------

#[test]
fn pragma_once() {
    let result = generate(&single_directive_ast(
        "PreprocessorPragma",
        "pragma",
        "once",
    ));

    assert_eq!(result.code, "// #pragma once (ignored)\n");
    assert_eq!(fallback_diag(&result).severity, Severity::Info);
}

#[test]
fn pragma_pack_fallback() {
    let result = generate(&single_directive_ast(
        "PreprocessorPragma",
        "pragma",
        "pack(1)",
    ));

    assert_eq!(result.code, "// TODO: cannot translate #pragma pack(1)\n");
    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(
        fallback_diag(&result)
            .hint
            .as_deref()
            .unwrap()
            .contains("unsupported_pragma"),
        "{:?}",
        result.diagnostics
    );
}

/// `#line 42 "foo.c"` — the quotes are escaped so the comment stays one line.
#[test]
fn line_ignored() {
    let result = generate(&single_directive_ast(
        "PreprocessorLine",
        "line",
        "42 \"foo.c\"",
    ));

    assert_eq!(result.code, "// #line 42 \"foo.c\" (ignored)\n");
    assert_eq!(result.code.lines().count(), 1);
}

/// `#error "msg"` → `compile_error!("msg")`.
#[test]
fn error_compile_error() {
    let result = generate(&single_directive_ast(
        "PreprocessorError",
        "error",
        "\"unsupported platform\"",
    ));

    assert_eq!(result.code, "compile_error!(\"unsupported platform\");\n");
}

/// `#warning "msg"` — comment plus a warning for the caller.
#[test]
fn warning_diagnostic() {
    let result = generate(&single_directive_ast(
        "PreprocessorWarning",
        "warning",
        "\"deprecated API\"",
    ));

    assert_eq!(result.code, "// #warning \"deprecated API\"\n");
    assert_eq!(result.status, GenerationStatus::Partial);
    assert_eq!(fallback_diag(&result).severity, Severity::Warning);
}

// ---------------------------------------------------------------------------
// `#if` / `#ifdef` / `#ifndef` / `#else` / `#endif`
// ---------------------------------------------------------------------------

/// `#ifdef HAS_X` + `struct Point { int x; };` guarded by it.
fn ifdef_ast(children_of_block: serde_json::Value, argument: &str) -> String {
    let mut nodes = vec![
        serde_json::json!({ "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1], "data": null }),
        serde_json::json!({ "kind": "PreprocessorIfdef", "span": {"start":0,"end":18}, "children": [2],
            "data": { "type": "PreprocessorDirective", "directive": "ifdef", "argument": argument } }),
    ];
    nodes.extend(
        children_of_block
            .as_array()
            .expect("block children")
            .iter()
            .cloned(),
    );
    serde_json::json!({
        "version": "1.0", "language": "c", "source_length": 200, "root": 0,
        "nodes": nodes, "errors": []
    })
    .to_string()
}

/// `struct Point { int x; };` rooted at node index `2`.
const GUARDED_STRUCT: &str = r#"[
    { "kind": "StructDeclaration", "span": {"start":19,"end":43}, "children": [3],
      "data": { "type": "StructDef", "name": "Point" } },
    { "kind": "ParameterDeclaration", "span": {"start":27,"end":32}, "children": [4],
      "data": { "type": "ParameterDecl", "name": "x" } },
    { "kind": "TypeSpecifier", "span": {"start":27,"end":30}, "children": [5], "data": null },
    { "kind": "Identifier", "span": {"start":27,"end":30}, "children": [],
      "data": { "type": "Identifier", "name": "int" } }
]"#;

#[test]
fn ifdef_simple() {
    let block: serde_json::Value = serde_json::from_str(GUARDED_STRUCT).unwrap();
    let result = generate(&ifdef_ast(block, "HAS_X"));

    // The cfg attribute is an item attribute glued to the guarded item (other
    // attributes, e.g. `#[repr(C)]`, follow it).
    let code = &result.code;
    assert!(code.contains("#[cfg(feature = \"HAS_X\")]"), "{code}");
    assert!(code.contains("pub struct Point {"), "{code}");
    assert!(
        code.find("#[cfg(feature = \"HAS_X\")]").unwrap() < code.find("pub struct Point").unwrap(),
        "the attribute must guard the item: {code}"
    );
    assert!(
        !code.contains("#[cfg(not("),
        "no `#else` in the source: {code}"
    );
    assert_eq!(
        result.status,
        GenerationStatus::Success,
        "{:?}",
        result.diagnostics
    );
}

/// `#ifdef … #else … #endif` — the else region gets `not(condition)`.
#[test]
fn ifdef_else_split() {
    let ast = serde_json::json!({
        "version": "1.0", "language": "c", "source_length": 200, "root": 0,
        "nodes": [
            { "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1], "data": null },
            { "kind": "PreprocessorIfdef", "span": {"start":0,"end":18}, "children": [2,3,4,5],
              "data": { "type": "PreprocessorDirective", "directive": "ifdef", "argument": "HAS_X" } },
            { "kind": "PreprocessorDefine", "span": {"start":19,"end":30}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "define", "argument": "HAS 1" } },
            { "kind": "PreprocessorElse", "span": {"start":31,"end":37}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "else", "argument": "" } },
            { "kind": "PreprocessorDefine", "span": {"start":38,"end":50}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "define", "argument": "HAS 0" } },
            { "kind": "PreprocessorEndif", "span": {"start":51,"end":57}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "endif", "argument": "" } }
        ],
        "errors": []
    })
    .to_string();

    let result = generate(&ast);
    assert_eq!(
        result.code,
        "#[cfg(feature = \"HAS_X\")]\npub const HAS: _ = 1;\n\n\
         #[cfg(not(feature = \"HAS_X\"))]\npub const HAS: _ = 0;\n",
        "{}",
        result.code
    );
    assert_eq!(
        result.status,
        GenerationStatus::Success,
        "{:?}",
        result.diagnostics
    );
}

/// `#if 1` (`if_1`), `#if 0`, `defined(...)` / `!defined(...)`, `#ifndef`.
#[test]
fn if_1() {
    for (kind, argument, expected) in [
        ("PreprocessorIf", "1", "#[cfg(all())]"),
        ("PreprocessorIf", "0", "#[cfg(any())]"),
        (
            "PreprocessorIf",
            "defined(HAS_X)",
            "#[cfg(feature = \"HAS_X\")]",
        ),
        (
            "PreprocessorIf",
            "!defined(HAS_X)",
            "#[cfg(not(feature = \"HAS_X\"))]",
        ),
        (
            "PreprocessorIfndef",
            "HAS_X",
            "#[cfg(not(feature = \"HAS_X\"))]",
        ),
    ] {
        let ast = serde_json::json!({
            "version": "1.0", "language": "c", "source_length": 200, "root": 0,
            "nodes": [
                { "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1], "data": null },
                { "kind": kind, "span": {"start":0,"end":18}, "children": [2],
                  "data": { "type": "PreprocessorDirective", "directive": argument, "argument": argument } },
                { "kind": "TypedefDeclaration", "span": {"start":19,"end":29}, "children": [],
                  "data": { "type": "TypedefDecl", "name": "T" } }
            ],
            "errors": []
        })
        .to_string();

        let result = generate(&ast);
        assert!(
            result.code.contains(expected),
            "{kind} `{argument}` → {}",
            result.code
        );
        assert!(
            result
                .diagnostics
                .iter()
                .all(|d| d.code != W_PREPROCESSOR_DIRECTIVE_FALLBACK),
            "{kind} {argument} must not fall back: {:?}",
            result.diagnostics
        );
    }
}

/// `#if defined(A) / #elif defined(B) / #else` — the chain flattens into
/// sibling blocks: `#[cfg(A)]`, `#[cfg(all(not(A), B))]`, `#[cfg(not(any(A, B)))]`.
#[test]
fn elif_chain() {
    let ast = serde_json::json!({
        "version": "1.0", "language": "c", "source_length": 200, "root": 0,
        "nodes": [
            { "kind": "TranslationUnit", "span": {"start":0,"end":80}, "children": [1], "data": null },
            { "kind": "PreprocessorIf", "span": {"start":0,"end":16}, "children": [2,3,4,5,6],
              "data": { "type": "PreprocessorDirective", "directive": "if", "argument": "defined(A)" } },
            { "kind": "PreprocessorDefine", "span": {"start":17,"end":29}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "define", "argument": "V 1" } },
            { "kind": "PreprocessorElif", "span": {"start":30,"end":46}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "elif", "argument": "defined(B)" } },
            { "kind": "PreprocessorDefine", "span": {"start":47,"end":59}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "define", "argument": "V 2" } },
            { "kind": "PreprocessorElse", "span": {"start":60,"end":66}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "else", "argument": "" } },
            { "kind": "PreprocessorDefine", "span": {"start":67,"end":79}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "define", "argument": "V 3" } }
        ],
        "errors": []
    })
    .to_string();

    let result = generate(&ast);
    assert_eq!(
        result.code,
        "#[cfg(feature = \"A\")]\npub const V: _ = 1;\n\n\
         #[cfg(all(not(feature = \"A\"), feature = \"B\"))]\npub const V: _ = 2;\n\n\
         #[cfg(not(any(feature = \"A\", feature = \"B\")))]\npub const V: _ = 3;\n",
        "{}",
        result.code
    );
    assert_eq!(
        result.status,
        GenerationStatus::Success,
        "{:?}",
        result.diagnostics
    );
}

/// `#if defined(A) && B > 2` — not translatable: fallback.
#[test]
fn if_complex_fallback() {
    let result = generate(&single_directive_ast(
        "PreprocessorIf",
        "if",
        "defined(A) && B > 2",
    ));

    assert_eq!(
        result.code,
        "// TODO: cannot translate #if defined(A) && B > 2\n"
    );
    assert_eq!(result.status, GenerationStatus::Partial);
}

/// A fallback does not swallow the guarded items: they are lowered unguarded
/// and the caller sees the warning.
#[test]
fn if_complex_fallback_keeps_items() {
    let ast = serde_json::json!({
        "version": "1.0", "language": "c", "source_length": 200, "root": 0,
        "nodes": [
            { "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1], "data": null },
            { "kind": "PreprocessorIf", "span": {"start":0,"end":24}, "children": [2,3],
              "data": { "type": "PreprocessorDirective", "directive": "if", "argument": "defined(A) && B > 2" } },
            { "kind": "PreprocessorDefine", "span": {"start":25,"end":37}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "define", "argument": "V 1" } },
            { "kind": "PreprocessorEndif", "span": {"start":38,"end":44}, "children": [],
              "data": { "type": "PreprocessorDirective", "directive": "endif", "argument": "" } }
        ],
        "errors": []
    })
    .to_string();

    let result = generate(&ast);
    assert_eq!(
        result.code, "// TODO: cannot translate #if defined(A) && B > 2\n\npub const V: _ = 1;\n",
        "{}",
        result.code
    );
    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(
        fallback_diag(&result)
            .hint
            .as_deref()
            .unwrap()
            .contains("unsupported_conditional"),
        "{:?}",
        result.diagnostics
    );
}
/// `#endif` with the mandatory empty `argument`: handled without a panic and
/// without a trailing space in the comment.
#[test]
fn endif_empty_argument() {
    let result = generate(&single_directive_ast("PreprocessorEndif", "endif", ""));

    assert_eq!(result.code, "// TODO: cannot translate #endif\n");
    assert!(!result.code.contains("#endif \n"), "no trailing space");
}

// ---------------------------------------------------------------------------
// Cross-cutting guarantees
// ---------------------------------------------------------------------------

/// `W_PREPROCESSOR_DIRECTIVE_FALLBACK` never appears without a `hint`
/// (`docs/diagnostics.md` §4.2).
#[test]
fn fallback_hint_is_mandatory() {
    let fixtures = [
        ("PreprocessorInclude", "include", "HEADER_MACRO"),
        ("PreprocessorInclude", "include", "<stdio.h>"),
        ("PreprocessorDefine", "define", "ADD(a, b) ((a) + (b))"),
        ("PreprocessorPragma", "pragma", "GCC visibility push"),
        ("PreprocessorIf", "if", "defined(A) && B > 2"),
        ("PreprocessorElif", "elif", "defined(B)"),
    ];

    for (kind, directive, argument) in fixtures {
        let result = generate(&single_directive_ast(kind, directive, argument));
        let diag = fallback_diag(&result);
        assert_eq!(diag.severity, Severity::Warning);
        assert_eq!(result.status, GenerationStatus::Partial);
        assert!(
            result.code.starts_with("// TODO: "),
            "{kind}: {}",
            result.code
        );
    }
}

/// `preprocessor_translation = false`: directives produce neither code nor
/// diagnostics.
#[test]
fn preprocessor_translation_disabled() {
    let mut config = GeneratorConfig::default();
    config.behavior.preprocessor_translation = false;

    let result = generate_with(
        config,
        &single_directive_ast("PreprocessorInclude", "include", "<stdio.h>"),
    );
    assert_eq!(result.code, "");
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
}
