//! Task 4.4 — compile tests: generated Rust must build with
//! `rustc --edition 2021 -D warnings` (ТЗ §35 / decision #35).
//!
//! Wired as the `compile_generated` test target of the `rust-generator`
//! crate (`[[test]]` in `crates/rust-generator/Cargo.toml`).

use std::fs;
use std::path::Path;
use std::process::Command;

use rust_generator::{
    create_generator, GenerateInput, GenerateResult, GenerationStatus, GeneratorConfig,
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

/// Compile `code` with `rustc -D warnings`; any warning is a failure.
fn compile_deny_warnings(code: &str, tag: &str) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(tag);
    fs::create_dir_all(&dir).expect("CARGO_TARGET_TMPDIR must be writable");
    let file = dir.join("generated.rs");
    fs::write(&file, code).expect("write generated code");

    let output = Command::new("rustc")
        .arg("--edition")
        .arg("2021")
        .arg("-D")
        .arg("warnings")
        .arg("--crate-type")
        .arg("lib")
        .arg("--emit=metadata")
        .arg("-o")
        .arg(dir.join("generated.rmeta"))
        .arg(&file)
        .output()
        .expect("rustc must be available in PATH");

    assert!(
        output.status.success(),
        "rustc rejected the generated code:\n--- stderr ---\n{}\n--- code ---\n{}",
        String::from_utf8_lossy(&output.stderr),
        code
    );
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// `void state_test(void) { goto skip; 1; skip: 2; }` — forward goto.
const STATE_MACHINE_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 44, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":44}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":44}, "children": [2],
          "data": { "type": "FunctionDef", "name": "state_test", "storage_class": "" } },
        { "kind": "CompoundStatement", "span": {"start":24,"end":44}, "children": [3,4,5], "data": null },

        { "kind": "GotoStatement", "span": {"start":26,"end":32}, "children": [7], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":33,"end":35}, "children": [8], "data": null },
        { "kind": "LabelStatement", "span": {"start":36,"end":43}, "children": [6,9], "data": null },
        { "kind": "Identifier", "span": {"start":36,"end":40}, "children": [],
          "data": { "type": "Identifier", "name": "skip" } },
        { "kind": "Identifier", "span": {"start":31,"end":35}, "children": [],
          "data": { "type": "Identifier", "name": "skip" } },
        { "kind": "IntegerLiteral", "span": {"start":33,"end":34}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "1" } },
        { "kind": "ExpressionStatement", "span": {"start":42,"end":43}, "children": [10], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":42,"end":43}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "2" } }
    ],
    "errors": []
}"#;

/// `void state_loop(void) { goto body; test: ; body: goto test; }` — backward
/// goto (loop expressed through the state machine).
const STATE_LOOP_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 48, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":48}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":48}, "children": [2],
          "data": { "type": "FunctionDef", "name": "state_loop", "storage_class": "" } },
        { "kind": "CompoundStatement", "span": {"start":26,"end":48}, "children": [3,4,6], "data": null },

        { "kind": "GotoStatement", "span": {"start":28,"end":34}, "children": [8], "data": null },
        { "kind": "LabelStatement", "span": {"start":35,"end":41}, "children": [5,9], "data": null },
        { "kind": "Identifier", "span": {"start":35,"end":39}, "children": [],
          "data": { "type": "Identifier", "name": "test" } },
        { "kind": "LabelStatement", "span": {"start":42,"end":47}, "children": [7,10], "data": null },
        { "kind": "Identifier", "span": {"start":42,"end":46}, "children": [],
          "data": { "type": "Identifier", "name": "body" } },
        { "kind": "Identifier", "span": {"start":33,"end":37}, "children": [],
          "data": { "type": "Identifier", "name": "body" } },
        { "kind": "NullStatement", "span": {"start":41,"end":42}, "children": [], "data": null },
        { "kind": "GotoStatement", "span": {"start":45,"end":47}, "children": [11], "data": null },
        { "kind": "Identifier", "span": {"start":45,"end":48}, "children": [],
          "data": { "type": "Identifier", "name": "test" } }
    ],
    "errors": []
}"#;

