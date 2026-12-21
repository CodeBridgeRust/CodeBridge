//! Node index — `HashMap<NodeId, usize>` for mapping opaque IDs.
//!
//! Each node's `id` (a `u32`) corresponds to its position in the `nodes`
//! array. This index allows O(1) lookup from a node ID to its position,
//! which is used for all subsequent child resolution.

use crate::ast::NodeId;
use std::collections::HashMap;

/// Build the node index: each `NodeId(node_id)` maps to its array position.
///
/// This is a trivial index because the parser assigns IDs equal to their
/// position in the flat `nodes` array, but it provides a clean abstraction
/// for all downstream code that resolves child references.
///
/// Returns a `HashMap<NodeId, usize>` where each key is a `NodeId`
/// (holding the node's ID as a `u32`) and each value is the index in the
/// `nodes` array.
pub fn build_node_index(node_count: usize) -> HashMap<NodeId, usize> {
    let mut index = HashMap::with_capacity(node_count);
    for i in 0..node_count {
        index.insert(NodeId(i as u32), i);
    }
    index
}

/// Resolve a child `NodeId` to its position using the node index.
///
/// Returns `Ok(position)` or `Err(ValidationError::ChildIndexOutOfRange)`.
pub fn resolve_child(
    index: &HashMap<NodeId, usize>,
    node_index: usize,
    child_id: u32,
) -> Result<usize, crate::error::ValidationError> {
    let child_node_id = NodeId(child_id);
    index
        .get(&child_node_id)
        .copied()
        .ok_or(crate::error::ValidationError::ChildIndexOutOfRange {
            node_index,
            child: child_id,
        })
}
