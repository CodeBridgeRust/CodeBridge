//! Task 4.2 — C lowering of declaration items (ТЗ §13, `docs/codegen-map.md` §3.3–§3.4).
//!
//! Snapshot tests (AST JSON → emitted Rust) through the full public pipeline:
//! - `struct_empty`        — an empty `#[repr(C)]` struct gets `_opaque: [u8; 0]`.
//! - `struct_named`        — struct fields lowered through the shared type machinery.
//! - `anon_struct`         — an anonymous aggregate gets `AnonStructN` + `I_ANON_TYPE_GENERATED` (info, status stays `Success`).
//! - `enum_implicit`       — implicit enumerator values counted from 0.
//! - `enumerator_mixed`    — explicit and implicit values interleaved; the counter is local to the enum.
//! - `variable_storage`    — `static` / `extern` / plain storage-class routing.
//! - `variable_const`      — `storage_class == "const"` is a type qualifier artefact → `W_UNSUPPORTED_CONSTRUCT` (status `Partial`).

use rust_generator::diagnostics::{I_ANON_TYPE_GENERATED, W_UNSUPPORTED_CONSTRUCT};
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

/// `struct Empty { };`
const STRUCT_EMPTY_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 60, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":20}, "children": [1], "data": null },
        { "kind": "StructDeclaration", "span": {"start":0,"end":19}, "children": [],
          "data": { "type": "StructDef", "name": "Empty" } }
    ],
    "errors": []
}"#;

/// `struct Point { int x; };`
const STRUCT_NAMED_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 60, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":24}, "children": [1], "data": null },
        { "kind": "StructDeclaration", "span": {"start":0,"end":23}, "children": [2],
          "data": { "type": "StructDef", "name": "Point" } },
        { "kind": "ParameterDeclaration", "span": {"start":15,"end":20}, "children": [3],
          "data": { "type": "ParameterDecl", "name": "x" } },
        { "kind": "TypeSpecifier", "span": {"start":15,"end":18}, "children": [4], "data": null },
        { "kind": "Identifier", "span": {"start":15,"end":18}, "children": [],
          "data": { "type": "Identifier", "name": "int" } }
    ],
    "errors": []
}"#;

/// `struct { int a; };` — anonymous aggregate.
const ANON_STRUCT_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 60, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":20}, "children": [1], "data": null },
        { "kind": "StructDeclaration", "span": {"start":0,"end":19}, "children": [2],
          "data": { "type": "StructDef", "name": null } },
        { "kind": "ParameterDeclaration", "span": {"start":8,"end":13}, "children": [3],
          "data": { "type": "ParameterDecl", "name": "a" } },
        { "kind": "TypeSpecifier", "span": {"start":8,"end":11}, "children": [4], "data": null },
        { "kind": "Identifier", "span": {"start":8,"end":11}, "children": [],
          "data": { "type": "Identifier", "name": "int" } }
    ],
    "errors": []
}"#;

/// `enum Color { RED, GREEN, BLUE };`
const ENUM_IMPLICIT_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 80, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":40}, "children": [1], "data": null },
        { "kind": "EnumDeclaration", "span": {"start":0,"end":39}, "children": [2,3,4],
          "data": { "type": "EnumDef", "name": "Color" } },
        { "kind": "Enumerator", "span": {"start":13,"end":16}, "children": [],
          "data": { "type": "Enumerator", "name": "RED", "value": null } },
        { "kind": "Enumerator", "span": {"start":18,"end":23}, "children": [],
          "data": { "type": "Enumerator", "name": "GREEN", "value": null } },
        { "kind": "Enumerator", "span": {"start":25,"end":29}, "children": [],
          "data": { "type": "Enumerator", "name": "BLUE", "value": null } }
    ],
    "errors": []
}"#;

/// `enum E { A = 5, B, C = 10, D };`
const ENUMERATOR_MIXED_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 90, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":36}, "children": [1], "data": null },
        { "kind": "EnumDeclaration", "span": {"start":0,"end":35}, "children": [2,3,4,5],
          "data": { "type": "EnumDef", "name": "E" } },
        { "kind": "Enumerator", "span": {"start":10,"end":15}, "children": [],
          "data": { "type": "Enumerator", "name": "A", "value": "5" } },
        { "kind": "Enumerator", "span": {"start":17,"end":18}, "children": [],
          "data": { "type": "Enumerator", "name": "B", "value": null } },
        { "kind": "Enumerator", "span": {"start":20,"end":26}, "children": [],
          "data": { "type": "Enumerator", "name": "C", "value": "10" } },
        { "kind": "Enumerator", "span": {"start":28,"end":29}, "children": [],
          "data": { "type": "Enumerator", "name": "D", "value": null } }
    ],
    "errors": []
}"#;

