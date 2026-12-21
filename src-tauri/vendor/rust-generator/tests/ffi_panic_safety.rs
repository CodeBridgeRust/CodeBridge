//! Task 7.3 — FFI panic safety (ТЗ §11.2, `docs/integration-with-code-bridge.md` §4.5).
//!
//! Run with: `cargo test -p rust-generator-ffi --test ffi_panic_safety`.
//!
//! The host process here is the test harness itself: if a panic crossed the
//! `extern "C"` boundary it would unwind through C frames (UB) and abort the
//! process, so every test that survives a panicking input proves the boundary
//! is guarded. Each returned string is released through
//! `rust_generator_free_string` — the only legal deallocator (ТЗ §11.2).

use std::ffi::CStr;
use std::os::raw::c_char;

use serde_json::Value;

use rust_generator_ffi::{
    ffi_wrap_json, probe, rust_generator_describe, rust_generator_free_string,
    rust_generator_generate, rust_generator_validate,
};

// ---------------------------------------------------------------------------
// Fixtures and helpers
// ---------------------------------------------------------------------------

/// `struct Point { int x; };` — produces emitted code, so the emitter writes
/// (and therefore can panic) during the FFI call.
const AST: &str = r#"{
    "version": "1.0", "language": "c", "source_length": 24, "root": 0,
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

/// Read the JSON the FFI returned and release the buffer through
/// `rust_generator_free_string`.
fn take_json(ptr: *mut c_char) -> Value {
    assert!(
        !ptr.is_null(),
        "FFI entry point must return JSON, never null"
    );
    let text = unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .expect("FFI output must be UTF-8");
    let value = serde_json::from_str::<Value>(text).expect("FFI output must be valid JSON");
    unsafe { rust_generator_free_string(ptr) };
    value
}

fn call_generate(ast: &[u8], config: &[u8]) -> Value {
    let ptr =
        unsafe { rust_generator_generate(ast.as_ptr(), ast.len(), config.as_ptr(), config.len()) };
    take_json(ptr)
}

fn call_validate(ast: &[u8]) -> Value {
    take_json(unsafe { rust_generator_validate(ast.as_ptr(), ast.len()) })
}

fn call_describe(config: &[u8]) -> Value {
    take_json(unsafe { rust_generator_describe(config.as_ptr(), config.len()) })
}

/// First diagnostic of an error-shaped response.
fn first_diagnostic(response: &Value) -> &Value {
    let diagnostics = response["diagnostics"]
        .as_array()
        .expect("error response must carry a diagnostics array");
    assert_eq!(
        diagnostics.len(),
        1,
        "error response must carry exactly one diagnostic"
    );
    &diagnostics[0]
}

// ---------------------------------------------------------------------------
// Panic safety (DoD)
// ---------------------------------------------------------------------------

#[test]
fn panic_inside_emitter_returns_e_internal_panic() {
    probe::arm();
    let response = call_generate(AST.as_bytes(), b"{}");
    probe::disarm();

    assert_eq!(response["status"], "error");
    assert!(
        response["code"].is_null(),
        "error responses carry `code: null`"
    );

    let d = first_diagnostic(&response);
    assert_eq!(d["severity"], "error");
    assert_eq!(d["code"], "E_INTERNAL_PANIC");
    let message = d["message"].as_str().unwrap();
    assert!(
        message.starts_with("internal panic in rust-generator:")
            && message.contains("simulated panic inside the emitter"),
        "panic message must name the boundary and carry the panic payload: {message}"
    );
}

#[test]
fn panic_does_not_cross_the_ffi_boundary_and_host_survives() {
    // The panic is caught inside the wrapper, so the process is still alive and
    // every later call behaves normally.
    probe::arm();
    let panicked = call_generate(AST.as_bytes(), b"{}");
    probe::disarm();

    assert_eq!(panicked["status"], "error");
    assert_eq!(first_diagnostic(&panicked)["code"], "E_INTERNAL_PANIC");

    let describe = call_describe(b"{}");
    assert_eq!(describe["status"], "ok");
    assert_eq!(describe["target_language"], "rust");

    let after = call_generate(AST.as_bytes(), b"{}");
    assert_eq!(after["status"], "ok");
    assert!(after["code"].as_str().unwrap().contains("struct Point"));
}

