//! Task 4.1 — C lowering of basic types and pointers (ТЗ §13.3, §13.8).
//!
//! Snapshot tests (AST JSON → emitted Rust), run through the full public
//! pipeline (`generate`):
//! - `ptr_void` — `void *` → `*mut core::ffi::c_void`,
//!   `const void *` → `*const core::ffi::c_void`, `restrict` →
//!   `I_RESTRICT_IGNORED` (info, status stays `Success`).
//! - `typedef_chain`    — `typedef A B; typedef B C; …` resolves recursively.
//! - `vla_unsupported`  — `int a[n]` → `W_UNSUPPORTED_CONSTRUCT` + `Opaque`.
//! - `typedef_cycle`    — cyclic typedef chain is cut by the depth guard.

use rust_generator::diagnostics::{I_RESTRICT_IGNORED, W_UNSUPPORTED_CONSTRUCT};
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

/// AST for:
/// ```c
/// typedef void *vp;
/// typedef const void *cvp;
/// typedef int *restrict rp;
/// ```
const PTR_VOID_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 200, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":70}, "children": [1,5,10], "data": null },

        { "kind": "TypedefDeclaration", "span": {"start":0,"end":20}, "children": [2],
          "data": { "type": "TypedefDecl", "name": "vp" } },
        { "kind": "PointerType", "span": {"start":12,"end":19}, "children": [3], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":12,"end":16}, "children": [4], "data": null },
        { "kind": "Identifier", "span": {"start":12,"end":16}, "children": [],
          "data": { "type": "Identifier", "name": "void" } },

        { "kind": "TypedefDeclaration", "span": {"start":21,"end":45}, "children": [6],
          "data": { "type": "TypedefDecl", "name": "cvp" } },
        { "kind": "PointerType", "span": {"start":28,"end":44}, "children": [7,8], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":34,"end":38}, "children": [9], "data": null },
        { "kind": "Identifier", "span": {"start":28,"end":33}, "children": [],
          "data": { "type": "Identifier", "name": "const" } },
        { "kind": "Identifier", "span": {"start":34,"end":38}, "children": [],
          "data": { "type": "Identifier", "name": "void" } },

        { "kind": "TypedefDeclaration", "span": {"start":46,"end":70}, "children": [11],
          "data": { "type": "TypedefDecl", "name": "rp" } },
        { "kind": "PointerType", "span": {"start":54,"end":69}, "children": [12,13], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":54,"end":57}, "children": [14], "data": null },
        { "kind": "Identifier", "span": {"start":58,"end":66}, "children": [],
          "data": { "type": "Identifier", "name": "restrict" } },
        { "kind": "Identifier", "span": {"start":54,"end":57}, "children": [],
          "data": { "type": "Identifier", "name": "int" } }
    ],
    "errors": []
}"#;

const TYPEDEF_CHAIN_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 200, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":64}, "children": [1,4,6], "data": null },

        { "kind": "TypedefDeclaration", "span": {"start":0,"end":19}, "children": [2],
          "data": { "type": "TypedefDecl", "name": "base_t" } },
        { "kind": "TypeSpecifier", "span": {"start":8,"end":11}, "children": [3], "data": null },
        { "kind": "Identifier", "span": {"start":8,"end":11}, "children": [],
          "data": { "type": "Identifier", "name": "int" } },

        { "kind": "TypedefDeclaration", "span": {"start":20,"end":40}, "children": [5],
          "data": { "type": "TypedefDecl", "name": "mid_t" } },
        { "kind": "Identifier", "span": {"start":28,"end":34}, "children": [],
          "data": { "type": "Identifier", "name": "base_t" } },

        { "kind": "TypedefDeclaration", "span": {"start":41,"end":63}, "children": [7],
          "data": { "type": "TypedefDecl", "name": "final_t" } },
        { "kind": "Identifier", "span": {"start":49,"end":54}, "children": [],
          "data": { "type": "Identifier", "name": "mid_t" } }
    ],
    "errors": []
}"#;

/// AST for:
/// ```c
/// typedef int vla_t[n];   // n is a runtime variable → VLA
/// ```
const VLA_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 200, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":23}, "children": [1], "data": null },

        { "kind": "TypedefDeclaration", "span": {"start":0,"end":22}, "children": [2],
          "data": { "type": "TypedefDecl", "name": "vla_t" } },
        { "kind": "ArrayType", "span": {"start":8,"end":21}, "children": [3,4], "data": null },
        { "kind": "TypeSpecifier", "span": {"start":8,"end":11}, "children": [5], "data": null },
        { "kind": "Identifier", "span": {"start":12,"end":13}, "children": [],
          "data": { "type": "Identifier", "name": "n" } },
        { "kind": "Identifier", "span": {"start":8,"end":11}, "children": [],
          "data": { "type": "Identifier", "name": "int" } }
    ],
    "errors": []
}"#;

