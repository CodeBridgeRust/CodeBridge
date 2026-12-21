//! Task 5.3 — C lowering of basic expressions and literals (ТЗ §13.7,
//! `docs/codegen-map.md` §3.7–§3.8).
//!
//! Snapshot tests (AST JSON → emitted Rust) through the full public pipeline:
//! - `ident_keyword`  — Rust-keyword identifier renamed with the configured
//!   suffix (`match` → `match_`) plus `I_KEYWORD_RENAMED` (info, constraint #1).
//! - `bin_add`        — signed `+` under `overflow_strategy = RustDefault`
//!   carries `W_SEMANTIC_LOSS_SIGNED_OVERFLOW` (warning, constraint #2).
//! - `unary_inc`      — postfix `x++` in value position lowers to the block
//!   `{ let __t = x; x += 1; __t }` (constraint #3); in statement position it
//!   collapses to the plain `x += 1`.
//! - `unary_deref`    — `*p` becomes `IrExpr::Deref`, rendered as the locally
//!   `unsafe`-wrapped `unsafe { (*p) }` (constraint #3).

use rust_generator::{
    create_generator, GenerateInput, GenerateResult, GenerationStatus, GeneratorConfig, Severity,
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

/// `int match;\nint kw(void) { return match; }` — the identifier `match`
/// collides with a Rust keyword.
const IDENT_KEYWORD_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 40, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":40}, "children": [1,2], "data": null },
        { "kind": "VariableDeclaration", "span": {"start":0,"end":11}, "children": [3],
          "data": { "type": "VariableDecl", "name": "match", "storage_class": "" } },
        { "kind": "FunctionDefinition", "span": {"start":11,"end":40}, "children": [5,4],
          "data": { "type": "FunctionDef", "name": "kw", "storage_class": "" } },
        { "kind": "TypeSpecifier", "span": {"start":0,"end":3}, "children": [8], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":11,"end":14}, "children": [8], "data": null },
        { "kind": "CompoundStatement", "span": {"start":22,"end":40}, "children": [6], "data": null },
        { "kind": "ReturnStatement", "span": {"start":24,"end":38}, "children": [7], "data": null },
        { "kind": "Identifier", "span": {"start":31,"end":36}, "children": [],
          "data": { "type": "Identifier", "name": "match" } },
        { "kind": "Identifier", "span": {"start":0,"end":3}, "children": [],
          "data": { "type": "Identifier", "name": "int" } }
    ],
    "errors": []
}"#;

/// `int add(void) { return 1 + 2; }` — plain signed integer addition.
const BIN_ADD_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 35, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":35}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":35}, "children": [3,2],
          "data": { "type": "FunctionDef", "name": "add", "storage_class": "" } },
        { "kind": "TypeSpecifier", "span": {"start":0,"end":3}, "children": [7], "data": null },
        { "kind": "CompoundStatement", "span": {"start":15,"end":35}, "children": [4], "data": null },
        { "kind": "ReturnStatement", "span": {"start":17,"end":33}, "children": [5], "data": null },
        { "kind": "BinaryExpr", "span": {"start":24,"end":29}, "children": [6,8],
          "data": { "type": "BinaryExpr", "op": "+" } },
        { "kind": "IntegerLiteral", "span": {"start":24,"end":25}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "1" } },
        { "kind": "Identifier", "span": {"start":0,"end":3}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },
        { "kind": "IntegerLiteral", "span": {"start":28,"end":29}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "2" } }
    ],
    "errors": []
}"#;

