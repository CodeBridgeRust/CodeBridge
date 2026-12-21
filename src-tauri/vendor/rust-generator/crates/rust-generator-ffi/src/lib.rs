//! FFI bindings for the Rust code generator (ТЗ §11,
//! `docs/integration-with-code-bridge.md` §4).
//!
//! The ABI boundary is JSON-only: byte buffers in, one null-terminated JSON
//! string out. Nothing more complex than `char *` and `size_t` crosses it, so
//! `String`, `Vec<Diagnostic>` and the IR stay inside the library.
//!
//! Three rules the whole module is built around:
//!
//! 1. **Panic safety.** Every entry point runs through `ffi_wrap_json`, which
//!    catches unwinding panics and turns them into an `E_INTERNAL_PANIC` JSON.
//!    A panic crossing `extern "C"` is UB and aborts the host process.
//! 2. **Ownership.** Returned strings are `CString`s handed over with
//!    `into_raw`; they must be released **only** by `rust_generator_free_string`
//!    (`CString::from_raw`), which returns the memory to the same allocator.
//! 3. **Input reading.** Buffers become slices through
//!    `std::slice::from_raw_parts` (ТЗ §24.7); a null pointer or invalid UTF-8
//!    is a diagnostic, never a panic.

use std::any::Any;
use std::ffi::CString;
use std::io::Write;
use std::os::raw::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};

use serde_json::{json, Value};

use rust_generator::{
    create_generator, describe as rust_describe, validate_ast_json as rust_validate, GenerateError,
    GenerateInput, GenerationStatus, GeneratorConfig, ValidationError,
};

use rust_generator::diagnostics as codes;

pub mod probe;

// ---------------------------------------------------------------------------
// Entry points (ТЗ §11.1)
// ---------------------------------------------------------------------------

/// Generates Rust source from an AST JSON and a `GeneratorConfig` JSON.
///
/// # Safety
/// - `ast_json_ptr` must point to `ast_json_len` readable bytes; a zero length
///   is rejected (ТЗ §11.2).
/// - `config_json_ptr` must point to `config_json_len` readable bytes; a zero
///   length means the default configuration, a null pointer is rejected.
///
/// # Returns
/// A `CString` allocated by this library; the caller must release it with
/// `rust_generator_free_string`. Never `null`.
#[no_mangle]
pub unsafe extern "C" fn rust_generator_generate(
    ast_json_ptr: *const u8,
    ast_json_len: usize,
    config_json_ptr: *const u8,
    config_json_len: usize,
) -> *mut c_char {
    ffi_wrap_json(move || {
        let ast = match unsafe { read_buffer(ast_json_ptr, ast_json_len, false) } {
            Ok(s) => s,
            Err(f) => return f.to_json(),
        };
        let config = match unsafe { read_config(config_json_ptr, config_json_len) } {
            Ok(c) => c,
            Err(f) => return f.to_json(),
        };
        generate_json(ast, &config)
    })
}

/// Validates an AST JSON against `ast-schema.json` v1.0.
///
/// # Safety
/// `ast_json_ptr` must point to `ast_json_len` readable bytes.
///
/// # Returns
/// A `CString` to be released with `rust_generator_free_string`. Never `null`.
#[no_mangle]
pub unsafe extern "C" fn rust_generator_validate(
    ast_json_ptr: *const u8,
    ast_json_len: usize,
) -> *mut c_char {
    ffi_wrap_json(move || {
        let ast = match unsafe { read_buffer(ast_json_ptr, ast_json_len, false) } {
            Ok(s) => s,
            Err(f) => return f.to_json(),
        };
        validate_json(ast)
    })
}

/// Returns generator metadata for `code-bridge` matching (ТЗ §11.3).
///
/// # Safety
/// `config_json_ptr` must point to `config_json_len` readable bytes; a zero
/// length means the default configuration, a null pointer is rejected.
///
/// # Returns
/// A `CString` to be released with `rust_generator_free_string`. Never `null`.
#[no_mangle]
pub unsafe extern "C" fn rust_generator_describe(
    config_json_ptr: *const u8,
    config_json_len: usize,
) -> *mut c_char {
    ffi_wrap_json(move || {
        let config = match unsafe { read_config(config_json_ptr, config_json_len) } {
            Ok(c) => c,
            Err(f) => return f.to_json(),
        };
        describe_json(&config)
    })
}

