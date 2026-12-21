//! Task 5.4 — `CharLiteral` lowering (ТЗ §13.5, `docs/codegen-map.md` §3.13).
//!
//! Snapshot tests over the full public pipeline:
//! - the valid-value table is applied per prefix (`'a'` → `b'a' as c_int`,
//!   `u8'a'` → `b'a' as u8`, `L'a'` / `U'a'` → `'a' as u32`, `u'a'` → `'a' as u16`);
//! - the lossy trigger (U+FFFD in `value`, or a narrow literal longer than one
//!   byte) produces `W_UNSUPPORTED_CHAR_LITERAL` plus the prefix-scoped stub
//!   (`0 as c_int` / `0 as u32` / `0 as u16` / `0 as u8`) with a TODO comment;
//! - `b'\u{FFFD}'` never reaches the output (ТЗ §13.5: syntactically invalid).

use rust_generator::{
    create_generator, GenerateInput, GenerateResult, GenerationStatus, GeneratorConfig, Severity,
    W_UNSUPPORTED_CHAR_LITERAL,
};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn generate(ast_json: &str) -> GenerateResult {
    create_generator(GeneratorConfig::default())
        .generate(GenerateInput {
            ast_json,
            config: GeneratorConfig::default(),
        })
        .expect("pipeline must not error")
}

/// `int f(void) { return <char literal>; }` with the literal's `encoding`.
fn char_ast(value: &str, encoding: Option<&str>) -> String {
    let data = match encoding {
        Some(e) => {
            format!("{{ \"type\": \"CharLiteral\", \"value\": {value:?}, \"encoding\": {e:?} }}")
        }
        None => format!("{{ \"type\": \"CharLiteral\", \"value\": {value:?} }}"),
    };
    format!(
        r#"{{
    "version": "1.0", "language": "c", "source_length": 40, "root": 0,
    "nodes": [
        {{ "kind": "TranslationUnit", "span": {{"start":0,"end":40}}, "children": [1], "data": null }},
        {{ "kind": "FunctionDefinition", "span": {{"start":0,"end":40}}, "children": [2,3],
          "data": {{ "type": "FunctionDef", "name": "f", "storage_class": "" }} }},
        {{ "kind": "TypeSpecifier", "span": {{"start":0,"end":3}}, "children": [6], "data": null }},
        {{ "kind": "CompoundStatement", "span": {{"start":15,"end":40}}, "children": [4], "data": null }},
        {{ "kind": "ReturnStatement", "span": {{"start":17,"end":38}}, "children": [5], "data": null }},
        {{ "kind": "CharLiteral", "span": {{"start":24,"end":27}}, "children": [], "data": {data} }},
        {{ "kind": "Identifier", "span": {{"start":0,"end":3}}, "children": [],
          "data": {{ "type": "Identifier", "name": "int" }} }}
    ],
    "errors": []
}}"#
    )
}

fn has_warning(result: &GenerateResult, code: &str) -> bool {
    result
        .diagnostics
        .iter()
        .any(|d| d.code == code && d.severity == Severity::Warning)
}

// ---------------------------------------------------------------------------
// Valid values — the §3.13 table
// ---------------------------------------------------------------------------

#[test]
fn char_narrow() {
    let result = generate(&char_ast("a", None));
    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result.code.contains("return b'a' as core::ffi::c_int;"),
        "narrow literal: {}",
        result.code
    );
}

#[test]
fn char_u8() {
    let result = generate(&char_ast("a", Some("u8")));
    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result.code.contains("return b'a' as u8;"),
        "u8 prefix: {}",
        result.code
    );
}

#[test]
#[allow(non_snake_case)]
fn char_wide_L() {
    let result = generate(&char_ast("a", Some("L")));
    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result.code.contains("return 'a' as u32;"),
        "L prefix: {}",
        result.code
    );
}

#[test]
#[allow(non_snake_case)]
fn char_wide_U() {
    let result = generate(&char_ast("a", Some("U")));
    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result.code.contains("return 'a' as u32;"),
        "U prefix: {}",
        result.code
    );
}

#[test]
fn char_wide_u() {
    let result = generate(&char_ast("a", Some("u")));
    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result.code.contains("return 'a' as u16;"),
        "u prefix: {}",
        result.code
    );
}

// ---------------------------------------------------------------------------
// Lossy literals — warning + prefix-scoped stub
// ---------------------------------------------------------------------------

#[test]
fn char_lossy_placeholder() {
    let result = generate(&char_ast("\u{FFFD}", None));

    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(
        has_warning(&result, W_UNSUPPORTED_CHAR_LITERAL),
        "U+FFFD must warn: {:?}",
        result.diagnostics
    );
    assert!(
        result
            .code
            .contains("/* TODO: invalid char literal */ 0 as core::ffi::c_int"),
        "narrow stub: {}",
        result.code
    );
    assert!(
        !result.code.contains("b'\\u{FFFD}'"),
        "b'\\u{{FFFD}}' is invalid Rust and must never be emitted: {}",
        result.code
    );
}

#[test]
fn char_lossy_multibyte_narrow() {
    let result = generate(&char_ast("ab", None));

    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(
        has_warning(&result, W_UNSUPPORTED_CHAR_LITERAL),
        "multi-byte narrow literal must warn: {:?}",
        result.diagnostics
    );
    assert!(
        result.code.contains("0 as core::ffi::c_int"),
        "narrow stub: {}",
        result.code
    );
}

#[test]
fn lossy_char_literal_stub_types() {
    // The stub type follows the prefix, never the source value
    // (docs/codegen-map.md §3.13).
    let cases = [
        (None, "0 as core::ffi::c_int"),
        (Some("u8"), "0 as u8"),
        (Some("L"), "0 as u32"),
        (Some("U"), "0 as u32"),
        (Some("u"), "0 as u16"),
    ];

    for (encoding, stub) in cases {
        let result = generate(&char_ast("\u{FFFD}", encoding));

        assert_eq!(result.status, GenerationStatus::Partial, "{encoding:?}");
        assert!(
            has_warning(&result, W_UNSUPPORTED_CHAR_LITERAL),
            "{encoding:?} must warn W_UNSUPPORTED_CHAR_LITERAL: {:?}",
            result.diagnostics
        );
        assert!(
            result
                .code
                .contains(&format!("return /* TODO: invalid char literal */ {stub};")),
            "prefix {encoding:?} must emit the {stub} stub: {}",
            result.code
        );
    }
}