/// `int counter;\nint bump(void) { counter++; return counter++; }` — postfix
/// `++` in statement position (plain form) and value position (temp block).
const UNARY_INC_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 60, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1,2], "data": null },
        { "kind": "VariableDeclaration", "span": {"start":0,"end":12}, "children": [5],
          "data": { "type": "VariableDecl", "name": "counter", "storage_class": "" } },
        { "kind": "FunctionDefinition", "span": {"start":13,"end":60}, "children": [7,6],
          "data": { "type": "FunctionDef", "name": "bump", "storage_class": "" } },
        { "kind": "ExpressionStatement", "span": {"start":29,"end":37}, "children": [8], "data": null },
        { "kind": "ReturnStatement", "span": {"start":38,"end":58}, "children": [9], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":0,"end":3}, "children": [12], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":13,"end":16}, "children": [12], "data": null },
        { "kind": "CompoundStatement", "span": {"start":27,"end":60}, "children": [3,4], "data": null },
        { "kind": "UnaryExpr", "span": {"start":29,"end":36}, "children": [10],
          "data": { "type": "UnaryExpr", "op": "++", "prefix": false } },
        { "kind": "UnaryExpr", "span": {"start":51,"end":58}, "children": [11],
          "data": { "type": "UnaryExpr", "op": "++", "prefix": false } },
        { "kind": "Identifier", "span": {"start":29,"end":36}, "children": [],
          "data": { "type": "Identifier", "name": "counter" } },
        { "kind": "Identifier", "span": {"start":51,"end":58}, "children": [],
          "data": { "type": "Identifier", "name": "counter" } },
        { "kind": "Identifier", "span": {"start":0,"end":3}, "children": [],
          "data": { "type": "Identifier", "name": "int" } }
    ],
    "errors": []
}"#;

/// `int deref(int *p) { return *p; }` — dereference of a pointer parameter.
const UNARY_DEREF_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 37, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":37}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":37}, "children": [2,3,6],
          "data": { "type": "FunctionDef", "name": "deref", "storage_class": "" } },
        { "kind": "TypeSpecifier", "span": {"start":0,"end":3}, "children": [8], "data": null },
        { "kind": "ParameterDeclaration", "span": {"start":12,"end":18}, "children": [4],
          "data": { "type": "ParameterDecl", "name": "p" } },
        { "kind": "PointerType", "span": {"start":12,"end":17}, "children": [5], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":12,"end":15}, "children": [8], "data": null },
        { "kind": "CompoundStatement", "span": {"start":20,"end":37}, "children": [7], "data": null },
        { "kind": "ReturnStatement", "span": {"start":22,"end":35}, "children": [9], "data": null },
        { "kind": "Identifier", "span": {"start":0,"end":3}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },
        { "kind": "UnaryExpr", "span": {"start":29,"end":31}, "children": [10],
          "data": { "type": "UnaryExpr", "op": "*", "prefix": true } },
        { "kind": "Identifier", "span": {"start":30,"end":31}, "children": [],
          "data": { "type": "Identifier", "name": "p" } }
    ],
    "errors": []
}"#;

// ---------------------------------------------------------------------------
// ident_keyword — keyword identifier → `match_` + I_KEYWORD_RENAMED (info)
// ---------------------------------------------------------------------------

#[test]
fn ident_keyword() {
    let result = generate(IDENT_KEYWORD_AST);

    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == rust_generator::I_KEYWORD_RENAMED && d.severity == Severity::Info),
        "keyword identifier must carry I_KEYWORD_RENAMED (info): {:?}",
        result.diagnostics
    );
    assert!(
        !result
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Warning),
        "renaming is info-only: {:?}",
        result.diagnostics
    );

    let code = &result.code;
    // Constraint #1: `match` → `match_` with the default `keyword_suffix = "_"`.
    assert!(
        code.contains("match_"),
        "renamed identifier must be emitted: {code}"
    );
    assert!(code.contains("return match_;"), "value position: {code}");
    assert!(
        !code.contains(" match;") && !code.contains("return match;"),
        "bare `match` must not reach the output: {code}"
    );
}

// ---------------------------------------------------------------------------
// bin_add — signed `+` under RustDefault → W_SEMANTIC_LOSS_SIGNED_OVERFLOW
// ---------------------------------------------------------------------------