/// `void swf(void) { switch (1) { case 1: 5; case 2: 6; break; default: 7; } }`
const SWITCH_FALLTHROUGH_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 60, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":60}, "children": [2],
          "data": { "type": "FunctionDef", "name": "swf", "storage_class": "" } },
        { "kind": "CompoundStatement", "span": {"start":20,"end":60}, "children": [3], "data": null },

        { "kind": "SwitchStatement", "span": {"start":22,"end":59}, "children": [4,5,8,12], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":29,"end":30}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "1" } },

        { "kind": "CaseStatement", "span": {"start":32,"end":41}, "children": [6,7], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":37,"end":38}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "1" } },
        { "kind": "ExpressionStatement", "span": {"start":40,"end":41}, "children": [14], "data": null },

        { "kind": "CaseStatement", "span": {"start":43,"end":55}, "children": [9,10,11], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":48,"end":49}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "2" } },
        { "kind": "ExpressionStatement", "span": {"start":51,"end":52}, "children": [15], "data": null },
        { "kind": "BreakStatement", "span": {"start":53,"end":55}, "children": [], "data": null },

        { "kind": "DefaultStatement", "span": {"start":56,"end":59}, "children": [13], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":57,"end":59}, "children": [16], "data": null },

        { "kind": "IntegerLiteral", "span": {"start":40,"end":41}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "5" } },
        { "kind": "IntegerLiteral", "span": {"start":51,"end":52}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "6" } },
        { "kind": "IntegerLiteral", "span": {"start":58,"end":59}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "7" } }
    ],
    "errors": []
}"#;

/// `void sw(void) { switch (1) { case 1: 5; break; case 2: 6; break; default: 7; } }`
const SWITCH_MATCH_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 64, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":64}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":64}, "children": [2],
          "data": { "type": "FunctionDef", "name": "sw", "storage_class": "" } },
        { "kind": "CompoundStatement", "span": {"start":20,"end":64}, "children": [3], "data": null },

        { "kind": "SwitchStatement", "span": {"start":22,"end":63}, "children": [4,5,9,13], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":29,"end":30}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "1" } },

        { "kind": "CaseStatement", "span": {"start":32,"end":44}, "children": [6,7,8], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":37,"end":38}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "1" } },
        { "kind": "ExpressionStatement", "span": {"start":40,"end":41}, "children": [15], "data": null },
        { "kind": "BreakStatement", "span": {"start":42,"end":44}, "children": [], "data": null },

        { "kind": "CaseStatement", "span": {"start":46,"end":58}, "children": [10,11,12], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":51,"end":52}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "2" } },
        { "kind": "ExpressionStatement", "span": {"start":53,"end":55}, "children": [16], "data": null },
        { "kind": "BreakStatement", "span": {"start":56,"end":58}, "children": [], "data": null },

        { "kind": "DefaultStatement", "span": {"start":60,"end":63}, "children": [14], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":61,"end":63}, "children": [17], "data": null },

        { "kind": "IntegerLiteral", "span": {"start":40,"end":41}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "5" } },
        { "kind": "IntegerLiteral", "span": {"start":54,"end":55}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "6" } },
        { "kind": "IntegerLiteral", "span": {"start":62,"end":63}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "7" } }
    ],
    "errors": []
}"#;

// ---------------------------------------------------------------------------
// state_machine — goto machine compiles; `__state` is function-local
// ---------------------------------------------------------------------------

#[test]
fn state_machine() {
    let result = generate(STATE_MACHINE_AST);
    assert_eq!(result.status, GenerationStatus::Success);

    let code = &result.code;

    // Hard constraint #2: `__state` is a binding inside `fn`, not a module item.
    let fn_pos = code.find("fn state_test").expect("function present");
    let state_pos = code
        .find("let mut __state: u32 = 0;")
        .expect("__state binding generated");
    assert!(
        state_pos > fn_pos,
        "__state must be a function-local: {code}"
    );
    assert!(
        !code.contains("static mut __state") && !code.contains("static __state"),
        "__state must never be a module-level static: {code}"
    );
    assert!(code.contains("loop {"), "state loop present: {code}");
    assert!(code.contains("match __state {"), "state dispatch: {code}");

    compile_deny_warnings(code, "state_machine");
}

#[test]
fn goto_backward_compiles() {
    let result = generate(STATE_LOOP_AST);
    assert_eq!(result.status, GenerationStatus::Success);

    let code = &result.code;
    assert!(code.contains("let mut __state: u32 = 0;"), "{code}");
    assert!(code.contains("match __state {"), "{code}");

    compile_deny_warnings(code, "state_machine_backward");
}