/// AST for a cyclic typedef chain (synthetic — C forbids this, the AST does
/// not): `typedef b_t a_t; typedef a_t b_t; typedef a_t c_t;`
const TYPEDEF_CYCLE_AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 200, "root": 0,
    "nodes": [
        { "kind": "TranslationUnit", "span": {"start":0,"end":60}, "children": [1,3,5], "data": null },

        { "kind": "TypedefDeclaration", "span": {"start":0,"end":19}, "children": [2],
          "data": { "type": "TypedefDecl", "name": "a_t" } },
        { "kind": "Identifier", "span": {"start":8,"end":11}, "children": [],
          "data": { "type": "Identifier", "name": "b_t" } },

        { "kind": "TypedefDeclaration", "span": {"start":20,"end":39}, "children": [4],
          "data": { "type": "TypedefDecl", "name": "b_t" } },
        { "kind": "Identifier", "span": {"start":28,"end":31}, "children": [],
          "data": { "type": "Identifier", "name": "a_t" } },

        { "kind": "TypedefDeclaration", "span": {"start":40,"end":59}, "children": [6],
          "data": { "type": "TypedefDecl", "name": "c_t" } },
        { "kind": "Identifier", "span": {"start":48,"end":51}, "children": [],
          "data": { "type": "Identifier", "name": "a_t" } }
    ],
    "errors": []
}"#;

// ---------------------------------------------------------------------------
// ptr_void
// ---------------------------------------------------------------------------

#[test]
fn ptr_void() {
    let result = generate(PTR_VOID_AST);

    assert_eq!(
        result.status,
        GenerationStatus::Success,
        "restrict is info-level and must not degrade the status"
    );
    assert_eq!(
        result.code,
        "pub type vp = *mut core::ffi::c_void;\n\n\
         pub type cvp = *const core::ffi::c_void;\n\n\
         pub type rp = *mut i32;\n",
        "snapshot"
    );

    let restrict: Vec<_> = result
        .diagnostics
        .iter()
        .filter(|d| d.code == I_RESTRICT_IGNORED)
        .collect();
    assert_eq!(restrict.len(), 1, "exactly one I_RESTRICT_IGNORED info");
    assert_eq!(restrict[0].node_kind.as_deref(), Some("PointerType"));
}

// ---------------------------------------------------------------------------
// typedef_chain
// ---------------------------------------------------------------------------

#[test]
fn typedef_chain() {
    let result = generate(TYPEDEF_CHAIN_AST);

    assert_eq!(result.status, GenerationStatus::Success);
    assert!(result.diagnostics.is_empty(), "clean chain: no diagnostics");
    assert_eq!(
        result.code,
        "pub type base_t = i32;\n\n\
         pub type mid_t = i32;\n\n\
         pub type final_t = i32;\n",
        "chains must resolve recursively to the underlying type"
    );
}

// ---------------------------------------------------------------------------
// vla_unsupported
// ---------------------------------------------------------------------------

#[test]
fn vla_unsupported() {
    let result = generate(VLA_AST);

    assert_eq!(result.status, GenerationStatus::Partial);
    assert_eq!(
        result.code,
        "pub type vla_t = /* opaque: variable-length array \
         (size 'n' is not a compile-time constant) */ ();\n",
        "snapshot"
    );

    let warning = result
        .diagnostics
        .iter()
        .find(|d| d.code == W_UNSUPPORTED_CONSTRUCT)
        .expect("VLA must produce W_UNSUPPORTED_CONSTRUCT");
    assert_eq!(warning.node_kind.as_deref(), Some("ArrayType"));
    assert!(warning.message.contains("variable-length array"));
}

// ---------------------------------------------------------------------------
// typedef_cycle — DepthLimit guard
// ---------------------------------------------------------------------------

#[test]
fn typedef_cycle() {
    let result = generate(TYPEDEF_CYCLE_AST);

    assert_eq!(result.status, GenerationStatus::Partial);
    let warning = result
        .diagnostics
        .iter()
        .find(|d| d.code == W_UNSUPPORTED_CONSTRUCT)
        .expect("cyclic chain must produce W_UNSUPPORTED_CONSTRUCT");
    assert!(warning.message.contains("resolution limit"));
    assert!(result.code.contains("/* opaque:"));
}