#[test]
fn bin_add() {
    let result = generate(BIN_ADD_AST);

    // Constraint #2: the mandated warning makes the run Partial (docs §9.2).
    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(
        result.diagnostics.iter().any(|d| d.code
            == rust_generator::W_SEMANTIC_LOSS_SIGNED_OVERFLOW
            && d.severity == Severity::Warning),
        "signed `+` must warn W_SEMANTIC_LOSS_SIGNED_OVERFLOW: {:?}",
        result.diagnostics
    );

    let code = &result.code;
    assert!(
        code.contains("return (1 + 2);"),
        "identity operator mapping: {code}"
    );
}

// ---------------------------------------------------------------------------
// unary_inc — postfix ++ value position → temp block; statement position →
// plain `counter += 1`
// ---------------------------------------------------------------------------

#[test]
fn unary_inc() {
    let result = generate(UNARY_INC_AST);

    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result.diagnostics.is_empty(),
        "increment lowering emits no diagnostics: {:?}",
        result.diagnostics
    );

    let code = &result.code;
    // Constraint #3, value position: `{ let __t = x; x += 1; __t }`.
    assert!(
        code.contains("return { let __t = counter; counter += 1; __t };"),
        "postfix ++ in value position must keep the old value via __t: {code}"
    );
    // Statement position: the value is discarded, so the plain in-place form
    // is used and exactly one temp block (the `return` one) exists.
    assert!(
        code.contains("counter += 1;"),
        "in-place statement form: {code}"
    );
    assert_eq!(
        code.matches("let __t").count(),
        1,
        "only the value-position ++ gets the temp block: {code}"
    );
}

// ---------------------------------------------------------------------------
// unary_inc_stmt — statement-position ++ has no temp block
// ---------------------------------------------------------------------------

#[test]
fn unary_inc_stmt() {
    let result = generate(UNARY_INC_AST);
    let code = &result.code;
    assert!(
        code.contains("counter += 1;"),
        "discarded-value ++ lowers in place: {code}"
    );
}

// ---------------------------------------------------------------------------
// unary_deref — `*p` → IrExpr::Deref → `unsafe { (*p) }`
// ---------------------------------------------------------------------------

#[test]
fn unary_deref() {
    let result = generate(UNARY_DEREF_AST);

    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result.diagnostics.is_empty(),
        "deref of a typed pointer needs no diagnostics: {:?}",
        result.diagnostics
    );

    let code = &result.code;
    // Constraint #3: deref is unsafe-localised, never a bare `*p`.
    assert!(
        code.contains("unsafe { (*p) }"),
        "`*p` must render as a locally unsafe deref: {code}"
    );
    assert!(
        code.contains("return unsafe { (*p) };"),
        "value position: {code}"
    );
}

// ---------------------------------------------------------------------------
// Task 5.4 — CallExpr / MemberExpr / IndexExpr / CastExpr / SizeofExpr and
// contextual literals (docs/codegen-map.md §3.7, §3.12, §3.13)
// ---------------------------------------------------------------------------

/// `void f(void) { MACRO(1); }` — `is_macro: true` must never become a call.
const CALL_MACRO_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 40, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":40}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":40}, "children": [2,3],
          "data": { "type": "FunctionDef", "name": "f", "storage_class": "" } },
        { "kind": "TypeSpecifier", "span": {"start":0,"end":4}, "children": [7], "data": null },
        { "kind": "CompoundStatement", "span": {"start":16,"end":40}, "children": [4], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":18,"end":26}, "children": [5], "data": null },
        { "kind": "CallExpr", "span": {"start":18,"end":25}, "children": [6,8],
          "data": { "type": "CallExpr", "is_macro": true } },
        { "kind": "Identifier", "span": {"start":18,"end":23}, "children": [],
          "data": { "type": "Identifier", "name": "MACRO" } },
        { "kind": "Identifier", "span": {"start":0,"end":4}, "children": [],
          "data": { "type": "Identifier", "name": "void" } },
        { "kind": "IntegerLiteral", "span": {"start":24,"end":25}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "1" } }
    ],
    "errors": []
}"#;