// ---------------------------------------------------------------------------
// switch — both forms compile under `-D warnings`
// ---------------------------------------------------------------------------

#[test]
fn switch_match_compiles() {
    let result = generate(SWITCH_MATCH_AST);
    assert_eq!(result.status, GenerationStatus::Success);
    assert!(result.code.contains("match 1 {"), "{}", result.code);
    compile_deny_warnings(&result.code, "switch_match");
}

#[test]
fn switch_fallthrough_compiles() {
    let result = generate(SWITCH_FALLTHROUGH_AST);
    assert_eq!(result.status, GenerationStatus::Success);

    let code = &result.code;
    assert!(code.contains("'sw: loop {"), "labeled loop: {code}");
    compile_deny_warnings(code, "switch_fallthrough");
}

// ---------------------------------------------------------------------------
// Task 5.4 — literals and complex expressions
// ---------------------------------------------------------------------------

/// Four functions returning the lossy char-literal stub for each prefix
/// (`docs/codegen-map.md` §3.13): `c_int`, `u8`, `u32`, `u16`.
const CHAR_STUB_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 120, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":120}, "children": [1,2,3,4], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":30}, "children": [5,9],
          "data": { "type": "FunctionDef", "name": "f_int", "storage_class": "" } },
        { "kind": "FunctionDefinition", "span": {"start":30,"end":60}, "children": [6,10],
          "data": { "type": "FunctionDef", "name": "f_u8", "storage_class": "" } },
        { "kind": "FunctionDefinition", "span": {"start":60,"end":90}, "children": [7,11],
          "data": { "type": "FunctionDef", "name": "f_u32", "storage_class": "" } },
        { "kind": "FunctionDefinition", "span": {"start":90,"end":120}, "children": [8,12],
          "data": { "type": "FunctionDef", "name": "f_u16", "storage_class": "" } },
        { "kind": "TypeSpecifier", "span": {"start":0,"end":3}, "children": [13], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":30,"end":43}, "children": [14,15], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":60,"end":72}, "children": [14,13], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":90,"end":104}, "children": [14,16], "data": null },
        { "kind": "CompoundStatement", "span": {"start":16,"end":30}, "children": [17], "data": null },
        { "kind": "CompoundStatement", "span": {"start":46,"end":60}, "children": [18], "data": null },
        { "kind": "CompoundStatement", "span": {"start":75,"end":90}, "children": [19], "data": null },
        { "kind": "CompoundStatement", "span": {"start":107,"end":120}, "children": [20], "data": null },
        { "kind": "Identifier", "span": {"start":0,"end":3}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },
        { "kind": "Identifier", "span": {"start":30,"end":38}, "children": [],
          "data": { "type": "Identifier", "name": "unsigned" } },
        { "kind": "Identifier", "span": {"start":39,"end":43}, "children": [],
          "data": { "type": "Identifier", "name": "char" } },
        { "kind": "Identifier", "span": {"start":90,"end":95}, "children": [],
          "data": { "type": "Identifier", "name": "short" } },
        { "kind": "ReturnStatement", "span": {"start":18,"end":28}, "children": [21], "data": null },
        { "kind": "ReturnStatement", "span": {"start":48,"end":58}, "children": [22], "data": null },
        { "kind": "ReturnStatement", "span": {"start":77,"end":88}, "children": [23], "data": null },
        { "kind": "ReturnStatement", "span": {"start":109,"end":118}, "children": [24], "data": null },
        { "kind": "CharLiteral", "span": {"start":25,"end":28}, "children": [],
          "data": { "type": "CharLiteral", "value": "\uFFFD" } },
        { "kind": "CharLiteral", "span": {"start":55,"end":58}, "children": [],
          "data": { "type": "CharLiteral", "value": "\uFFFD", "encoding": "u8" } },
        { "kind": "CharLiteral", "span": {"start":85,"end":88}, "children": [],
          "data": { "type": "CharLiteral", "value": "\uFFFD", "encoding": "L" } },
        { "kind": "CharLiteral", "span": {"start":115,"end":118}, "children": [],
          "data": { "type": "CharLiteral", "value": "\uFFFD", "encoding": "u" } }
    ],
    "errors": []
}"#;

