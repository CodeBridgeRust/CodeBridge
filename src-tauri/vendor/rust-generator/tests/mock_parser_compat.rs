//! Task 7.4 — mock-parser compatibility test (ТЗ §16.11, `docs/ast-compatibility.md` §8).
//!
//! Proof of N×M readiness: the generator must accept schema-conformant AST JSON
//! that is **not** produced by `c-parser`. Every fixture below is handwritten —
//! it was authored by hand for this test, not emitted by the parser — and each
//! one is validated against `docs/ast-schema.json`, lowered, emitted and compiled
//! with `rustc --edition 2021 -D warnings`.
//!
//! Fixtures (`tests/fixtures/mock_parser/`, all handwritten, not `c-parser` output):
//!
//! | File                              | Handwritten marker                                        |
//! |-----------------------------------|-----------------------------------------------------------|
//! | `minimal_main.ast.json`           | `TypeSpecifier` child is an `Identifier` node; `data: null` |
//! | `pointer_arith.ast.json`          | `extern` pointer + `IndexExpr` over it                    |
//! | `struct_and_enum.ast.json`        | node `12` (`Identifier int`) is reused by three parents — a DAG, which `c-parser`'s arena tree output cannot produce |
//! | `call_and_assign.ast.json`        | nodes `4`, `5`, `7` all point at node `9` (DAG reuse)     |
//! | `char_literal_stub.ast.json`      | `CharLiteral.value` carries the source quotes; explicit `"suffix": null` |
//! | `typedef_and_string_array.ast.json` | array length matches the C string incl. the NUL         |
//!
//! Snapshot gate (§8.2 p.3): each fixture's emitted code and its diagnostics are
//! frozen as `insta` snapshots in `tests/snapshots/` — the reference output the
//! cross-parser contract guarantees, so any drift in lowering/emission is visible.
//!
//! Wired as the `mock_parser_compat` test target of the `rust-generator` crate
//! (`[[test]]` in `crates/rust-generator/Cargo.toml`).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use rust_generator::{
    create_generator, validate_ast_json, GenerateInput, GenerationStatus, GeneratorConfig,
};

/// Every handwritten fixture, in the order they are documented in
/// `docs/ast-compatibility.md` §8.4.
const FIXTURES: &[&str] = &[
    "minimal_main.ast.json",
    "pointer_arith.ast.json",
    "struct_and_enum.ast.json",
    "call_and_assign.ast.json",
    "char_literal_stub.ast.json",
    "typedef_and_string_array.ast.json",
];

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/mock_parser")
}

fn read_fixture(name: &str) -> String {
    let path = fixture_dir().join(name);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("fixture {} must be readable ({e})", path.display()))
}

/// Compile `code` with `rustc --deny warnings`; any warning is a failure.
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
// Per-fixture proof: schema-conformant, accepted, compilable
// ---------------------------------------------------------------------------

#[test]
fn every_mock_fixture_passes_jsonschema_and_compiles() {
    let generator = create_generator(GeneratorConfig::default());

    for name in FIXTURES {
        let json = read_fixture(name);

        // 1. The mock output must pass the jsonschema gate — the only formal
        //    cross-parser contract (`docs/ast-schema.json` v1.0).
        let info = validate_ast_json(&json)
            .unwrap_or_else(|e| panic!("{name}: not schema-conformant: {e}"));
        assert_eq!(
            info.language, "c",
            "{name}: mock parser declares language c"
        );
        assert_eq!(info.version, "1.0", "{name}: schema version 1.0");
        assert!(info.supported, "{name}: language ∈ supported_sources()");
        assert!(
            info.unknown_kinds.is_empty(),
            "{name}: unknown kinds: {info:?}"
        );
        assert!(info.node_count > 0, "{name}: fixtures carry nodes");

        // 2. `generate` accepts it: Success or Partial only.
        let result = generator
            .generate(GenerateInput {
                ast_json: &json,
                config: GeneratorConfig::default(),
            })
            .unwrap_or_else(|e| panic!("{name}: pipeline must not error: {e}"));
        assert!(
            matches!(
                result.status,
                GenerationStatus::Success | GenerationStatus::Partial
            ),
            "{name}: unexpected status {:?}",
            result.status
        );
        assert!(!result.code.is_empty(), "{name}: generated code is empty");

        // 3. The emitted Rust compiles with `rustc --deny warnings`.
        compile_deny_warnings(&result.code, &name.replace('.', "_"));
    }
}

/// N×M requires determinism: identical AST JSON + configuration produces
/// identical output, regardless of which parser emitted the JSON.
#[test]
fn mock_output_is_deterministic() {
    let generator = create_generator(GeneratorConfig::default());

    for name in FIXTURES {
        let json = read_fixture(name);
        let first = generator
            .generate(GenerateInput {
                ast_json: &json,
                config: GeneratorConfig::default(),
            })
            .expect("pipeline must not error");
        let second = generator
            .generate(GenerateInput {
                ast_json: &json,
                config: GeneratorConfig::default(),
            })
            .expect("pipeline must not error");

        assert_eq!(
            first.code, second.code,
            "{name}: emission is not deterministic"
        );
        assert_eq!(
            serde_json::to_string(&first.diagnostics).expect("diagnostics are serialisable"),
            serde_json::to_string(&second.diagnostics).expect("diagnostics are serialisable"),
            "{name}: diagnostics are not deterministic"
        );
    }
}

