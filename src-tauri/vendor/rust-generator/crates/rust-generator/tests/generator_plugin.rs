//! Tests for `GeneratorPlugin::generate` — defense-in-depth checks.
//!
//! Covers:
//! - Language check: unsupported language → `E_UNSUPPORTED_LANGUAGE`
//! - Version check: missing/null version → `E_SCHEMA_VALIDATION`
//! - Minor version mismatch → `I_MINOR_VERSION_MISMATCH` (Info diagnostic)
//! - Normal flow: valid input passes all checks

use rust_generator::diagnostics::{
    E_DESERIALIZATION, E_SCHEMA_VALIDATION, I_MINOR_VERSION_MISMATCH,
};
use rust_generator::{
    create_generator, validate_ast_json, GenerateInput, GenerationStatus, GeneratorConfig,
    GeneratorPlugin, ValidationError,
};

// ===========================================================================
// Helpers
// ===========================================================================

/// Minimal valid AST JSON that passes all checks.
fn valid_ast_json() -> &'static str {
    r#"{
        "version": "1.0",
        "language": "c",
        "source_length": 1000,
        "root": 0,
        "nodes": [
            {
                "kind": "TranslationUnit",
                "span": {"start": 0, "end": 100},
                "children": [],
                "data": null
            }
        ],
        "errors": []
    }"#
}

/// AST JSON with `version` set to `null` (absent key).
fn missing_version_ast() -> &'static str {
    r#"{"language":"c","source_length":1000,"root":0,"nodes":[{"kind":"TranslationUnit","span":{"start":0,"end":100},"children":[],"data":null}],"errors":[]}"#
}

/// AST JSON with `"version": ""` (empty string).
fn empty_version_ast() -> &'static str {
    r#"{"version":"","language":"c","source_length":1000,"root":0,"nodes":[{"kind":"TranslationUnit","span":{"start":0,"end":100},"children":[],"data":null}],"errors":[]}"#
}

/// AST JSON with unsupported language "cpp".
fn cpp_ast() -> &'static str {
    r#"{
        "version": "1.0",
        "language": "cpp",
        "source_length": 1000,
        "root": 0,
        "nodes": [
            {
                "kind": "TranslationUnit",
                "span": {"start": 0, "end": 100},
                "children": [],
                "data": null
            }
        ],
        "errors": []
    }"#
}

fn generator() -> Box<dyn GeneratorPlugin> {
    create_generator(GeneratorConfig::default())
}

// ===========================================================================
// Test: unsupported language → E_UNSUPPORTED_LANGUAGE
// ===========================================================================

#[test]
fn unsupported_language_cpp() {
    let result = generator().generate(GenerateInput {
        ast_json: cpp_ast(),
        config: GeneratorConfig::default(),
    });

    // Should return Err(GenerateError::UnsupportedLanguage)
    assert!(result.is_err(), "cpp should be unsupported");
    let err = result.unwrap_err();
    match &err {
        rust_generator::GenerateError::UnsupportedLanguage { found, .. } => {
            assert_eq!(found, "cpp");
        }
        _ => panic!("Expected UnsupportedLanguage error, got: {:?}", err),
    }
}

// ===========================================================================
// Test: missing version → E_SCHEMA_VALIDATION
// ===========================================================================

#[test]
fn missing_version_fails() {
    let result = generator().generate(GenerateInput {
        ast_json: missing_version_ast(),
        config: GeneratorConfig::default(),
    });

    assert!(result.is_err(), "Missing version should fail");
    match result.unwrap_err() {
        rust_generator::GenerateError::SchemaValidation(msg) => {
            assert!(
                msg.contains("version"),
                "Error should mention version: {}",
                msg
            );
        }
        other => panic!("Expected SchemaValidation error, got: {:?}", other),
    }
}

#[test]
fn empty_version_fails() {
    let result = generator().generate(GenerateInput {
        ast_json: empty_version_ast(),
        config: GeneratorConfig::default(),
    });

    assert!(result.is_err(), "Empty version should fail");
    match result.unwrap_err() {
        rust_generator::GenerateError::SchemaValidation(msg) => {
            assert!(
                msg.contains("version"),
                "Error should mention version: {}",
                msg
            );
        }
        other => panic!("Expected SchemaValidation error, got: {:?}", other),
    }
}

// ===========================================================================
// Test: missing language → E_SCHEMA_VALIDATION
// ===========================================================================

#[test]
fn missing_language_fails() {
    let json = r#"{"version":"1.0","source_length":1000,"root":0,"nodes":[{"kind":"TranslationUnit","span":{"start":0,"end":100},"children":[],"data":null}],"errors":[]}"#;
    let result = generator().generate(GenerateInput {
        ast_json: json,
        config: GeneratorConfig::default(),
    });

    assert!(result.is_err(), "Missing language should fail");
    match result.unwrap_err() {
        rust_generator::GenerateError::SchemaValidation(msg) => {
            assert!(
                msg.contains("language"),
                "Error should mention language: {}",
                msg
            );
        }
        other => panic!("Expected SchemaValidation error, got: {:?}", other),
    }
}