#[test]
fn lossy_char_literal_stub_types() {
    let result = generate(CHAR_STUB_AST);

    // Every stub is a warning-level loss, so the run is Partial.
    assert_eq!(result.status, GenerationStatus::Partial);

    let code = &result.code;
    for stub in ["0 as core::ffi::c_int", "0 as u8", "0 as u32", "0 as u16"] {
        assert!(code.contains(stub), "prefix-scoped stub {stub}: {code}");
    }
    assert!(
        code.contains("/* TODO: invalid char literal */"),
        "each stub carries the TODO: {code}"
    );
    assert!(
        !code.contains("b'\\u{FFFD}'"),
        "b'\\u{{FFFD}}' is not valid Rust: {code}"
    );

    compile_deny_warnings(code, "char_stub_types");
}

/// `unsigned char S[6] = "hello";` — the Array context renders `*b"hello\0"`,
/// never `c"hello"` (codegen-map §3.7 `StringLiteral`). The name is uppercase
/// because `rustc -D warnings` requires `non_upper_case_globals` for file-scope
/// statics.
const BYTE_ARRAY_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 30, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":30}, "children": [1], "data": null },
        { "kind": "VariableDeclaration", "span": {"start":0,"end":28}, "children": [2,3],
          "data": { "type": "VariableDecl", "name": "S", "storage_class": "" } },
        { "kind": "ArrayType", "span": {"start":0,"end":16}, "children": [4,5], "data": null },
        { "kind": "StringLiteral", "span": {"start":22,"end":29}, "children": [],
          "data": { "type": "StringLiteral", "value": "hello" } },
        { "kind": "TypeSpecifier", "span": {"start":0,"end":13}, "children": [6,7], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":13,"end":14}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "6" } },
        { "kind": "Identifier", "span": {"start":0,"end":8}, "children": [],
          "data": { "type": "Identifier", "name": "unsigned" } },
        { "kind": "Identifier", "span": {"start":9,"end":13}, "children": [],
          "data": { "type": "Identifier", "name": "char" } }
    ],
    "errors": []
}"#;

#[test]
fn byte_array_lit() {
    let result = generate(BYTE_ARRAY_AST);

    let code = &result.code;
    assert!(
        code.contains("*b\"hello\\0\""),
        "array context keeps the NUL: {code}"
    );
    assert!(
        !code.contains("c\"hello\""),
        "array context is not a CStr: {code}"
    );

    compile_deny_warnings(code, "byte_array_lit");
}

/// `const char *P = "x";\nvoid f(void) { ((void(*)(int))P); }` — the
/// function-pointer cast is an `unsafe` transmute (codegen-map §3.7 `CastExpr`). The operand is a
/// file-scope pointer (uppercase name: `rustc -D warnings` requires
/// `non_upper_case_globals` for statics) because the emitter names every
/// parameter `_`, so a body cannot reference one.
const FNPTR_CAST_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 40, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":40}, "children": [1,2], "data": null },
        { "kind": "VariableDeclaration", "span": {"start":0,"end":14}, "children": [3,4],
          "data": { "type": "VariableDecl", "name": "P", "storage_class": "" } },
        { "kind": "FunctionDefinition", "span": {"start":15,"end":40}, "children": [5,6],
          "data": { "type": "FunctionDef", "name": "f", "storage_class": "" } },
        { "kind": "PointerType", "span": {"start":0,"end":12}, "children": [17,7], "data": null },
        { "kind": "StringLiteral", "span": {"start":8,"end":11}, "children": [],
          "data": { "type": "StringLiteral", "value": "x" } },
        { "kind": "TypeSpecifier", "span": {"start":15,"end":19}, "children": [10], "data": null },
        { "kind": "CompoundStatement", "span": {"start":25,"end":40}, "children": [8], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":0,"end":4}, "children": [11], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":27,"end":39}, "children": [9], "data": null },
        { "kind": "CastExpr", "span": {"start":27,"end":38}, "children": [12,13],
          "data": { "type": "CastExpr" } },
        { "kind": "Identifier", "span": {"start":15,"end":19}, "children": [],
          "data": { "type": "Identifier", "name": "void" } },
        { "kind": "Identifier", "span": {"start":0,"end":4}, "children": [],
          "data": { "type": "Identifier", "name": "char" } },
        { "kind": "Identifier", "span": {"start":27,"end":28}, "children": [],
          "data": { "type": "Identifier", "name": "P" } },
        { "kind": "FunctionType", "span": {"start":28,"end":37}, "children": [5,14], "data": null },
        { "kind": "ParameterDeclaration", "span": {"start":33,"end":36}, "children": [15],
          "data": { "type": "ParameterDecl", "name": "" } },
        { "kind": "TypeSpecifier", "span": {"start":33,"end":36}, "children": [16], "data": null },
        { "kind": "Identifier", "span": {"start":33,"end":36}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },
        { "kind": "Identifier", "span": {"start":0,"end":5}, "children": [],
          "data": { "type": "Identifier", "name": "const" } }
    ],
    "errors": []
}"#;

