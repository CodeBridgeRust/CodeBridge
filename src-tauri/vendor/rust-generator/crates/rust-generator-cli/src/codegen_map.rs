//! `supported_kinds` for `describe` — the source of truth is `docs/codegen-map.md`
//! (`docs/codegen-map.md` §0), embedded with `include_str!` per ТЗ §10.3.

use std::collections::BTreeSet;
use std::str::FromStr;

const CODEGEN_MAP: &str = include_str!("../../../docs/codegen-map.md");

/// Every `kind` documented in the mapping table, in sorted order (determinism).
pub fn supported_kinds() -> Vec<String> {
    let mut kinds = BTreeSet::new();
    for line in CODEGEN_MAP.lines() {
        let rest = match line.strip_prefix("#### `") {
            Some(rest) => rest,
            None => continue,
        };
        let kind = match rest.split('`').next() {
            Some(kind) if !kind.is_empty() => kind,
            _ => continue,
        };
        // Placeholders such as ``#### `<NodeKind>` `` document the shape of the
        // table, not a concrete `kind`; only schema kinds are reported.
        if rust_generator::ast::NodeKind::from_str(kind).is_err() {
            continue;
        }
        kinds.insert(kind.to_string());
    }
    kinds.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_parsed_from_the_codegen_map() {
        let kinds = supported_kinds();
        assert!(!kinds.is_empty());
        assert!(kinds.contains(&"TranslationUnit".to_string()));
        assert!(kinds.contains(&"FunctionDefinition".to_string()));
        // Documented once, listed once.
        assert_eq!(
            kinds
                .iter()
                .filter(|k| k.as_str() == "FunctionDefinition")
                .count(),
            1
        );
    }
}