/// `static int counter = 7;  extern int errno;  int global_var;`
const VARIABLE_STORAGE_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 120, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1,5,8], "data": null },

        { "kind": "VariableDeclaration", "span": {"start":0,"end":21}, "children": [2,3],
          "data": { "type": "VariableDecl", "name": "counter", "storage_class": "static" } },
        { "kind": "TypeSpecifier", "span": {"start":7,"end":10}, "children": [4], "data": null },
        { "kind": "IntegerLiteral", "span": {"start":19,"end":20}, "children": [],
          "data": { "type": "IntegerLiteral", "value": "7" } },
        { "kind": "Identifier", "span": {"start":7,"end":10}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },

        { "kind": "VariableDeclaration", "span": {"start":22,"end":36}, "children": [6],
          "data": { "type": "VariableDecl", "name": "errno", "storage_class": "extern" } },
        { "kind": "TypeSpecifier", "span": {"start":29,"end":32}, "children": [7], "data": null },
        { "kind": "Identifier", "span": {"start":29,"end":32}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },

        { "kind": "VariableDeclaration", "span": {"start":37,"end":51}, "children": [9],
          "data": { "type": "VariableDecl", "name": "global_var", "storage_class": "" } },
        { "kind": "TypeSpecifier", "span": {"start":41,"end":44}, "children": [10], "data": null },
        { "kind": "Identifier", "span": {"start":41,"end":44}, "children": [],
          "data": { "type": "Identifier", "name": "int" } }
    ],
    "errors": []
}"#;

/// `int x;` where the parser mislabels `const` as a storage class.
const VARIABLE_CONST_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 60, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":20}, "children": [1], "data": null },
        { "kind": "VariableDeclaration", "span": {"start":0,"end":12}, "children": [2],
          "data": { "type": "VariableDecl", "name": "x", "storage_class": "const" } },
        { "kind": "TypeSpecifier", "span": {"start":6,"end":9}, "children": [3], "data": null },
        { "kind": "Identifier", "span": {"start":6,"end":9}, "children": [],
          "data": { "type": "Identifier", "name": "int" } }
    ],
    "errors": []
}"#;

// ---------------------------------------------------------------------------
// struct_empty
// ---------------------------------------------------------------------------

#[test]
fn struct_empty() {
    let result = generate(STRUCT_EMPTY_AST);

    assert_eq!(result.status, GenerationStatus::Success);
    assert!(
        result.diagnostics.is_empty(),
        "named empty struct: no diagnostics"
    );
    assert_eq!(
        result.code, "#[repr(C)]\npub struct Empty {\n    pub _opaque: [u8; 0],\n}\n",
        "an empty #[repr(C)] struct must carry the synthetic _opaque field"
    );
}

// ---------------------------------------------------------------------------
// struct_named
// ---------------------------------------------------------------------------

#[test]
fn struct_named() {
    let result = generate(STRUCT_NAMED_AST);

    assert_eq!(result.status, GenerationStatus::Success);
    assert!(result.diagnostics.is_empty());
    assert_eq!(
        result.code, "#[repr(C)]\npub struct Point {\n    pub x: i32,\n}\n",
        "snapshot"
    );
}

// ---------------------------------------------------------------------------
// anon_struct
// ---------------------------------------------------------------------------

#[test]
fn anon_struct() {
    let result = generate(ANON_STRUCT_AST);

    assert_eq!(
        result.status,
        GenerationStatus::Success,
        "the generated-name note is info-level and must not degrade the status"
    );
    assert_eq!(
        result.code, "#[repr(C)]\npub struct AnonStruct1 {\n    pub a: i32,\n}\n",
        "anonymous aggregates get a deterministic AnonStructN name"
    );

    let anon: Vec<_> = result
        .diagnostics
        .iter()
        .filter(|d| d.code == I_ANON_TYPE_GENERATED)
        .collect();
    assert_eq!(anon.len(), 1, "exactly one I_ANON_TYPE_GENERATED info");
    assert_eq!(anon[0].node_kind.as_deref(), Some("StructDeclaration"));
}

// ---------------------------------------------------------------------------
// enum_implicit
// ---------------------------------------------------------------------------

