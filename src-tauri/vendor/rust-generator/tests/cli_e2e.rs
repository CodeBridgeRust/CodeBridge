//! CLI e2e tests (`assert_cmd`) — exit-code coverage per ТЗ §10.4 and
//! `docs/diagnostics.md` §5.2/§6, plus the config priority (CLI > env > TOML >
//! defaults), the `describe --json` contract and the task 7.4 E2E pipeline:
//! `sample.c` → `c-parser-cli` → `rust-generator-cli` → `rustc --deny warnings`.
//!
//! Run with: `cargo test -p rust-generator-cli --test cli_e2e`.

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/cli_e2e")
        .join(name)
}

fn cli() -> Command {
    Command::cargo_bin("rust-generator").expect("CLI binary must be built")
}

// ---------------------------------------------------------------------------
// Exit code 0 — success
// ---------------------------------------------------------------------------

#[test]
fn generate_success_exits_0() {
    cli()
        .arg("generate")
        .arg(fixture("valid.json"))
        .assert()
        .success()
        .code(0);
}

#[test]
fn validate_success_exits_0() {
    cli()
        .arg("validate")
        .arg(fixture("valid.json"))
        .assert()
        .success()
        .code(0);
}

#[test]
fn describe_exits_0() {
    cli().arg("describe").assert().success().code(0);
}

// ---------------------------------------------------------------------------
// Exit code 1 — fatal / I/O
// ---------------------------------------------------------------------------

#[test]
fn missing_input_file_exits_1() {
    cli()
        .arg("generate")
        .arg(fixture("does_not_exist.json"))
        .assert()
        .code(1);
}

#[test]
fn unwritable_output_exits_1() {
    cli()
        .arg("generate")
        .arg(fixture("valid.json"))
        .arg("-o")
        .arg("/nonexistent-dir-for-cli-e2e/out.rs")
        .assert()
        .code(1);
}

// ---------------------------------------------------------------------------
// Exit code 2 — argument errors
// ---------------------------------------------------------------------------

#[test]
fn missing_ast_argument_exits_2() {
    cli().arg("generate").assert().code(2);
}

#[test]
fn no_subcommand_exits_2() {
    cli().assert().code(2);
}

/// `--include-comments` was removed from the MVP CLI (ТЗ §0.5): it must be
/// rejected as an unknown flag, not silently accepted.
#[test]
fn include_comments_flag_is_absent_exits_2() {
    cli()
        .arg("generate")
        .arg(fixture("valid.json"))
        .arg("--include-comments")
        .assert()
        .code(2);
}

#[test]
fn invalid_edition_value_exits_2() {
    cli()
        .arg("generate")
        .arg(fixture("valid.json"))
        .arg("--edition")
        .arg("2018")
        .assert()
        .code(2);
}

// ---------------------------------------------------------------------------
// Exit code 3 — AST incompatible
// ---------------------------------------------------------------------------

#[test]
fn unsupported_language_exits_3() {
    cli()
        .arg("generate")
        .arg(fixture("bad_language.json"))
        .assert()
        .code(3);
}

#[test]
fn unsupported_ast_version_exits_3() {
    cli()
        .arg("generate")
        .arg(fixture("bad_version.json"))
        .assert()
        .code(3);
}

#[test]
fn invalid_json_exits_3() {
    cli()
        .arg("generate")
        .arg(fixture("invalid_json.json"))
        .assert()
        .code(3);
}

/// Unknown `kind` without `--allow-unsupported` is `E_UNKNOWN_NODE_KIND` → 3.
#[test]
fn unknown_kind_without_allow_unsupported_exits_3() {
    cli()
        .arg("generate")
        .arg(fixture("unknown_kind.json"))
        .assert()
        .code(3);
}

#[test]
fn validate_incompatible_ast_exits_3() {
    cli()
        .arg("validate")
        .arg(fixture("bad_language.json"))
        .assert()
        .code(3);
}

// ---------------------------------------------------------------------------
// Exit code 4 — unsupported constructs / warnings
// ---------------------------------------------------------------------------

/// `W_UNSUPPORTED_CONSTRUCT` exits 4 even without `--fail-on-warning`.
#[test]
fn unsupported_construct_exits_4() {
    cli()
        .arg("generate")
        .arg(fixture("unsupported.json"))
        .assert()
        .code(4);
}

/// A plain warning exits 0 by default and 4 with `--fail-on-warning`.
#[test]
fn warning_exits_0_without_fail_on_warning() {
    cli()
        .arg("generate")
        .arg(fixture("preprocessor.json"))
        .assert()
        .success()
        .code(0);
}

