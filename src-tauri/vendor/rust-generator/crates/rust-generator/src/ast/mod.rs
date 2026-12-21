//! AST deserialization model and supporting types.
//!
//! Two-step scheme:
//! 1. `serde` parses JSON → `Node` / `RawNode` (no validation).
//! 2. Each `RawNode` is converted to `(NodeKind, NodeData)` via
//!    `NodeKind::try_from` (discriminator map) and `NodeData` validation.

mod deser;
mod error;
mod node;
mod node_data;
mod node_kind;

pub use error::{severity_from_str, AstError};
pub use node::*;
pub use node::{NodeId, Span};
pub use node_data::NodeData;
pub use node_kind::NodeKind;