#[test]
fn ffi_wrap_json_catches_panics_before_the_abi_boundary() {
    let ptr = ffi_wrap_json(|| -> String { panic!("boom from the wrapped closure") });
    let response = take_json(ptr);

    assert_eq!(response["status"], "error");
    assert!(response["code"].is_null());
    let d = first_diagnostic(&response);
    assert_eq!(d["code"], "E_INTERNAL_PANIC");
    assert!(d["message"]
        .as_str()
        .unwrap()
        .contains("boom from the wrapped closure"));
}

#[test]
fn panic_payload_types_are_recovered() {
    // A `String` payload (the common `panic!("{}", msg)` case) must be reported
    // just like a `&str` one.
    let ptr = ffi_wrap_json(|| -> String { panic!("{}", "string panic payload") });
    let response = take_json(ptr);
    assert_eq!(first_diagnostic(&response)["code"], "E_INTERNAL_PANIC");
    assert!(first_diagnostic(&response)["message"]
        .as_str()
        .unwrap()
        .contains("string panic payload"));
}

// ---------------------------------------------------------------------------
// Input handling
// ---------------------------------------------------------------------------

#[test]
fn invalid_utf8_returns_e_invalid_utf8() {
    // `0xFF` is not a valid UTF-8 lead byte.
    let bad_ast = [0x7B, 0x22, 0x61, 0xFF, 0x22];
    let response = call_generate(&bad_ast, b"{}");

    assert_eq!(response["status"], "error");
    assert_eq!(first_diagnostic(&response)["code"], "E_INVALID_UTF8");

    let response = call_validate(&bad_ast);
    assert_eq!(first_diagnostic(&response)["code"], "E_INVALID_UTF8");
}

#[test]
fn invalid_config_json_returns_e_invalid_config() {
    let response = call_generate(AST.as_bytes(), b"{ not json }");
    assert_eq!(response["status"], "error");
    assert_eq!(first_diagnostic(&response)["code"], "E_INVALID_CONFIG");
}

#[test]
fn config_json_is_parsed_and_applied() {
    // `visibility = "crate"` changes the emitted code, proving the config is
    // applied and not merely accepted (ТЗ §33).
    let response = call_generate(AST.as_bytes(), br#"{"behavior":{"visibility":"crate"}}"#);
    assert_eq!(response["status"], "ok");
    let code = response["code"].as_str().unwrap();
    assert!(
        code.contains("crate struct Point"),
        "config not applied: {code}"
    );

    let default = call_generate(AST.as_bytes(), b"{}");
    assert!(default["code"]
        .as_str()
        .unwrap()
        .contains("pub struct Point"));
}

#[test]
fn null_pointers_and_zero_lengths_are_reported_not_dereferenced() {
    // Null AST pointer.
    let ptr = unsafe { rust_generator_generate(std::ptr::null(), 0, b"{}".as_ptr(), 2) };
    let response = take_json(ptr);
    assert_eq!(first_diagnostic(&response)["code"], "E_INVALID_ARGUMENT");

    // Zero-length AST buffer is rejected (only `config_json` may be empty).
    let response = call_generate(b"", b"{}");
    assert_eq!(first_diagnostic(&response)["code"], "E_INVALID_ARGUMENT");

    // Null config pointer is rejected (ТЗ §11.2: null pointers are checked).
    let ptr =
        unsafe { rust_generator_generate(AST.as_bytes().as_ptr(), AST.len(), std::ptr::null(), 0) };
    let response = take_json(ptr);
    assert_eq!(first_diagnostic(&response)["code"], "E_INVALID_ARGUMENT");

    // Zero-length config is legal and means the defaults (ТЗ §11.2).
    let response = call_generate(AST.as_bytes(), b"");
    assert_eq!(response["status"], "ok");
    assert!(response["code"]
        .as_str()
        .unwrap()
        .contains("pub struct Point"));

    // `free_string(null)` is a no-op, not a crash.
    unsafe { rust_generator_free_string(std::ptr::null_mut()) };
}

// ---------------------------------------------------------------------------
// Memory ownership
// ---------------------------------------------------------------------------

#[test]
fn strings_are_released_only_through_free_string() {
    // Parity `into_raw` / `from_raw`: every pointer returned by an entry point
    // is released by `rust_generator_free_string` and nothing else. A loop of
    // unpaired allocations would leak under valgrind/ASan (ТЗ §11.2 checklist).
    for _ in 0..256 {
        let ptr = unsafe {
            rust_generator_generate(AST.as_bytes().as_ptr(), AST.len(), b"{}".as_ptr(), 2)
        };
        assert!(!ptr.is_null());
        unsafe { rust_generator_free_string(ptr) };
    }
}