#[test]
fn warning_with_fail_on_warning_exits_4() {
    cli()
        .arg("generate")
        .arg(fixture("preprocessor.json"))
        .arg("--fail-on-warning")
        .assert()
        .code(4);
}

// ---------------------------------------------------------------------------
// Config priority: CLI > env > TOML > defaults
// ---------------------------------------------------------------------------

/// `fail_on_warning` is observable through the exit code, so the three layers
/// are checked through it on the same warning-producing fixture.
#[test]
fn config_priority_cli_beats_env_beats_toml() {
    let toml = fixture("config_fail_on_warning.toml");
    let ast = fixture("preprocessor.json");

    // TOML beats defaults.
    cli()
        .arg("generate")
        .arg(&ast)
        .arg("--config")
        .arg(&toml)
        .assert()
        .code(4);

    // env beats TOML.
    cli()
        .arg("generate")
        .arg(&ast)
        .arg("--config")
        .arg(&toml)
        .env("RUST_GENERATOR_FAIL_ON_WARNING", "0")
        .assert()
        .code(0);

    // CLI beats env.
    cli()
        .arg("generate")
        .arg(&ast)
        .arg("--config")
        .arg(&toml)
        .env("RUST_GENERATOR_FAIL_ON_WARNING", "0")
        .arg("--fail-on-warning")
        .assert()
        .code(4);
}

/// An invalid env value warns (`W_CONFIG_INVALID_ENV`) and falls back to the
/// next lower layer (TOML here), without changing the exit code by itself.
#[test]
fn invalid_env_warns_and_falls_back_to_toml() {
    cli()
        .arg("generate")
        .arg(fixture("preprocessor.json"))
        .arg("--config")
        .arg(fixture("config_fail_on_warning.toml"))
        .env("RUST_GENERATOR_FAIL_ON_WARNING", "maybe")
        .assert()
        .code(4)
        .stderr(predicate::str::contains("W_CONFIG_INVALID_ENV"));
}

// ---------------------------------------------------------------------------
// `describe --json`
// ---------------------------------------------------------------------------

/// DoD: `max_ast_version` is present as `null`, not an omitted key.
#[test]
fn describe_json_keeps_null_max_ast_version() {
    let output = cli()
        .arg("describe")
        .arg("--json")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let text = String::from_utf8_lossy(&output).into_owned();
    let info: serde_json::Value =
        serde_json::from_str(&text).expect("describe --json must be JSON");
    let source = info["supported_sources"]
        .as_array()
        .expect("supported_sources array");
    assert_eq!(source.len(), 1);
    let source = &source[0];
    assert_eq!(source["language"], "c");
    assert_eq!(source["min_ast_version"], "1.0");
    assert!(
        source.get("max_ast_version").is_some(),
        "max_ast_version key must be present"
    );
    assert!(source["max_ast_version"].is_null());
    assert!(!info["supported_kinds"].as_array().unwrap().is_empty());
}

// ---------------------------------------------------------------------------
// Task 7.4 — E2E pipeline: sample.c → c-parser-cli → rust-generator-cli → rustc
// ---------------------------------------------------------------------------

fn e2e_fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/e2e")
        .join(name)
}