#[test]
fn call_is_macro_true() {
    let result = generate(CALL_MACRO_AST);

    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(
        result.diagnostics.iter().any(|d| {
            d.code == rust_generator::W_UNSUPPORTED_CONSTRUCT
                && d.message == "macro invocation is not expanded in MVP"
        }),
        "macro call must warn: {:?}",
        result.diagnostics
    );

    let code = &result.code;
    assert!(
        code.contains("TODO: macro invocation: MACRO(1)"),
        "the stub carries the TODO comment: {code}"
    );
    assert!(
        !code.contains("MACRO(1);"),
        "no IrExpr::Call may be emitted for a macro: {code}"
    );
}

/// `struct S { int a; };\nvoid f(struct S *p) { p->a; }`
const MEMBER_ARROW_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 60, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1,2], "data": null },
        { "kind": "StructDeclaration", "span": {"start":0,"end":16}, "children": [3],
          "data": { "type": "StructDef", "name": "S" } },
        { "kind": "FunctionDefinition", "span": {"start":17,"end":60}, "children": [4,5,6],
          "data": { "type": "FunctionDef", "name": "f", "storage_class": "" } },
        { "kind": "ParameterDeclaration", "span": {"start":8,"end":13}, "children": [7],
          "data": { "type": "ParameterDecl", "name": "a" } },
        { "kind": "TypeSpecifier", "span": {"start":17,"end":21}, "children": [8], "data": null },
        { "kind": "ParameterDeclaration", "span": {"start":22,"end":30}, "children": [9],
          "data": { "type": "ParameterDecl", "name": "p" } },
        { "kind": "CompoundStatement", "span": {"start":32,"end":60}, "children": [10], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":8,"end":11}, "children": [8], "data": null },
        { "kind": "Identifier", "span": {"start":8,"end":11}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },
        { "kind": "PointerType", "span": {"start":22,"end":29}, "children": [11], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":34,"end":40}, "children": [12], "data": null },
        { "kind": "StructDeclaration", "span": {"start":22,"end":28}, "children": [],
          "data": { "type": "StructDef", "name": "S" } },
        { "kind": "MemberExpr", "span": {"start":34,"end":39}, "children": [13,14],
          "data": { "type": "MemberExpr", "op": "->" } },
        { "kind": "Identifier", "span": {"start":34,"end":35}, "children": [],
          "data": { "type": "Identifier", "name": "p" } },
        { "kind": "Identifier", "span": {"start":36,"end":37}, "children": [],
          "data": { "type": "Identifier", "name": "a" } }
    ],
    "errors": []
}"#;

#[test]
fn member_arrow_is_unsafe() {
    let result = generate(MEMBER_ARROW_AST);
    assert!(
        result.code.contains("unsafe { (*p).a }"),
        "`->` access is unsafe-localised: {}",
        result.code
    );
}

