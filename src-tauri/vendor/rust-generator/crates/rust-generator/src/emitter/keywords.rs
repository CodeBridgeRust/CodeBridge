//! Rust keyword table and identifier sanitisation.
//!
//! C identifiers may collide with Rust reserved words (`type`, `match`,
//! `union`, `ref`, …). Emitting them verbatim produces code that does not
//! compile. The emitter routes every identifier through `sanitize_identifier`,
//! which appends the configured `naming.keyword_suffix` when a name is a Rust
//! keyword and normalises otherwise-invalid characters.
//!
//! This module knows only about Rust syntax — it has no notion of any source
//! language.

use std::borrow::Cow;

/// Rust keywords and strict reserved words that cannot be used as identifiers.
const RUST_KEYWORDS: &[&str] = &[
    "as", "async", "await", "become", "box", "break", "const", "continue", "crate", "do", "dyn",
    "else", "enum", "extern", "false", "final", "fn", "for", "if", "impl", "in", "let", "loop",
    "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return", "self",
    "Self", "static", "struct", "super", "trait", "true", "try", "type", "typeof", "union",
    "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// Contextual keywords that are unsafe to reuse as item/field names.
const CONTEXTUAL_KEYWORDS: &[&str] = &["abstract", "become", "gen", "yield"];

/// Returns `true` when `name` is a Rust keyword that must not appear bare.
pub fn is_rust_keyword(name: &str) -> bool {
    RUST_KEYWORDS.contains(&name) || CONTEXTUAL_KEYWORDS.contains(&name)
}

/// Turn a C identifier into a valid, non-colliding Rust identifier.
///
/// - A Rust keyword gets `keyword_suffix` appended (`type` → `type_`).
/// - A name starting with a digit gets a leading underscore (`2fa` → `_2fa`).
/// - A name containing characters illegal in Rust identifiers gets them
///   replaced with underscores.
/// - An empty name becomes `__anon` so callers always get a usable ident.
///
/// Returns borrowed when the name is already valid (the common case).
pub fn sanitize_identifier<'a>(name: &'a str, keyword_suffix: &str) -> Cow<'a, str> {
    if name.is_empty() {
        return Cow::Owned("__anon".to_string());
    }

    let is_valid_shape = name
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_');

    if !is_valid_shape {
        let mut out = String::with_capacity(name.len() + 1);
        if name.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            out.push('_');
        }
        for c in name.chars() {
            if c.is_alphanumeric() || c == '_' {
                out.push(c);
            } else {
                out.push('_');
            }
        }
        return Cow::Owned(out);
    }

    if is_rust_keyword(name) {
        return Cow::Owned(format!("{name}{keyword_suffix}"));
    }

    Cow::Borrowed(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyword_gets_suffix() {
        assert_eq!(sanitize_identifier("type", "_"), "type_");
        assert_eq!(sanitize_identifier("match", "_"), "match_");
        assert_eq!(sanitize_identifier("union", "_"), "union_");
    }

    #[test]
    fn plain_identifier_is_borrowed() {
        assert!(matches!(
            sanitize_identifier("count", "_"),
            Cow::Borrowed("count")
        ));
    }

    #[test]
    fn leading_digit_gets_underscore() {
        assert_eq!(sanitize_identifier("2fa", "_"), "_2fa");
    }

    #[test]
    fn invalid_characters_are_replaced() {
        assert_eq!(sanitize_identifier("my-var", "_"), "my_var");
    }

    #[test]
    fn empty_name_has_fallback() {
        assert_eq!(sanitize_identifier("", "_"), "__anon");
    }

    #[test]
    fn recognizes_reserved_words() {
        assert!(is_rust_keyword("struct"));
        assert!(is_rust_keyword("async"));
        assert!(!is_rust_keyword("println"));
    }
}