/// Releases a string returned by this library.
///
/// The memory belongs to the allocator that created it, so `free()` / `delete`
/// on these pointers is UB: only this function may release them.
///
/// # Safety
/// `ptr` must either be `null` or a pointer previously returned by one of the
/// `rust_generator_*` entry points, and must not be released twice.
#[no_mangle]
pub unsafe extern "C" fn rust_generator_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    unsafe { drop(CString::from_raw(ptr)) };
}

// ---------------------------------------------------------------------------
// Panic-safe wrapper (ТЗ §11.2)
// ---------------------------------------------------------------------------

/// Run `f` under `catch_unwind` and hand the resulting JSON to the caller as an
/// owned `CString`.
///
/// A panic raised anywhere inside `f` — including one from the emitter — is
/// converted into the `E_INTERNAL_PANIC` error shape, so nothing unwinds across
/// the `extern "C"` boundary.
///
/// The returned pointer must be released by `rust_generator_free_string`.
pub fn ffi_wrap_json<F>(f: F) -> *mut c_char
where
    F: FnOnce() -> String,
{
    let json = match catch_unwind(AssertUnwindSafe(f)) {
        Ok(s) => s,
        Err(payload) => panic_json(payload.as_ref()),
    };

    // `serde_json` escapes control characters, so the JSON is NUL-free; the
    // fallback keeps the contract valid even if a payload somehow was not.
    match CString::new(json) {
        Ok(s) => s.into_raw(),
        Err(_) => CString::new(error_json(
            codes::E_DESERIALIZATION,
            "output is not a C string",
        ))
        .expect("error JSON is NUL-free")
        .into_raw(),
    }
}

fn panic_json(payload: &(dyn Any + Send)) -> String {
    let msg = payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".to_string());
    error_json(
        codes::E_INTERNAL_PANIC,
        &format!("internal panic in rust-generator: {msg}"),
    )
}

// ---------------------------------------------------------------------------
// Input reading
// ---------------------------------------------------------------------------

/// Turn a `(ptr, len)` buffer into a UTF-8 string slice.
///
/// # Safety
/// `ptr` must point to `len` readable bytes for the duration of the call. Null
/// is reported as `E_INVALID_ARGUMENT` before anything is dereferenced.
unsafe fn read_buffer(
    ptr: *const u8,
    len: usize,
    allow_empty: bool,
) -> Result<&'static str, Failure> {
    if ptr.is_null() {
        return Err(Failure::new(
            codes::E_INVALID_ARGUMENT,
            "null pointer argument",
        ));
    }
    if len == 0 {
        // ТЗ §11.2: a zero length is legal only for an empty `config_json`.
        return if allow_empty {
            Ok("")
        } else {
            Err(Failure::new(
                codes::E_INVALID_ARGUMENT,
                "empty input buffer",
            ))
        };
    }

    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).map_err(|e| {
        Failure::new(
            codes::E_INVALID_UTF8,
            format!("invalid UTF-8 in input: {e}"),
        )
    })
}

/// Read and apply `config_json` (ТЗ §33 decision: the FFI config is parsed and
/// applied, not reserved). A zero-length buffer means the default
/// configuration; a null pointer is rejected by `read_buffer`.
unsafe fn read_config(ptr: *const u8, len: usize) -> Result<GeneratorConfig, Failure> {
    let text = unsafe { read_buffer(ptr, len, true) }?;
    if text.is_empty() {
        return Ok(GeneratorConfig::default());
    }
    serde_json::from_str::<GeneratorConfig>(text)
        .map_err(|e| Failure::new(codes::E_INVALID_CONFIG, format!("invalid config_json: {e}")))
}