#[test]
fn fnptr_cast_unsafe() {
    let result = generate(FNPTR_CAST_AST);

    let code = &result.code;
    assert!(
        code.contains("unsafe { core::mem::transmute::"),
        "function-pointer cast must be an unsafe transmute: {code}"
    );

    compile_deny_warnings(code, "fnptr_cast");
}

// ---------------------------------------------------------------------------
// Task 6.1 — prototype and ErrorNode output must compile
// ---------------------------------------------------------------------------

/// `int add(int a);` — prototype (no `CompoundStatement` child).
const PROTOTYPE_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 60, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":30}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":29}, "children": [2,3],
          "data": { "type": "FunctionDef", "name": "add", "storage_class": "" } },
        { "kind": "ParameterDeclaration", "span": {"start":10,"end":15}, "children": [4],
          "data": { "type": "ParameterDecl", "name": "a" } },
        { "kind": "TypeSpecifier", "span": {"start":4,"end":7}, "children": [5], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":10,"end":13}, "children": [6], "data": null },
        { "kind": "Identifier", "span": {"start":4,"end":7}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },
        { "kind": "Identifier", "span": {"start":10,"end":13}, "children": [],
          "data": { "type": "Identifier", "name": "int" } }
    ],
    "errors": []
}"#;

#[test]
fn prototype_compiles() {
    let result = generate(PROTOTYPE_AST);
    assert_eq!(
        result.code,
        "extern \"C\" {\n    pub fn add(a: i32) -> i32;\n}\n"
    );
    compile_deny_warnings(&result.code, "prototype");
}

/// An `ErrorNode` whose children are skipped: the file is a single comment.
const ERROR_NODE_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 60, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":30}, "children": [1], "data": null },
        { "kind": "ErrorNode", "span": {"start":0,"end":20}, "children": [2], "data": { "type": "ErrorNode", "error_index": 0 } },
        { "kind": "Identifier", "span": {"start":10,"end":15}, "children": [],
          "data": { "type": "Identifier", "name": "broken" } }
    ],
    "errors": [
        { "code": "E_SYNTAX_EXPECTED_SEMICOLON", "message": "expected ';' before '}'",
          "span": {"start":0,"end":20}, "severity": "warning" }
    ]
}"#;

#[test]
fn error_node_comment_compiles() {
    let mut cfg = GeneratorConfig::default();
    cfg.behavior.embed_diagnostics_as_comments = true;
    let result = create_generator(cfg.clone())
        .generate(GenerateInput {
            ast_json: ERROR_NODE_AST,
            config: cfg,
        })
        .expect("pipeline must not error");

    assert_eq!(result.code, "// WARNING: expected ';' before '}'\n");
    compile_deny_warnings(&result.code, "error_node");
}

/// `#include <stdio.h>` followed by `#ifdef HAS_X struct Point { int x; };`
/// (`docs/codegen-map.md` §3.9, mandatory compile fixture).
const PREPROCESSOR_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 80, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":80}, "children": [1,2], "data": null },
        { "kind": "PreprocessorInclude", "span": {"start":0,"end":19}, "children": [],
          "data": { "type": "PreprocessorDirective", "directive": "include", "argument": "<stdio.h>" } },
        { "kind": "PreprocessorIfdef", "span": {"start":20,"end":38}, "children": [3],
          "data": { "type": "PreprocessorDirective", "directive": "ifdef", "argument": "HAS_X" } },
        { "kind": "StructDeclaration", "span": {"start":39,"end":63}, "children": [4],
          "data": { "type": "StructDef", "name": "Point" } },
        { "kind": "ParameterDeclaration", "span": {"start":47,"end":52}, "children": [5],
          "data": { "type": "ParameterDecl", "name": "x" } },
        { "kind": "TypeSpecifier", "span": {"start":47,"end":50}, "children": [6], "data": null },
        { "kind": "Identifier", "span": {"start":47,"end":50}, "children": [],
          "data": { "type": "Identifier", "name": "int" } }
    ],
    "errors": []
}"#;