/// The fixtures are not `c-parser` output: `c-parser` v1.0 emits a tree, so a
/// node referenced by two parents (a DAG) cannot appear in its output. At least
/// one fixture relies on that, which proves the generator resolves children
/// through the index map rather than assuming a tree.
#[test]
fn fixtures_are_not_c_parser_output() {
    let reused = FIXTURES.iter().filter(|name| {
        let json = read_fixture(name);
        let value: serde_json::Value = serde_json::from_str(&json).expect("fixture is JSON");
        let nodes = value["nodes"].as_array().expect("nodes array");
        let mut parents: HashMap<String, usize> = HashMap::new();
        for node in nodes {
            for child in node["children"].as_array().expect("children array") {
                let child = child.as_u64().expect("child id");
                *parents.entry(child.to_string()).or_insert(0) += 1;
            }
        }
        parents.values().any(|count| *count > 1)
    });

    assert!(
        reused.count() >= 1,
        "no fixture contains a node reused by two parents: fixtures would be indistinguishable from c-parser output"
    );
}

// ---------------------------------------------------------------------------
// Snapshot gate (§8.2 p.3)
// ---------------------------------------------------------------------------

/// Run the full pipeline for one fixture: validate → generate.
fn run_pipeline(json: &str) -> rust_generator::GenerateResult {
    validate_ast_json(json).expect("fixture must pass the jsonschema gate");
    create_generator(GeneratorConfig::default())
        .generate(GenerateInput {
            ast_json: json,
            config: GeneratorConfig::default(),
        })
        .expect("pipeline must not error")
}

/// Frozen reference output of every handwritten fixture (`§8.2 p.3`).
///
/// Snapshot names are the fixture stems, so a failure names the fixture.
#[test]
fn mock_output_matches_snapshots() {
    for name in FIXTURES {
        let json = read_fixture(name);
        let result = run_pipeline(&json);
        insta::assert_snapshot!(name.trim_end_matches(".ast.json"), &result.code);
    }
}

/// Diagnostics are part of the cross-parser contract too: a mock parser that
/// uses constructs the MVP does not lower must report them the same way
/// (`§8.2 p.3` covers the output, which includes what `generate` reported).
#[test]
fn mock_diagnostics_match_snapshot() {
    let mut report = serde_json::Map::new();
    for name in FIXTURES {
        let json = read_fixture(name);
        let result = run_pipeline(&json);
        report.insert(
            name.trim_end_matches(".ast.json").to_string(),
            serde_json::json!({
                "status": result.status,
                "diagnostics": result.diagnostics,
            }),
        );
    }
    insta::assert_snapshot!(
        "diagnostics",
        serde_json::to_string_pretty(&report).unwrap()
    );
}

/// The snapshot gate must cover every fixture that §8.4 documents: adding a
/// fixture without freezing its output leaves the cross-parser contract
/// unpinned, and §8.2 p.1 requires at least three fixtures.
#[test]
fn snapshot_gate_covers_every_documented_fixture() {
    assert!(
        FIXTURES.len() >= 3,
        "§8.2 p.1 requires at least 3 fixtures, found {}",
        FIXTURES.len()
    );

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let docs = fs::read_to_string(root.join("docs/ast-compatibility.md"))
        .expect("docs/ast-compatibility.md must be readable");

    for name in FIXTURES {
        assert!(docs.contains(name), "{name} is not listed in §8.4");

        let stem = name.trim_end_matches(".ast.json");
        let snapshot = root
            .join("tests/snapshots")
            .join(format!("mock_parser_compat__{stem}.snap"));
        assert!(
            snapshot.exists(),
            "{name} has no frozen snapshot at {} (run: INSTA_UPDATE=always cargo test -p rust-generator --test mock_parser_compat)",
            snapshot.display()
        );
    }
}

// ---------------------------------------------------------------------------
// MVP declaration gate (ТЗ §16.11 p.3)
// ---------------------------------------------------------------------------

#[test]
fn supported_sources_declares_only_c() {
    let generator = create_generator(GeneratorConfig::default());

    let sources = generator.supported_sources();
    assert_eq!(sources.len(), 1, "MVP declares exactly one source language");

    let source = &sources[0];
    assert_eq!(source.language, "c");
    assert_eq!(source.min_ast_version, "1.0");
    assert_eq!(source.max_ast_version, None);
    assert_eq!(generator.target_language(), "rust");

    // The MVP does not declare `cpp` / `python`, even though the N×M model and
    // the schema allow other parsers in the future.
    for future in ["cpp", "python", "rust", "go"] {
        assert!(
            !sources.iter().any(|s| s.language == future),
            "MVP must not declare {future} as a supported source"
        );
    }

    // `describe` (the `code-bridge` matching surface) reports the same view.
    let info = rust_generator::describe(&GeneratorConfig::default());
    assert_eq!(info.supported_sources.len(), 1);
    assert_eq!(info.supported_sources[0].language, "c");

    // Defense in depth: a schema-shaped mock AST from a hypothetical `cpp-parser`
    // is rejected at `generate`, not silently lowered through the C branch.
    let cpp_ast = r#"{
        "version": "1.0", "language": "cpp", "source_length": 15, "root": 0,
        "nodes": [
            { "kind": "TranslationUnit", "span": {"start":0,"end":15}, "children": [], "data": null }
        ],
        "errors": []
    }"#;
    let err = generator
        .generate(GenerateInput {
            ast_json: cpp_ast,
            config: GeneratorConfig::default(),
        })
        .expect_err("cpp must be rejected while MVP declares only c");
    assert!(
        matches!(
            err,
            rust_generator::GenerateError::UnsupportedLanguage { .. }
        ),
        "{err}"
    );
}
