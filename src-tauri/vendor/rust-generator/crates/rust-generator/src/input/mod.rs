//! Input pipeline: parse, validate, and index AST JSON.
//!
//! Pipeline:
//! 1. Extract `RawAstInfo` (version, language) from raw JSON
//! 2. Validate version ≠ null/"" and language ≠ null/"" → `E_SCHEMA_VALIDATION`
//! 3. Validate JSON against `ast-schema.json` v1.0 via jsonschema
//! 4. Deserialize JSON → `RawNode` via serde (two-step)
//! 5. Domain-level validation (spans, child indices, error indices)
//! 6. Two-step kind/data deserialization
//! 7. Kind/data consistency check
//! 8. Build `AstInfo` + node index
//!
//! All failures return `GenerateError::SchemaValidation` or domain-specific
//! `ValidationError`/`GenerateError` variants.

pub mod ast_info;
pub mod index;
pub mod schema;
pub mod validation;

use std::collections::HashMap;

use crate::ast::{AstError, Node, NodeData, NodeId, NodeKind};
pub use crate::error::AstInfo;
use crate::error::{AstInfo as PublicAstInfo, GenerateError};
pub use ast_info::build_ast_info;
pub use index::{build_node_index, resolve_child};
pub use schema::{schema_validator, validate_schema};
pub use validation::{
    validate_child_indices, validate_error_indices, validate_kind_data, validate_spans,
};

/// Raw AST metadata extracted before schema validation.
#[derive(Debug, Clone)]
pub struct RawAstInfo {
    pub version: Option<String>,
    pub language: Option<String>,
}

/// Parsed and validated AST — the output of the input pipeline.
#[derive(Debug, Clone)]
pub struct ParsedAst {
    /// Extracted metadata.
    pub info: PublicAstInfo,
    /// The deserialized AST root.
    pub node: Node,
    /// Number of errors in `ast.errors`.
    pub error_count: usize,
    /// `ast.errors[]` — the upstream parser's diagnostics, in array order.
    /// `ErrorNode.data.error_index` indexes into this slice.
    pub errors: Vec<AstError>,
    /// Node index: `NodeId` → position in `nodes` array.
    pub node_index: HashMap<NodeId, usize>,
    /// Each node's (NodeKind, Option<NodeData}) after step-2 deserialization.
    pub kind_data: Vec<(NodeKind, Option<NodeData>)>,
}

/// Full pipeline: parse and validate AST JSON.
///
/// Returns `Ok(ParsedAst)` on success, `Err(GenerateError)` on any failure.
pub fn parse_and_validate(json: &str) -> Result<ParsedAst, GenerateError> {
    // Stage 1: Extract RawAstInfo from raw JSON
    let raw_info = extract_raw_ast_info(json)?;

    // Stage 2: Validate version and language are non-empty
    if raw_info.version.as_ref().map_or(true, |v| v.is_empty()) {
        return Err(GenerateError::SchemaValidation(
            "AST 'version' is missing or empty".to_string(),
        ));
    }
    if raw_info.language.as_ref().map_or(true, |l| l.is_empty()) {
        return Err(GenerateError::SchemaValidation(
            "AST 'language' is missing or empty".to_string(),
        ));
    }

    // Stage 3: Validate JSON against schema
    validate_schema(json).map_err(GenerateError::SchemaValidation)?;

    // Stage 4: Deserialize JSON → Node (two-step)
    let node: Node = serde_json::from_str(json)
        .map_err(|e| GenerateError::Deserialization(format!("Failed to parse AST: {e}")))?;

    // Extract source_length from the JSON (it's part of the schema but not in Node)
    let source_length = extract_source_length(json).ok_or_else(|| {
        GenerateError::SchemaValidation("Missing source_length in AST JSON".to_string())
    })?;

    // `ast.errors[]` is deserialized with the root, so the `error_index`
    // validation and the pass-through mapping share one source of truth.
    let errors_len = node.errors.len();

    // Stage 5: Domain-level validation
    validate_spans(&node.nodes, source_length)?;
    validate_child_indices(&node.nodes)?;
    validate_error_indices(&node.nodes, errors_len)?;

    // Stage 6-7: Two-step kind/data deserialization and consistency check
    let kind_data = validate_kind_data(&node.nodes, node.nodes.len())?;

    // Stage 8: Build AstInfo and node index
    let raw_kinds: Vec<String> = node.nodes.iter().map(|n| n.kind.clone()).collect();
    let version = node.ast_version.clone();
    let language = node.language.clone();

    let info = build_ast_info(
        &kind_data,
        &raw_kinds,
        source_length,
        errors_len,
        extract_root(json),
        &language,
        &version,
    );

    let node_index = build_node_index(node.nodes.len());
    let errors = node.errors.clone();

    Ok(ParsedAst {
        info,
        node,
        error_count: errors_len,
        errors,
        node_index,
        kind_data,
    })
}

/// Extract raw AST metadata (version, language) from the JSON string.
///
/// Does NOT require valid JSON (uses lightweight parsing).
/// Returns `None` for each field if the key is absent.
fn extract_raw_ast_info(json: &str) -> Result<RawAstInfo, GenerateError> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| GenerateError::Deserialization(format!("Invalid JSON: {e}")))?;

    let obj = value.as_object().ok_or_else(|| {
        GenerateError::SchemaValidation("AST JSON root must be an object".to_string())
    })?;

    let version = obj
        .get("version")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let language = obj
        .get("language")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    Ok(RawAstInfo { version, language })
}

/// Extract `source_length` from the root JSON object.
fn extract_source_length(json: &str) -> Option<usize> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let obj = value.as_object()?;
    obj.get("source_length")?.as_u64()?.try_into().ok()
}

/// Extract `root` from the root JSON object.
fn extract_root(json: &str) -> u32 {
    let value: serde_json::Value = match serde_json::from_str(json) {
        Ok(v) => v,
        Err(_) => return 0,
    };
    let obj = match value.as_object() {
        Some(o) => o,
        None => return 0,
    };
    let root = obj.get("root");
    match root.and_then(|v| v.as_u64()) {
        Some(v) => v.try_into().ok().unwrap_or(0),
        None => 0,
    }
}