#[test]
fn enum_implicit() {
    let result = generate(ENUM_IMPLICIT_AST);

    assert_eq!(result.status, GenerationStatus::Success);
    assert!(result.diagnostics.is_empty(), "named enum: no diagnostics");
    assert_eq!(
        result.code,
        "pub type Color = i32;\n\
         pub const RED: Color = 0;\n\
         pub const GREEN: Color = 1;\n\
         pub const BLUE: Color = 2;\n",
        "a C enum lowers to an integer alias plus one const per enumerator"
    );
}

// ---------------------------------------------------------------------------
// enumerator_mixed
// ---------------------------------------------------------------------------

#[test]
fn enumerator_mixed() {
    let result = generate(ENUMERATOR_MIXED_AST);

    assert_eq!(result.status, GenerationStatus::Success);
    assert!(result.diagnostics.is_empty());
    assert_eq!(
        result.code,
        "pub type E = i32;\n\
         pub const A: E = 5;\n\
         pub const B: E = 6;\n\
         pub const C: E = 10;\n\
         pub const D: E = 11;\n",
        "implicit values continue from the previous explicit value"
    );
}

// ---------------------------------------------------------------------------
// variable_storage
// ---------------------------------------------------------------------------

#[test]
fn variable_storage() {
    let result = generate(VARIABLE_STORAGE_AST);

    assert_eq!(result.status, GenerationStatus::Success);
    assert!(result.diagnostics.is_empty());
    assert_eq!(
        result.code,
        "pub static mut counter: i32 = 7;\n\n\
         extern \"C\" {\n    static errno: i32;\n}\n\n\
         pub static mut global_var: i32 = 0;\n",
        "static → Rust static, extern → extern block, plain → file-scope static"
    );
}

// ---------------------------------------------------------------------------
// variable_const
// ---------------------------------------------------------------------------

#[test]
fn variable_const() {
    let result = generate(VARIABLE_CONST_AST);

    assert_eq!(
        result.status,
        GenerationStatus::Partial,
        "a const storage class is an unsupported construct"
    );
    let warning = result
        .diagnostics
        .iter()
        .find(|d| d.code == W_UNSUPPORTED_CONSTRUCT)
        .expect("storage_class = const must produce W_UNSUPPORTED_CONSTRUCT");
    assert_eq!(warning.node_kind.as_deref(), Some("VariableDeclaration"));
    assert!(warning.message.contains("type qualifier"));
    // After the warning the declaration is lowered as a plain file-scope global.
    assert_eq!(result.code, "pub static mut x: i32 = 0;\n", "snapshot");
}

// ---------------------------------------------------------------------------
// prototype_heuristic
// ---------------------------------------------------------------------------

/// `int add(int a);` and `void log(void);` — `FunctionDefinition` nodes with no
/// `CompoundStatement` child (ТЗ §5.7 heuristic) → `IrItem::ExternFnDecl`.
const PROTOTYPE_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 120, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1,2], "data": null },
        { "kind": "FunctionDefinition", "span": {"start":0,"end":30}, "children": [3,4],
          "data": { "type": "FunctionDef", "name": "add", "storage_class": "" } },
        { "kind": "FunctionDefinition", "span": {"start":30,"end":60}, "children": [5],
          "data": { "type": "FunctionDef", "name": "log", "storage_class": "" } },
        { "kind": "ParameterDeclaration", "span": {"start":10,"end":15}, "children": [6],
          "data": { "type": "ParameterDecl", "name": "a" } },
        { "kind": "TypeSpecifier", "span": {"start":4,"end":7}, "children": [7], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":35,"end":38}, "children": [8], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":10,"end":13}, "children": [9], "data": null },
        { "kind": "Identifier", "span": {"start":4,"end":7}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },
        { "kind": "Identifier", "span": {"start":35,"end":38}, "children": [],
          "data": { "type": "Identifier", "name": "void" } },
        { "kind": "Identifier", "span": {"start":10,"end":13}, "children": [],
          "data": { "type": "Identifier", "name": "int" } }
    ],
    "errors": []
}"#;

#[test]
fn prototype_heuristic() {
    let result = generate(PROTOTYPE_AST);

    assert_eq!(result.status, GenerationStatus::Success);
    assert!(result.diagnostics.is_empty());
    assert_eq!(
        result.code,
        "extern \"C\" {\n    pub fn add(a: i32) -> i32;\n}\n\n\
         extern \"C\" {\n    pub fn log();\n}\n",
        "a prototype becomes an extern \"C\" declaration; named parameters keep their names; void emits no `-> ()`"
    );
}