/// `union U { int a; };\nunion U u;\nvoid f(void) { u.a; }`
const MEMBER_UNION_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 70, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":70}, "children": [1,2,3], "data": null },
        { "kind": "UnionDeclaration", "span": {"start":0,"end":15}, "children": [4],
          "data": { "type": "UnionDef", "name": "U" } },
        { "kind": "VariableDeclaration", "span": {"start":16,"end":25}, "children": [5],
          "data": { "type": "VariableDecl", "name": "u", "storage_class": "" } },
        { "kind": "FunctionDefinition", "span": {"start":26,"end":70}, "children": [6,7],
          "data": { "type": "FunctionDef", "name": "f", "storage_class": "" } },
        { "kind": "ParameterDeclaration", "span": {"start":8,"end":12}, "children": [8],
          "data": { "type": "ParameterDecl", "name": "a" } },
        { "kind": "UnionDeclaration", "span": {"start":16,"end":22}, "children": [],
          "data": { "type": "UnionDef", "name": "U" } },
        { "kind": "TypeSpecifier", "span": {"start":26,"end":30}, "children": [8], "data": null },
        { "kind": "CompoundStatement", "span": {"start":36,"end":70}, "children": [9], "data": null },
        { "kind": "Identifier", "span": {"start":8,"end":11}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },
        { "kind": "ExpressionStatement", "span": {"start":38,"end":43}, "children": [10], "data": null },
        { "kind": "MemberExpr", "span": {"start":38,"end":42}, "children": [11,12],
          "data": { "type": "MemberExpr", "op": "." } },
        { "kind": "Identifier", "span": {"start":38,"end":39}, "children": [],
          "data": { "type": "Identifier", "name": "u" } },
        { "kind": "Identifier", "span": {"start":40,"end":41}, "children": [],
          "data": { "type": "Identifier", "name": "a" } }
    ],
    "errors": []
}"#;

#[test]
fn member_union_is_unsafe() {
    let result = generate(MEMBER_UNION_AST);
    assert!(
        result.code.contains("unsafe { u.a }"),
        "union field access is unsafe: {}",
        result.code
    );
}

/// `void f(int *p, int i) { p[i]; int a[4]; a[0]; }`
const INDEX_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 60, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":60}, "children": [2,3,4,5],
          "data": { "type": "FunctionDef", "name": "f", "storage_class": "" } },
        { "kind": "TypeSpecifier", "span": {"start":0,"end":4}, "children": [12], "data": null },
        { "kind": "ParameterDeclaration", "span": {"start":6,"end":12}, "children": [8],
          "data": { "type": "ParameterDecl", "name": "p" } },
        { "kind": "ParameterDeclaration", "span": {"start":14,"end":19}, "children": [9],
          "data": { "type": "ParameterDecl", "name": "i" } },
        { "kind": "CompoundStatement", "span": {"start":21,"end":60}, "children": [6,7], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":23,"end":29}, "children": [13], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":31,"end":37}, "children": [15], "data": null },
        { "kind": "PointerType", "span": {"start":6,"end":11}, "children": [10], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":14,"end":17}, "children": [11], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":6,"end":9}, "children": [11], "data": null },
        { "kind": "Identifier", "span": {"start":6,"end":9}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },
        { "kind": "Identifier", "span": {"start":0,"end":4}, "children": [],
          "data": { "type": "Identifier", "name": "void" } },
        { "kind": "IndexExpr", "span": {"start":23,"end":28}, "children": [16,17],
          "data": { "type": "IndexExpr" } },
        { "kind": "ArrayType", "span": {"start":31,"end":36}, "children": [10,18], "data": null },
        { "kind": "IndexExpr", "span": {"start":31,"end":36}, "children": [19,20],
          "data": { "type": "IndexExpr" } },
        { "kind": "Identifier", "span": {"start":23,"end":24}, "children": [],
          "data": { "type": "Identifier", "name": "p" } },
        { "kind": "Identifier", "span": {"start":25,"end":26}, "children": [],
          "data": { "type": "Identifier", "name": "i" } },
        { "kind": "IntegerLiteral", "span": {"start":34,"end":35}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "4" } },
        { "kind": "Identifier", "span": {"start":31,"end":32}, "children": [],
          "data": { "type": "Identifier", "name": "a" } },
        { "kind": "IntegerLiteral", "span": {"start":33,"end":34}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "0" } }
    ],
    "errors": []
}"#;