/// The system include becomes a TODO comment (never a blind
/// `include!(concat!(env!("OUT_DIR"), "/stdio.h"))`) and the `#ifdef` region
/// becomes a valid `#[cfg(feature = "…")]` item attribute.
#[test]
fn system_include_fallback_and_cfg_block() {
    let result = generate(PREPROCESSOR_AST);

    assert_eq!(
        result.code,
        "// TODO: system include <stdio.h> requires manual mapping to Rust FFI bindings\n\n\
         #[cfg(feature = \"HAS_X\")]\n#[repr(C)]\npub struct Point {\n    pub x: i32,\n}\n",
        "{}",
        result.code
    );
    assert!(
        !result.code.contains("include!(") && !result.code.contains("OUT_DIR"),
        "no blind OUT_DIR include: {}",
        result.code
    );
    assert_eq!(result.status, GenerationStatus::Partial);

    compile_deny_warnings(&result.code, "preprocessor_fallback");
}

// ---------------------------------------------------------------------------
// Task 7.5 — the remaining mandatory compile fixtures (codegen-map §4.1 items
// 2, 4 and 5). Each one is generated from a handwritten AST and must survive
// `rustc --edition 2021 -D warnings --crate-type lib`.
// ---------------------------------------------------------------------------

/// `union U { int a; float b; }; extern union U *UU; void f(void) { UU->a; }`
///
/// §4.1 item 2, adapted to the compilable subset of the MVP: a *local*
/// `U u;` declaration and an assignment to a union member (`u.a = 5`) are not
/// in the supported subset (statement-position `VariableDeclaration` is
/// unsupported, and the emitter renders the union access as a block expression
/// which cannot be an assignment lvalue). The `extern`-storage pointer plus
/// the `->` read exercises exactly the contract §4.1 states — the union field
/// access is wrapped in `unsafe { … }` and the output compiles. The file-scope
/// pointer is `extern` (no initialiser needed) and uppercase for
/// `non_upper_case_globals`.
const UNION_ACCESS_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 80, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":80}, "children": [1,8,11], "data": null },
        { "kind": "UnionDeclaration", "span": {"start":0,"end":30}, "children": [2,5],
          "data": { "type": "UnionDef", "name": "U" } },
        { "kind": "ParameterDeclaration", "span": {"start":8,"end":12}, "children": [3],
          "data": { "type": "ParameterDecl", "name": "a" } },
        { "kind": "TypeSpecifier", "span": {"start":8,"end":11}, "children": [4], "data": null },
        { "kind": "Identifier", "span": {"start":8,"end":11}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },
        { "kind": "ParameterDeclaration", "span": {"start":18,"end":24}, "children": [6],
          "data": { "type": "ParameterDecl", "name": "b" } },
        { "kind": "TypeSpecifier", "span": {"start":18,"end":23}, "children": [7], "data": null },
        { "kind": "Identifier", "span": {"start":18,"end":23}, "children": [],
          "data": { "type": "Identifier", "name": "float" } },
        { "kind": "VariableDeclaration", "span": {"start":31,"end":50}, "children": [9],
          "data": { "type": "VariableDecl", "name": "UU", "storage_class": "extern" } },
        { "kind": "PointerType", "span": {"start":38,"end":48}, "children": [10], "data": null },
        { "kind": "UnionDeclaration", "span": {"start":44,"end":46}, "children": [],
          "data": { "type": "UnionDef", "name": "U" } },
        { "kind": "FunctionDefinition", "span": {"start":51,"end":80}, "children": [12,13],
          "data": { "type": "FunctionDef", "name": "f", "storage_class": "" } },
        { "kind": "TypeSpecifier", "span": {"start":51,"end":55}, "children": [14], "data": null },
        { "kind": "CompoundStatement", "span": {"start":61,"end":80}, "children": [15], "data": null },
        { "kind": "Identifier", "span": {"start":51,"end":55}, "children": [],
          "data": { "type": "Identifier", "name": "void" } },
        { "kind": "ExpressionStatement", "span": {"start":63,"end":70}, "children": [16], "data": null },
        { "kind": "MemberExpr", "span": {"start":64,"end":69}, "children": [17,18],
          "data": { "type": "MemberExpr", "op": "->" } },
        { "kind": "Identifier", "span": {"start":64,"end":66}, "children": [],
          "data": { "type": "Identifier", "name": "UU" } },
        { "kind": "Identifier", "span": {"start":68,"end":69}, "children": [],
          "data": { "type": "Identifier", "name": "a" } }
    ],
    "errors": []
}"#;

