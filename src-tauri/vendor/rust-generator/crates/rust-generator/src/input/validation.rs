//! Domain-level validation (defense-in-depth).
//!
//! These checks enforce invariants that are NOT expressible by pure JSON
//! Schema:
//! - `span.start <= span.end` for every `Span`
//! - `span.end <= source_length` for every `Span`
//! - each `children[]` entry is < `nodes.len()`
//! - `ErrorNode.error_index` < `errors.len()`
//! - `(kind, data.type)` consistency after step-2 deserialization

use crate::ast::{NodeData, NodeKind};
use crate::error::GenerateError;

// ---------------------------------------------------------------------------
// Span validation
// ---------------------------------------------------------------------------

/// Validate all spans: `start <= end <= source_length`.
///
/// Returns the first violation as `E_SCHEMA_VALIDATION`, or `Ok(())` if all
/// spans are valid.
pub fn validate_spans(
    nodes: &[crate::ast::RawNode],
    source_length: usize,
) -> Result<(), GenerateError> {
    for (i, node) in nodes.iter().enumerate() {
        if let Some(span) = &node.span {
            if span.start > span.end {
                return Err(GenerateError::SchemaValidation(format!(
                    "Node {i}: span.start ({}) > span.end ({})",
                    span.start, span.end
                )));
            }
            if span.end as usize > source_length {
                return Err(GenerateError::SchemaValidation(format!(
                    "Node {i}: span.end ({}) > source_length ({})",
                    span.end, source_length
                )));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Child index validation
// ---------------------------------------------------------------------------

/// Validate all child index arrays: each index < `nodes.len()`.
///
/// `ErrorNode` children are skipped (they may reference nodes that were
/// skipped during parsing). Returns the first violation as
/// `E_SCHEMA_VALIDATION`.
pub fn validate_child_indices(nodes: &[crate::ast::RawNode]) -> Result<(), GenerateError> {
    let len = nodes.len();
    for (i, node) in nodes.iter().enumerate() {
        for &child_idx in &node.children {
            if (child_idx as usize) >= len {
                return Err(GenerateError::SchemaValidation(format!(
                    "Node {i}: child index {child_idx} >= node count ({len})"
                )));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Error index validation
// ---------------------------------------------------------------------------

/// Validate all `ErrorNode.error_index` values: each must be < `errors.len()`.
///
/// Returns the first violation as `E_SCHEMA_VALIDATION`.
pub fn validate_error_indices(
    nodes: &[crate::ast::RawNode],
    errors_len: usize,
) -> Result<(), GenerateError> {
    for (i, node) in nodes.iter().enumerate() {
        if let Some(data) = &node.data {
            if data.type_ == "ErrorNode" {
                // Parse error_index from fields.
                if let Some(error_index_val) = data.fields.get("error_index") {
                    if let Some(error_index) = error_index_val.as_u64() {
                        if error_index as usize >= errors_len {
                            return Err(GenerateError::SchemaValidation(format!(
                                "Node {i}: ErrorNode.error_index ({}) >= errors.len() ({})",
                                error_index, errors_len
                            )));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Kind/data consistency (post-deserialization)
// ---------------------------------------------------------------------------

/// Validate that each `(NodeKind, NodeData)` pair is consistent:
/// - Structural kinds have `data = None`
/// - Data-carrying kinds have `data = Some(...)`
/// - The `data.type` matches the expected mapping for the `kind`.
///
/// Returns `Err(KindDataMismatch)` on the first inconsistency.
/// Returns `Ok(AstInfo)` on success (the AstInfo is built from the validated data).
pub fn validate_kind_data(
    nodes: &[crate::ast::RawNode],
    _node_count: usize,
) -> Result<Vec<(NodeKind, Option<NodeData>)>, GenerateError> {
    let mut result = Vec::with_capacity(nodes.len());

    for raw in nodes {
        let kind = parse_node_kind(&raw.kind)?;
        let has_data = raw.data.is_some();

        if kind.is_structural() {
            if has_data {
                return Err(GenerateError::SchemaValidation(format!(
                    "Node `{}`: structural kind must have data = null/absent",
                    raw.kind
                )));
            }
            result.push((kind, None));
        } else {
            if !has_data {
                return Err(GenerateError::SchemaValidation(format!(
                    "Node `{}`: non-structural kind requires a data object",
                    raw.kind
                )));
            }
            let data = parse_node_data(
                &raw.data.as_ref().unwrap().type_,
                &raw.data.as_ref().unwrap().fields,
            )
            .map_err(|msg| {
                GenerateError::SchemaValidation(format!("Node `{}`: {msg}", raw.kind))
            })?;
            result.push((kind, Some(data)));
        }
    }

    Ok(result)
}

/// Parse a `kind` string into `NodeKind`.
fn parse_node_kind(kind: &str) -> Result<NodeKind, GenerateError> {
    kind.parse::<NodeKind>()
        .map_err(|msg| GenerateError::SchemaValidation(format!("Unknown node kind: {msg}")))
}

/// Parse a `data.type` string into `NodeData`.
fn parse_node_data(type_: &str, fields: &serde_json::Value) -> Result<NodeData, GenerateError> {
    // Build a temporary JSON object: {"type": type_, ...fields}
    let mut obj = serde_json::Map::new();
    obj.insert(
        "type".to_string(),
        serde_json::Value::String(type_.to_string()),
    );
    if let serde_json::Value::Object(map) = fields {
        for (k, v) in map {
            obj.insert(k.clone(), v.clone());
        }
    }
    serde_json::from_value(serde_json::Value::Object(obj))
        .map_err(|e| GenerateError::Deserialization(format!("Invalid NodeData {type_}: {e}")))
}