#[test]
fn index_ptr_and_array() {
    let result = generate(INDEX_AST);
    let code = &result.code;

    // Pointer base → `unsafe { *p.add(i) }`; array base stays bounds-checked.
    assert!(
        code.contains("unsafe { *p.add(i) }"),
        "pointer index: {code}"
    );
    assert!(code.contains("a[0]"), "array index: {code}");
    assert!(
        !code.contains("unsafe { a[0] }"),
        "array indexing is not unsafe: {code}"
    );
}

/// `void f(void *p) { ((void(*)(int))p); sizeof(void(*)(int)); sizeof(int); }`
const CAST_SIZEOF_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 90, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":90}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":90}, "children": [2,3,4],
          "data": { "type": "FunctionDef", "name": "f", "storage_class": "" } },
        { "kind": "TypeSpecifier", "span": {"start":0,"end":4}, "children": [12], "data": null },
        { "kind": "ParameterDeclaration", "span": {"start":6,"end":12}, "children": [8],
          "data": { "type": "ParameterDecl", "name": "p" } },
        { "kind": "CompoundStatement", "span": {"start":15,"end":90}, "children": [5,6,7], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":17,"end":33}, "children": [13], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":35,"end":56}, "children": [14], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":58,"end":70}, "children": [15], "data": null },
        { "kind": "PointerType", "span": {"start":6,"end":12}, "children": [9], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":6,"end":10}, "children": [12], "data": null },
        { "kind": "FunctionType", "span": {"start":18,"end":31}, "children": [9,16], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":26,"end":29}, "children": [17], "data": null },
        { "kind": "Identifier", "span": {"start":0,"end":4}, "children": [],
          "data": { "type": "Identifier", "name": "void" } },
        { "kind": "CastExpr", "span": {"start":17,"end":32}, "children": [18,10],
          "data": { "type": "CastExpr" } },
        { "kind": "SizeofExpr", "span": {"start":35,"end":55}, "children": [10],
          "data": { "type": "SizeofExpr", "is_variadic": false } },
        { "kind": "SizeofExpr", "span": {"start":58,"end":69}, "children": [11],
          "data": { "type": "SizeofExpr", "is_variadic": false } },
        { "kind": "ParameterDeclaration", "span": {"start":26,"end":30}, "children": [11],
          "data": { "type": "ParameterDecl", "name": "" } },
        { "kind": "Identifier", "span": {"start":26,"end":29}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },
        { "kind": "Identifier", "span": {"start":17,"end":18}, "children": [],
          "data": { "type": "Identifier", "name": "p" } }
    ],
    "errors": []
}"#;

#[test]
fn cast_fnptr_transmute() {
    let result = generate(CAST_SIZEOF_AST);

    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.message == "function pointer cast requires unsafe transmute; verify ABI"),
        "fn-pointer cast must warn: {:?}",
        result.diagnostics
    );

    let code = &result.code;
    assert!(
        code.contains("unsafe { core::mem::transmute::<*mut core::ffi::c_void, unsafe extern \"C\" fn(i32)>(p) }"),
        "fn-pointer cast renders an unsafe transmute: {code}"
    );
}

#[test]
fn sizeof_fn_type_and_type() {
    let result = generate(CAST_SIZEOF_AST);

    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.message.starts_with("sizeof of a function type")),
        "sizeof of a function type must warn: {:?}",
        result.diagnostics
    );

    let code = &result.code;
    assert!(
        code.contains("TODO: sizeof of a function type"),
        "function-type sizeof renders a TODO: {code}"
    );
    assert!(
        code.contains("core::mem::size_of::<i32>()"),
        "plain type sizeof is supported: {code}"
    );
}

// ---------------------------------------------------------------------------
// StringLiteral contexts (docs/codegen-map.md §3.12)
// ---------------------------------------------------------------------------

