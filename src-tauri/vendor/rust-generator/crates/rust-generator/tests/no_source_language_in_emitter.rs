//! Architectural invariant: the emitter depends only on the IR and the config.
//!
//! The emitter (`src/emitter/`) must not import the source node model
//! (`crate::ast`) or the language-specific lowering branches
//! (`crate::mapping::sources`). It is allowed to depend only on
//! `crate::mapping::ir` (the language-agnostic IR) and `crate::config`.
//!
//! This test scans every emitter source file for forbidden references and,
//! additionally, runs a smoke check that the wired emitter streams an empty
//! `IrModule` into a writer as empty output.

use std::fs;
use std::path::{Path, PathBuf};

/// Files the emitter is required to provide.
const REQUIRED_FILES: &[&str] = &["mod.rs", "writer.rs", "indent.rs", "keywords.rs"];

/// Module paths the emitter is forbidden to reference.
///
/// Each entry is a substring that would appear in a real dependency on the
/// source-language layer.
const FORBIDDEN: &[&str] = &["crate::ast", "::ast::", "mapping::sources", "::sources::"];

fn emitter_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("emitter")
}

/// Collect every `.rs` file under `dir` recursively.
fn collect_rs(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).expect("emitter/ directory must exist") {
        let path = entry.expect("read_dir entry").path();
        if path.is_dir() {
            out.extend(collect_rs(&path));
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    out
}

/// Return the text of a file with `//` / `//!` / `///` comments stripped so
/// that prose in doc comments cannot trigger a false positive. Only real code
/// (imports, paths) is kept.
fn code_only(source: &str) -> String {
    source
        .lines()
        .map(|line| match line.find("//") {
            Some(idx) => &line[..idx],
            None => line,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn emitter_has_no_source_language_imports() {
    let dir = emitter_dir();
    let files = collect_rs(&dir);
    assert!(
        !files.is_empty(),
        "emitter/ must contain at least one source file"
    );

    // Required files must all be present.
    for required in REQUIRED_FILES {
        let path = dir.join(required);
        assert!(path.exists(), "emitter/{required} is required but missing");
    }

    // No file may reference the forbidden modules.
    for path in &files {
        let source = fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let code = code_only(&source);

        for token in FORBIDDEN {
            assert!(
                !code.contains(token),
                "emitter file {} references forbidden {token:?}; the emitter \
                 may only depend on crate::mapping::ir and crate::config",
                path.display()
            );
        }
    }
}

#[test]
fn emitter_streams_empty_module_as_empty_output() {
    use rust_generator::emitter::emit_module;
    use rust_generator::mapping::ir::IrModule;
    use rust_generator::GeneratorConfig;

    // DoD smoke check: an empty IR walks to empty code, with no I/O error.
    let mut buf: Vec<u8> = Vec::new();
    let result = emit_module(&IrModule::default(), &GeneratorConfig::default(), &mut buf);
    assert!(result.is_ok(), "emitter must not fail on an empty module");
    assert!(buf.is_empty(), "empty module must emit empty code");
}
