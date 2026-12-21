//! Payload types for AST nodes that carry data.
//!
//! Each variant corresponds to a `Data*` entry in the JSON schema.
//! The `type` field in JSON maps to the variant name, with renames for
//! shortened discriminator names (e.g. `"FunctionDef"` instead of
//! `"FunctionDefinition"`).
//!
//! Structural kinds (no payload) have `Node.data = None`.

use crate::ast::deser::{opt_bool, opt_string};
use serde::Deserialize;

/// Tagged union of all node payload types, discriminated by `type`.
///
/// Matches the `NodeData` oneOf in the JSON schema. Each variant uses
/// `#[serde(rename = "...")]` for shortened discriminator names.
///
/// # Asymmetry note
///
/// `Node.kind` uses the full JSON-schema names
/// (e.g. `"FunctionDefinition"`), while `NodeData` uses shortened
/// discriminators (e.g. `"FunctionDef"`). This two-stage approach avoids
/// the need for `#[serde(tag = "kind")]` on the top-level `Node`.
///
/// `#[serde(deny_unknown_fields)]` at the enum level ensures each variant
/// rejects fields that don't belong to it — a single attribute replaces
/// per-variant annotations (which serde doesn't support for struct variants).
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum NodeData {
    // --- Literals and identifiers ---
    #[serde(rename = "Identifier")]
    Identifier {
        #[serde(default)]
        name: String,
    },

    #[serde(rename = "IntegerLiteral")]
    IntegerLiteral {
        #[serde(default)]
        value: String,
        #[serde(default, deserialize_with = "opt_string")]
        suffix: Option<String>,
    },

    #[serde(rename = "FloatLiteral")]
    FloatLiteral {
        #[serde(default)]
        value: String,
        #[serde(default, deserialize_with = "opt_string")]
        suffix: Option<String>,
    },

    #[serde(rename = "StringLiteral")]
    StringLiteral {
        #[serde(default)]
        value: String,
        #[serde(default, deserialize_with = "opt_string")]
        encoding: Option<String>,
    },

    #[serde(rename = "CharLiteral")]
    CharLiteral {
        #[serde(default)]
        value: String,
        #[serde(default, deserialize_with = "opt_string")]
        encoding: Option<String>,
    },

    // --- Expressions ---
    #[serde(rename = "BinaryExpr")]
    BinaryExpr {
        #[serde(default)]
        op: String,
    },

    #[serde(rename = "UnaryExpr")]
    UnaryExpr {
        #[serde(default)]
        op: String,
        #[serde(default)]
        prefix: bool,
    },

    #[serde(rename = "AssignmentExpr")]
    AssignmentExpr {
        #[serde(default)]
        op: String,
    },

    #[serde(rename = "CallExpr")]
    CallExpr {
        #[serde(default, deserialize_with = "opt_bool")]
        is_macro: Option<bool>,
    },

    #[serde(rename = "MemberExpr")]
    MemberExpr {
        #[serde(default)]
        op: String,
    },

    #[serde(rename = "IndexExpr")]
    IndexExpr,

    #[serde(rename = "CastExpr")]
    CastExpr,

    #[serde(rename = "TernaryExpr")]
    TernaryExpr,

    #[serde(rename = "SizeofExpr")]
    SizeofExpr {
        #[serde(default)]
        is_variadic: bool,
    },

    // --- Declarations and definitions ---
    #[serde(rename = "FunctionDef")]
    FunctionDef {
        #[serde(default)]
        name: String,
        #[serde(default)]
        storage_class: String,
    },

    #[serde(rename = "VariableDecl")]
    VariableDecl {
        #[serde(default)]
        name: String,
        #[serde(default)]
        storage_class: String,
    },

    #[serde(rename = "ParameterDecl")]
    ParameterDecl {
        #[serde(default)]
        name: String,
    },

    #[serde(rename = "TypedefDecl")]
    TypedefDecl {
        #[serde(default)]
        name: String,
    },

    #[serde(rename = "StructDef")]
    StructDef {
        #[serde(default, deserialize_with = "opt_string")]
        name: Option<String>,
    },

    #[serde(rename = "UnionDef")]
    UnionDef {
        #[serde(default, deserialize_with = "opt_string")]
        name: Option<String>,
    },

    #[serde(rename = "EnumDef")]
    EnumDef {
        #[serde(default, deserialize_with = "opt_string")]
        name: Option<String>,
    },

    #[serde(rename = "Enumerator")]
    Enumerator {
        #[serde(default)]
        name: String,
        #[serde(default, deserialize_with = "opt_string")]
        value: Option<String>,
    },

    // --- Preprocessor (all Preprocessor* kinds share this data type) ---
    #[serde(rename = "PreprocessorDirective")]
    PreprocessorDirective {
        #[serde(default)]
        directive: String,
        // `String` (not `Option`); null → error, absent → `""` via #[serde(default)]
        #[serde(default)]
        argument: String,
    },

    // --- Error recovery ---
    #[serde(rename = "ErrorNode")]
    ErrorNode {
        #[serde(default)]
        error_index: u32,
    },
}