/// `char *msg = "x";` — Pointer context.
const STR_POINTER_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 30, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":30}, "children": [1], "data": null },
        { "kind": "VariableDeclaration", "span": {"start":0,"end":18}, "children": [2,3],
          "data": { "type": "VariableDecl", "name": "msg", "storage_class": "" } },
        { "kind": "PointerType", "span": {"start":0,"end":6}, "children": [4], "data": null },
        { "kind": "StringLiteral", "span": {"start":13,"end":16}, "children": [],
          "data": { "type": "StringLiteral", "value": "x" } },
        { "kind": "TypeSpecifier", "span": {"start":0,"end":5}, "children": [5], "data": null },
        { "kind": "Identifier", "span": {"start":0,"end":5}, "children": [],
          "data": { "type": "Identifier", "name": "char" } }
    ],
    "errors": []
}"#;

/// `char s[] = "hello";` — Array context.
const STR_ARRAY_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 30, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":30}, "children": [1], "data": null },
        { "kind": "VariableDeclaration", "span": {"start":0,"end":20}, "children": [2,3],
          "data": { "type": "VariableDecl", "name": "s", "storage_class": "" } },
        { "kind": "ArrayType", "span": {"start":0,"end":8}, "children": [4], "data": null },
        { "kind": "StringLiteral", "span": {"start":14,"end":21}, "children": [],
          "data": { "type": "StringLiteral", "value": "hello" } },
        { "kind": "TypeSpecifier", "span": {"start":0,"end":5}, "children": [5], "data": null },
        { "kind": "Identifier", "span": {"start":0,"end":5}, "children": [],
          "data": { "type": "Identifier", "name": "char" } }
    ],
    "errors": []
}"#;

/// `char *s = "a\u{FFFD}b";` — lossy UTF-8.
const STR_LOSSY_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 30, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":30}, "children": [1], "data": null },
        { "kind": "VariableDeclaration", "span": {"start":0,"end":24}, "children": [2,3],
          "data": { "type": "VariableDecl", "name": "s", "storage_class": "" } },
        { "kind": "PointerType", "span": {"start":0,"end":6}, "children": [4], "data": null },
        { "kind": "StringLiteral", "span": {"start":13,"end":22}, "children": [],
          "data": { "type": "StringLiteral", "value": "a\uFFFDb" } },
        { "kind": "TypeSpecifier", "span": {"start":0,"end":5}, "children": [5], "data": null },
        { "kind": "Identifier", "span": {"start":0,"end":5}, "children": [],
          "data": { "type": "Identifier", "name": "char" } }
    ],
    "errors": []
}"#;

#[test]
fn str_pointer_context() {
    let result = generate(STR_POINTER_AST);
    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result.code.contains("c\"x\".as_ptr()"),
        "pointer context renders `.as_ptr()`: {}",
        result.code
    );
}

#[test]
fn str_array_context() {
    let result = generate(STR_ARRAY_AST);
    assert_eq!(result.status, GenerationStatus::Success);
    let code = &result.code;
    // Signed `char` arrays map to `i8`, so the byte-string literal gets a
    // per-byte sign cast; the NUL terminator stays part of the value.
    assert!(
        code.contains("b\"hello\\0\".map(|c| c as i8)"),
        "array context keeps the NUL: {code}"
    );
    assert!(
        !code.contains("c\"hello\""),
        "array context is not a CStr: {code}"
    );
}

#[test]
fn str_lossy_utf8() {
    let result = generate(STR_LOSSY_AST);

    assert_eq!(result.status, GenerationStatus::Partial);
    let lossy = result
        .diagnostics
        .iter()
        .find(|d| d.code == rust_generator::W_STRING_LITERAL_LOSSY_UTF8);
    assert!(
        lossy.is_some(),
        "lossy string must warn: {:?}",
        result.diagnostics
    );
    // docs/diagnostics.md §4.2 makes the hint mandatory for this code.
    assert!(
        lossy
            .and_then(|d| d.hint.as_ref())
            .is_some_and(|h| h.contains("irreversibly replaced with U+FFFD")),
        "the mandatory hint must be present: {:?}",
        result.diagnostics
    );
}