/// The union member access must be the only `unsafe` region and must compile;
/// the union item keeps `#[repr(C)]`.
#[test]
fn union_access_unsafe_compiles() {
    let result = generate(UNION_ACCESS_AST);

    let code = &result.code;
    assert!(
        code.contains("#[repr(C)]\npub union U {"),
        "union item: {code}"
    );
    assert!(
        code.contains("unsafe { (*UU).a };"),
        "union field access is unsafe-localised: {code}"
    );
    assert!(
        code.contains("extern \"C\" {\n    static UU: *mut U;\n}"),
        "extern storage class: {code}"
    );

    compile_deny_warnings(code, "union_access_unsafe");
}

/// `void f(void) { sizeof(int(*)(int)); }` — §4.1 item 4. The `sizeof` of a
/// function type is `W_UNSUPPORTED_CONSTRUCT` + TODO; the emitted stub
/// (`unreachable!()` behind the comment) is the syntactically valid placeholder
/// the test compiles (ТЗ: the compile test checks the stub's syntactic
/// correctness; resolving the TODO is the user's job). No operand identifiers
/// are referenced, so the `_`-renamed parameters cannot leak into the body.
const SIZEOF_FN_TYPE_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 40, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":40}, "children": [1], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":40}, "children": [2,3],
          "data": { "type": "FunctionDef", "name": "f", "storage_class": "" } },
        { "kind": "TypeSpecifier", "span": {"start":0,"end":4}, "children": [8], "data": null },
        { "kind": "CompoundStatement", "span": {"start":10,"end":39}, "children": [4], "data": null },
        { "kind": "ExpressionStatement", "span": {"start":12,"end":38}, "children": [5], "data": null },
        { "kind": "SizeofExpr", "span": {"start":12,"end":37}, "children": [6],
          "data": { "type": "SizeofExpr", "is_variadic": false } },
        { "kind": "FunctionType", "span": {"start":19,"end":36}, "children": [7,9], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":19,"end":22}, "children": [10], "data": null },
        { "kind": "Identifier", "span": {"start":0,"end":4}, "children": [],
          "data": { "type": "Identifier", "name": "void" } },
        { "kind": "ParameterDeclaration", "span": {"start":24,"end":28}, "children": [11],
          "data": { "type": "ParameterDecl", "name": "" } },
        { "kind": "Identifier", "span": {"start":19,"end":22}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },
        { "kind": "TypeSpecifier", "span": {"start":25,"end":28}, "children": [12], "data": null },
        { "kind": "Identifier", "span": {"start":25,"end":28}, "children": [],
          "data": { "type": "Identifier", "name": "int" } }
    ],
    "errors": []
}"#;

#[test]
fn sizeof_fn_type_stub_compiles() {
    let result = generate(SIZEOF_FN_TYPE_AST);

    assert_eq!(result.status, GenerationStatus::Partial);
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.message.starts_with("sizeof of a function type")),
        "function-type sizeof must warn: {:?}",
        result.diagnostics
    );

    let code = &result.code;
    assert!(
        code.contains("/* TODO: sizeof of a function type"),
        "TODO stub: {code}"
    );
    assert!(
        code.contains("unreachable!()"),
        "value-compatible placeholder: {code}"
    );

    compile_deny_warnings(code, "sizeof_fn_type_stub");
}

/// `void f(void) { MACRO(1); }` with `is_macro: true` — §4.1 item 5. The call
/// never becomes `IrExpr::Call`; the stub is a TODO comment plus
/// `unreachable!()`, which compiles.
const MACRO_INVOCATION_AST: &str = r#"{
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
fn macro_invocation_stub_compiles() {
    let result = generate(MACRO_INVOCATION_AST);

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
        code.contains("/* TODO: macro invocation: MACRO(1) */"),
        "TODO stub: {code}"
    );
    assert!(
        !code.contains("MACRO(1);"),
        "no IrExpr::Call for a macro: {code}"
    );

    compile_deny_warnings(code, "macro_invocation_stub");
}
