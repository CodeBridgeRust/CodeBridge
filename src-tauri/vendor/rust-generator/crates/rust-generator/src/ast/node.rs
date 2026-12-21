//! Raw and typed AST node types for two-step deserialization.
//!
//! Step 1 — `RawNode` / `Node`: parse JSON into untyped / weakly-typed
//! intermediates using only `serde` (no validation logic).
//! Step 2 — convert each `RawNode` → `(NodeKind, NodeData)` using
//! `NodeKind::try_from` (discriminator map) and `NodeData` validation.

use serde::Deserialize;

// ---------------------------------------------------------------------------
// Span — byte range into the original source buffer
// ---------------------------------------------------------------------------

/// Byte range `[start, end)` into the original source buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

// ---------------------------------------------------------------------------
// NodeId — zero-based index into `nodes` array
// ---------------------------------------------------------------------------

/// Zero-based index into the `nodes` array of the root `Node`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct NodeId(pub u32);

// ---------------------------------------------------------------------------
// RawNode — first-step deserialization
// ---------------------------------------------------------------------------

/// First-step deserialized node. Contains a JSON-string `kind` and an
/// optional raw `data` object. This type accepts any string as `kind`
/// (including unknown kinds) and defers validation to step 2.
#[derive(Debug, Clone, Deserialize)]
pub struct RawNode {
    /// Discriminator string matching the `kind` field of `Node`.
    /// May contain an unknown value — validated in step 2.
    pub kind: String,

    /// Byte span into the original source buffer.
    #[serde(default)]
    pub span: Option<Span>,

    /// Indices of child nodes. Each index must be < the total node count.
    #[serde(default)]
    pub children: Vec<u32>,

    /// Optional data payload. Must be `null` or `undefined` for structural
    /// kinds; must contain `{"type": "...", ...}` for data-carrying kinds.
    #[serde(default, deserialize_with = "opt_raw_data")]
    pub data: Option<RawData>,
}

/// Raw (untyped) data payload — stored as a `serde_json::Value` so that
/// step 1 does not need to know every variant of `NodeData` ahead of time.
/// Step 2 validates and converts each `RawData` → `NodeData`.
#[derive(Debug, Clone, Deserialize)]
pub struct RawData {
    /// The `type` discriminator from the JSON `data` object.
    #[serde(rename = "type")]
    pub type_: String,

    /// The remaining fields of the `data` object as raw JSON.
    pub fields: serde_json::Value,
}

/// Custom deserializer for `Option<RawData>`.
///
/// - `null` / absent → `None`
/// - `{"type": "...", ...}` → `Some(RawData { type_, fields })`
fn opt_raw_data<'de, D>(deserializer: D) -> Result<Option<RawData>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    match value {
        serde_json::Value::Null => Ok(None),
        serde_json::Value::Object(map) => {
            let type_ = map
                .get("type")
                .and_then(|v| v.as_str())
                .ok_or_else(|| serde::de::Error::missing_field("type"))?
                .to_string();
            // Remove "type" from the map so we keep only the payload fields.
            let mut fields_map = serde_json::Map::new();
            for (k, v) in map {
                if k != "type" {
                    fields_map.insert(k, v);
                }
            }
            Ok(Some(RawData {
                type_,
                fields: serde_json::Value::Object(fields_map),
            }))
        }
        _ => Err(serde::de::Error::custom(
            "data must be null or an object with a 'type' field",
        )),
    }
}

// ---------------------------------------------------------------------------
// Node — container for the AST root
// ---------------------------------------------------------------------------

/// The root `Node` of the AST, wrapping a flat list of `RawNode` entries
/// and metadata about the source document.
#[derive(Debug, Clone, Deserialize)]
pub struct Node {
    /// The source language identifier (e.g. `"c"`).
    #[serde(default)]
    pub language: String,

    /// The AST schema version (e.g. `"1.0"`).
    #[serde(default, rename = "version", alias = "ast_version")]
    pub ast_version: String,

    /// All nodes in the AST. The root node is always at index 0.
    #[serde(default)]
    pub nodes: Vec<RawNode>,

    /// Diagnostics collected by the upstream parser. `ErrorNode.data.error_index`
    /// is an index into this array (`docs/ast-schema.json` `$defs.Error`).
    #[serde(default)]
    pub errors: Vec<super::error::AstError>,
}