// ===========================================================================
// Test: version outside range → E_AST_VERSION_MISMATCH (via UnsupportedAstVersion)
// ===========================================================================

#[test]
fn version_2_0_fails() {
    let json = r#"{"version":"2.0","language":"c","source_length":1000,"root":0,"nodes":[{"kind":"TranslationUnit","span":{"start":0,"end":100},"children":[],"data":null}],"errors":[]}"#;
    let result = generator().generate(GenerateInput {
        ast_json: json,
        config: GeneratorConfig::default(),
    });

    assert!(result.is_err(), "Version 2.0 should be unsupported");
    match result.unwrap_err() {
        rust_generator::GenerateError::UnsupportedAstVersion { found, .. } => {
            assert_eq!(found, "2.0");
        }
        other => panic!("Expected UnsupportedAstVersion error, got: {:?}", other),
    }
}

// ===========================================================================
// Test: minor version mismatch produces Info diagnostic
// ===========================================================================

#[test]
fn minor_version_mismatch_info_diagnostic() {
    // Version "1.2" is in range [1.0..∞), passes major check, but has minor mismatch.
    // The JSON schema requires version == "1.0" exactly, so this will also
    // produce a schema validation error — but the Info diagnostic about minor
    // mismatch must still be present.
    let json = r#"{"version":"1.2","language":"c","source_length":1000,"root":0,"nodes":[{"kind":"TranslationUnit","span":{"start":0,"end":100},"children":[],"data":null}],"errors":[]}"#;
    let result = generator().generate(GenerateInput {
        ast_json: json,
        config: GeneratorConfig::default(),
    });

    // Should succeed (Error diagnostic about schema goes into diagnostics)
    assert!(
        result.is_ok(),
        "Minor version should still pass: {:?}",
        result.err()
    );
    let gen_result = result.unwrap();
    assert!(
        gen_result.metadata.ast_version == "1.2",
        "Should report AST version 1.2"
    );

    // Check for the Info diagnostic about minor version mismatch
    let minor_diag = gen_result
        .diagnostics
        .iter()
        .find(|d| d.code == I_MINOR_VERSION_MISMATCH);
    assert!(
        minor_diag.is_some(),
        "Should have minor version mismatch diagnostic, got: {:?}",
        gen_result.diagnostics
    );
    let diag = minor_diag.unwrap();
    assert_eq!(diag.severity, rust_generator::Severity::Info);

    // The schema validation error about version mismatch is also present
    let schema_diag = gen_result
        .diagnostics
        .iter()
        .find(|d| d.code == E_SCHEMA_VALIDATION);
    assert!(
        schema_diag.is_some(),
        "Should also have schema validation diagnostic, got: {:?}",
        gen_result.diagnostics
    );
}

// ===========================================================================
// Test: valid AST passes all checks
// ===========================================================================

#[test]
fn valid_ast_passes_all_checks() {
    let result = generator().generate(GenerateInput {
        ast_json: valid_ast_json(),
        config: GeneratorConfig::default(),
    });

    assert!(result.is_ok(), "Valid AST should pass: {:?}", result.err());
    let gen_result = result.unwrap();
    assert_eq!(
        gen_result.status,
        GenerationStatus::Success,
        "Valid AST should have Success status"
    );
    assert_eq!(
        gen_result.metadata.target_language, "rust",
        "Should target rust"
    );
    assert_eq!(
        gen_result.metadata.source_language, "c",
        "Should be C source"
    );
}

// ===========================================================================
// Test: check order — language is checked before version
// ===========================================================================

#[test]
fn language_check_before_version_check() {
    // Version "2.0" with language "cpp" — both are wrong, but
    // the first check (language) should trigger first.
    let json = r#"{"version":"2.0","language":"cpp","source_length":1000,"root":0,"nodes":[{"kind":"TranslationUnit","span":{"start":0,"end":100},"children":[],"data":null}],"errors":[]}"#;
    let result = generator().generate(GenerateInput {
        ast_json: json,
        config: GeneratorConfig::default(),
    });

    // Should be UnsupportedLanguage (not UnsupportedAstVersion)
    assert!(result.is_err());
    match result.unwrap_err() {
        rust_generator::GenerateError::UnsupportedLanguage { found, .. } => {
            assert_eq!(found, "cpp");
        }
        other => panic!(
            "Expected UnsupportedLanguage (language checked first), got: {:?}",
            other
        ),
    }
}

// ===========================================================================
// Test: schema validation / deserialization errors become diagnostics
// ===========================================================================