// ---------------------------------------------------------------------------
// JSON bodies (ТЗ §11.3)
// ---------------------------------------------------------------------------

/// `generate`: `status` is `ok` / `partial`; a fatal error is `error` with
/// `code: null`. The code is collected from the streaming writer.
fn generate_json(ast: &str, config: &GeneratorConfig) -> String {
    let generator = create_generator(config.clone());
    let mut sink = Vec::new();
    let mut writer = ProbeWriter { sink: &mut sink };

    match generator.generate_to_writer(
        GenerateInput {
            ast_json: ast,
            config: config.clone(),
        },
        &mut writer,
    ) {
        Ok(result) => json!({
            "status": match result.status {
                GenerationStatus::Success => "ok",
                GenerationStatus::Partial => "partial",
            },
            "code": String::from_utf8_lossy(&sink).into_owned(),
            "diagnostics": result.diagnostics,
            "metadata": result.metadata,
        })
        .to_string(),
        Err(e) => error_json(error_code(&e), &e.to_string()),
    }
}

/// `validate`: `ast_info` summary.
fn validate_json(ast: &str) -> String {
    match rust_validate(ast) {
        Ok(info) => json!({
            "status": "ok",
            "ast_info": info,
            "diagnostics": [],
        })
        .to_string(),
        Err(e) => error_json(validation_code(&e), &e.to_string()),
    }
}

/// `describe`: metadata for `code-bridge` matching.
fn describe_json(config: &GeneratorConfig) -> String {
    let info = rust_describe(config);
    json!({
        "status": "ok",
        "generator": info.generator,
        "version": info.version,
        "target_language": info.target_language,
        "supported_sources": info.supported_sources,
        "supported_kinds": info.supported_kinds,
        "limitations": info.limitations,
    })
    .to_string()
}

/// The error shape of ТЗ §11.3 — always valid JSON, never `null`.
fn error_json(code: &str, message: &str) -> String {
    json!({
        "status": "error",
        "code": Value::Null,
        "diagnostics": [json!({
            "severity": "error",
            "code": code,
            "message": message,
        })],
        "metadata": {},
    })
    .to_string()
}

fn error_code(e: &GenerateError) -> &'static str {
    match e {
        GenerateError::UnsupportedAstVersion { .. } => codes::E_AST_VERSION_MISMATCH,
        GenerateError::UnsupportedLanguage { .. } => codes::E_UNSUPPORTED_LANGUAGE,
        GenerateError::SchemaValidation(_) => codes::E_SCHEMA_VALIDATION,
        GenerateError::Deserialization(_) => codes::E_DESERIALIZATION,
        GenerateError::AstErrorsFailed(_) => codes::E_AST_ERRORS_FAILED,
        GenerateError::Internal(_) => codes::E_INTERNAL_PANIC,
    }
}

fn validation_code(e: &ValidationError) -> &'static str {
    match e {
        ValidationError::InvalidJson(_) => codes::E_DESERIALIZATION,
        _ => codes::E_SCHEMA_VALIDATION,
    }
}

// ---------------------------------------------------------------------------
// Writer
// ---------------------------------------------------------------------------

/// Sink writer used by the FFI `generate` path.
///
/// When the test probe is armed, the first write panics — i.e. the panic is
/// raised *inside* the emitter and must be caught by `ffi_wrap_json` before it
/// reaches the ABI boundary (`tests/ffi_panic_safety.rs`).
struct ProbeWriter<'a> {
    sink: &'a mut Vec<u8>,
}

impl Write for ProbeWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if probe::armed() {
            panic!("simulated panic inside the emitter");
        }
        self.sink.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.sink.flush()
    }
}

// ---------------------------------------------------------------------------
// Failure inside the FFI layer
// ---------------------------------------------------------------------------

/// A failure at the FFI boundary: reported as JSON, never as a panic or `null`.
struct Failure {
    code: &'static str,
    message: String,
}

impl Failure {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    fn to_json(&self) -> String {
        error_json(self.code, &self.message)
    }
}
