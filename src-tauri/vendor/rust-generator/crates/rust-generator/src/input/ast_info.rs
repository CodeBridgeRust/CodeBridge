//! Build `AstInfo` from validated AST data.
//!
//! Called after schema validation and domain validation succeed. This module
//! aggregates statistics about the AST and builds the summary returned to
//! callers of `parse_and_validate`.

use crate::ast::{NodeData, NodeKind};
use crate::error::AstInfo;
use std::collections::BTreeMap;

/// Build `AstInfo` from the validated node list, source length, and errors.
///
/// Populates:
/// - `kind_counts` — frequency of each `NodeKind`
/// - `unknown_kinds` — kind strings that did not parse to `NodeKind` (should be empty after validation)
/// - `supported` — whether the language and version are accepted
pub fn build_ast_info(
    kind_pairs: &[(NodeKind, Option<NodeData>)],
    raw_kinds: &[String],
    source_length: usize,
    error_count: usize,
    root: u32,
    language: &str,
    version: &str,
) -> AstInfo {
    let mut kind_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut unknown_kinds: Vec<String> = Vec::new();

    for raw_kind in raw_kinds {
        // Count all raw kinds (even unknown ones)
        *kind_counts.entry(raw_kind.clone()).or_insert(0) += 1;
    }

    for (kind, _) in kind_pairs {
        // Also track parsed kind names separately
        // (the raw kind string may differ from the parsed variant name)
        let _ = kind; // used for potential future tracking
    }

    // Check for any raw kinds that didn't parse to a NodeKind
    // (shouldn't happen after validation, but defensive)
    for raw_kind in raw_kinds {
        if let Ok(_parsed) = raw_kind.as_str().parse::<NodeKind>() {
            // Already counted above
        } else {
            if !unknown_kinds.contains(&raw_kind.to_string()) {
                unknown_kinds.push(raw_kind.clone());
            }
        }
    }

    let node_count = kind_pairs.len();

    AstInfo {
        version: version.to_string(),
        language: language.to_string(),
        source_length,
        node_count,
        root,
        error_count,
        kind_counts,
        unknown_kinds,
        // supported = true means the language and version pass the
        // supported_sources check (caller sets this).
        supported: true,
    }
}