/// Compile `source` with `rustc --deny warnings`; any warning is a failure
/// (ТЗ §35 / decision #35).
fn compile_with_rustc(source: &Path, out: &Path) {
    let output = Command::new("rustc")
        .arg("--edition")
        .arg("2021")
        .arg("-D")
        .arg("warnings")
        .arg("--crate-type")
        .arg("lib")
        .arg("--emit=metadata")
        .arg("-o")
        .arg(out)
        .arg(source)
        .output()
        .expect("rustc must be available in PATH");

    assert!(
        output.status.success(),
        "rustc rejected {}:\n--- stderr ---\n{}",
        source.display(),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// `c-parser` is a separate module (ТЗ §1.4: it is not developed or changed
/// here), so the pipeline test runs it only when it is installed; otherwise the
/// test reports that it cannot prove the cross-module half of the chain.
fn c_parser_cli() -> Option<Command> {
    match Command::new("c-parser-cli").arg("--help").output() {
        Ok(_) => Some(Command::new("c-parser-cli")),
        Err(_) => None,
    }
}

#[test]
fn e2e_pipeline_sample_c_to_compilable_rust() {
    let Some(parser) = c_parser_cli() else {
        eprintln!("c-parser-cli is not installed: E2E pipeline test skipped");
        return;
    };

    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("e2e_pipeline");
    fs::create_dir_all(&dir).expect("CARGO_TARGET_TMPDIR must be writable");

    // 1. `c-parser-cli parse` — the AST JSON is the only cross-module protocol.
    let mut parser = parser;
    let ast = dir.join("sample.ast.json");
    parser
        .arg("parse")
        .arg(e2e_fixture("sample.c"))
        .arg("--pretty")
        .arg("-o")
        .arg(&ast)
        .assert()
        .success();

    // 2. The parser output is conformant to `docs/ast-schema.json` (the N×M
    //    shape contract) and declares the language this generator supports.
    cli()
        .arg("validate")
        .arg(&ast)
        .assert()
        .success()
        .code(0)
        .stdout(predicate::str::contains("language: c"));

    // 3. `rust-generator-cli generate` — a warning-only run exits 0, a
    //    `W_UNSUPPORTED_CONSTRUCT` run exits 4 (ТЗ §10.4); both are green here
    //    because the emitted code is still complete.
    let rs = dir.join("sample.rs");
    let output = cli()
        .arg("generate")
        .arg(&ast)
        .arg("-o")
        .arg(&rs)
        .output()
        .expect("CLI must run");
    assert!(
        matches!(output.status.code(), Some(0) | Some(4)),
        "generate exited {:?} (stderr: {})",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );

    let generated = fs::read_to_string(&rs).expect("generated file must be readable");
    assert_eq!(
        generated,
        fs::read_to_string(e2e_fixture("sample.expected.rs"))
            .expect("golden file must be readable"),
        "pipeline output drifted from the golden file"
    );

    // 4. The emitted Rust compiles warning-free (ТЗ §35 / decision #35).
    compile_with_rustc(&rs, &dir.join("sample.rmeta"));
}

/// The CLI half of the chain must accept a handwritten fixture — the same JSON
/// shape a mock parser (any future `X-parser`) would send, without `c-parser`
/// ever having produced it.
#[test]
fn e2e_cli_accepts_handwritten_mock_fixture() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("e2e_mock_fixture");
    fs::create_dir_all(&dir).expect("CARGO_TARGET_TMPDIR must be writable");

    let json = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/mock_parser")
        .join("minimal_main.ast.json");

    cli()
        .arg("validate")
        .arg(&json)
        .assert()
        .success()
        .code(0)
        .stdout(predicate::str::contains("supported: true"));

    let rs = dir.join("minimal_main.rs");
    let output = cli()
        .arg("generate")
        .arg(&json)
        .arg("-o")
        .arg(&rs)
        .output()
        .expect("CLI must run");
    assert!(
        matches!(output.status.code(), Some(0) | Some(4)),
        "generate exited {:?} (stderr: {})",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    compile_with_rustc(&rs, &dir.join("minimal_main.rmeta"));
}

/// The whole chain must be reproducible: the same source parsed twice yields
/// the same AST JSON, and the same AST JSON emitted twice yields the same code
/// (ТЗ §13.17 / decision #17 determinism contract, verified through the CLI).
#[test]
fn e2e_pipeline_is_deterministic() {
    let Some(parser) = c_parser_cli() else {
        eprintln!("c-parser-cli is not installed: determinism test skipped");
        return;
    };

    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("e2e_determinism");
    fs::create_dir_all(&dir).expect("CARGO_TARGET_TMPDIR must be writable");
    let source = e2e_fixture("sample.c");

    let mut first = parser;
    let ast_a = dir.join("a.ast.json");
    first
        .arg("parse")
        .arg(&source)
        .arg("--pretty")
        .arg("-o")
        .arg(&ast_a)
        .assert()
        .success();

    let mut second = c_parser_cli().expect("parser was found above");
    let ast_b = dir.join("b.ast.json");
    second
        .arg("parse")
        .arg(&source)
        .arg("--pretty")
        .arg("-o")
        .arg(&ast_b)
        .assert()
        .success();

    assert_eq!(
        fs::read_to_string(&ast_a).expect("AST JSON a must be readable"),
        fs::read_to_string(&ast_b).expect("AST JSON b must be readable"),
        "c-parser output is not reproducible for the same source"
    );

    let rs_a = dir.join("a.rs");
    let rs_b = dir.join("b.rs");
    for rs in [&rs_a, &rs_b] {
        let out = cli()
            .arg("generate")
            .arg(&ast_a)
            .arg("-o")
            .arg(rs)
            .output()
            .expect("CLI must run");
        assert!(
            matches!(out.status.code(), Some(0) | Some(4)),
            "generate exited {:?} (stderr: {})",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    assert_eq!(
        fs::read_to_string(&rs_a).expect("output a must be readable"),
        fs::read_to_string(&rs_b).expect("output b must be readable"),
        "emission is not reproducible through the CLI"
    );
}