#[test]
fn schema_validation_error_becomes_diagnostic() {
    // The schema requires `version == "1.0"` exactly: "1.5" is inside the
    // supported version range [1.0..∞) (passes the version check) but fails
    // schema validation — which must become a diagnostic, not a fatal error.
    let json = r#"{"version":"1.5","language":"c","source_length":1000,"root":0,"nodes":[{"kind":"TranslationUnit","span":{"start":0,"end":100},"children":[],"data":null}],"errors":[]}"#;
    let result = generator().generate(GenerateInput {
        ast_json: json,
        config: GeneratorConfig::default(),
    });

    // 1.5 is in range [1.0..∞), passes version check, but fails schema validation
    assert!(
        result.is_ok(),
        "1.5 should pass version check: {:?}",
        result.err()
    );
    let gen_result = result.unwrap();
    // Schema validation error becomes a diagnostic, not a fatal error
    assert!(
        !gen_result.diagnostics.is_empty(),
        "Should have schema validation diagnostic"
    );
    let schema_diag = gen_result
        .diagnostics
        .iter()
        .find(|d| d.code == E_SCHEMA_VALIDATION);
    assert!(
        schema_diag.is_some(),
        "Should have schema validation diagnostic, got: {:?}",
        gen_result.diagnostics
    );
}

// ===========================================================================
// Test: deserialization error becomes diagnostic
// ===========================================================================

#[test]
fn deserialization_error_becomes_diagnostic() {
    // Invalid JSON — fails at step 1 of parse_and_validate
    let json = "not json at all {{{";
    let result = generator().generate(GenerateInput {
        ast_json: json,
        config: GeneratorConfig::default(),
    });

    assert!(
        result.is_ok(),
        "Invalid JSON should produce diagnostic, not Err"
    );
    let gen_result = result.unwrap();
    let deser_diag = gen_result
        .diagnostics
        .iter()
        .find(|d| d.code == E_DESERIALIZATION);
    assert!(
        deser_diag.is_some(),
        "Should have deserialization diagnostic, got: {:?}",
        gen_result.diagnostics
    );
    assert_eq!(
        deser_diag.unwrap().severity,
        rust_generator::Severity::Error
    );
}

// ===========================================================================
// Test: generate_to_writer stub
// ===========================================================================

#[test]
fn generate_to_writer_returns_empty_code() {
    let mut buf: Vec<u8> = Vec::new();
    let result = generator().generate_to_writer(
        GenerateInput {
            ast_json: valid_ast_json(),
            config: GeneratorConfig::default(),
        },
        &mut buf,
    );

    assert!(
        result.is_ok(),
        "generate_to_writer should succeed: {:?}",
        result.err()
    );
    let gen_result = result.unwrap();
    assert!(
        gen_result.code.is_empty(),
        "generate_to_writer should return empty code"
    );
}

// ===========================================================================
// Test: describe returns metadata
// ===========================================================================

#[test]
fn describe_returns_metadata() {
    let info = rust_generator::describe(&GeneratorConfig::default());
    assert_eq!(info.generator, "rust-generator");
    assert_eq!(info.target_language, "rust");
    assert!(!info.version.is_empty());
    assert!(!info.supported_sources.is_empty());
}

// ===========================================================================
// `validate_ast_json` — public API (generator-api.md §3.5)
// ===========================================================================

#[test]
fn validate_ast_json_valid_returns_full_info() {
    let info = validate_ast_json(valid_ast_json()).expect("valid AST must pass");
    assert_eq!(info.language, "c");
    assert_eq!(info.version, "1.0");
    assert_eq!(info.node_count, 1);
    assert_eq!(info.kind_counts.get("TranslationUnit").copied(), Some(1));
    assert!(info.supported, "c / 1.0 ∈ supported_sources()");
}

#[test]
fn validate_ast_json_invalid_json_maps_to_validation_error() {
    let err = validate_ast_json("not json").expect_err("must fail");
    assert!(matches!(err, ValidationError::InvalidJson(_)), "{err}");
}

#[test]
fn validate_ast_json_major_version_2_is_schema_error() {
    // `ast-schema.json` v1.0 pins `"version": "1.0"` via `const` — a 2.x AST
    // fails schema validation in `validate_ast_json`; the MAJOR-range check
    // (`E_UNSUPPORTED_AST_VERSION`) lives in `generate` (checked pre-schema).
    let ast = valid_ast_json().replace("\"version\": \"1.0\"", "\"version\": \"2.0\"");
    let err = validate_ast_json(&ast).expect_err("2.0 must be rejected by the 1.0 schema");
    assert!(matches!(err, ValidationError::SchemaMismatch(_)), "{err}");
}

#[test]
fn validate_ast_json_cpp_is_schema_error() {
    // Schema v1.0 pins `"language": "c"` via `const`; `cpp` never reaches the
    // `supported` computation (generator-level `E_UNSUPPORTED_LANGUAGE` is a
    // `generate` concern).
    let err = validate_ast_json(cpp_ast()).expect_err("cpp must be rejected by the c-only schema");
    assert!(matches!(err, ValidationError::SchemaMismatch(_)), "{err}");
}
