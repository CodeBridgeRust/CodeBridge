//! Rust string-literal escaping for preprocessor `argument` values.
//!
//! `docs/architecture.md` §7.5 and `docs/codegen-map.md` §3.14 make this the
//! *single* escaping point: before an `argument` is substituted into
//! `include!("…")` / `concat!(env!("OUT_DIR"), "/…")` / `compile_error!("…")`
//! it **must** pass through [`escape_rust_string`]. Substituting an unescaped
//! argument is a syntax error or a code-injection vector.
//!
//! The escape matrix (`docs/codegen-map.md` §3.14):
//!
//! | Input            | Output      |
//! |------------------|-------------|
//! | `\`              | `\\`        |
//! | `"`              | `\"`        |
//! | `\n`             | `\n`        |
//! | `\r`             | `\r`        |
//! | `\t`             | `\t`        |
//! | `\0`             | `\0`        |
//! | other control    | `\u{XX}`    |
//! | printable / text | unchanged   |
//!
//! [`is_safe_include_arg`] is the companion predicate (`docs/architecture.md`
//! §7.5): when it returns `false` the lowering must fall back to a TODO comment
//! with `W_PREPROCESSOR_DIRECTIVE_FALLBACK` instead of emitting `include!(…)`.

/// Escape `s` so it can be embedded inside a Rust `"` string literal.
///
/// Returns the *body* only — the caller adds the surrounding quotes. The output
/// never contains a bare control character, `"` or `\` outside an escape
/// sequence, so it round-trips back to `s` under Rust string-literal parsing
/// (property-tested by `proptest_escape_roundtrip`).
pub fn escape_rust_string(s: &str) -> String {
    // WHY: escape sequences are strictly longer than their source chars, so a
    // `s.len()`-sized buffer is always an underestimate but a good start.
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            // ASCII control (other than the five special cases above), DEL, the
            // C1 range and any Unicode control/format char: render explicitly as
            // `\u{XX}` so the literal stays valid and lossless.
            c if c.is_control() => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            // Printable text (including multi-byte Unicode) is kept verbatim —
            // a valid Rust `"` literal may contain it directly.
            c => out.push(c),
        }
    }
    out
}

/// Escape `s` for a single-line `//` comment or a diagnostic `hint`.
///
/// Only control characters are rewritten (`\n`, `\r`, `\t`, `\0`, `\u{XX}`) —
/// they would otherwise split the line. Quotes and backslashes stay verbatim:
/// outside a string literal they are harmless, and keeping them makes a
/// fallback hint read like the original directive.
pub fn escape_comment_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            c if c.is_control() => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Whether a raw `PreprocessorInclude.argument` may be substituted directly
/// into `include!("…")` in the MVP.
///
/// Returns `false` — forcing the fallback path — for any of the triggers listed
/// in `docs/codegen-map.md` §3.14:
/// 1. an unresolved macro (`HEADER_MACRO`, `MACRO/HEADER.h`): bare token with
///    no quotes / angle wrapper;
/// 2. unbalanced or multiple unrelated `"`;
/// 3. a `<…>` wrapper (never safe in the MVP without a `GeneratorConfig` include
///    map, which the current `GeneratorConfig` does not carry);
/// 4. an absolute path or control characters, which make the `include!` path
///    invalid relative to the generated file.
pub fn is_safe_include_arg(raw: &str) -> bool {
    let trimmed = raw.trim();

    // Trigger 3: `<…>` is always a fallback in the MVP (no `OUT_DIR` mapping).
    if trimmed.starts_with('<') && trimmed.ends_with('>') && trimmed.len() >= 2 {
        return false;
    }

    // Trigger 2 / 1: a directly-substitutable argument must be exactly one
    // balanced double-quoted string. A bare macro token has zero quotes; an
    // unbalanced argument has one or >2 quotes.
    let quote_count = trimmed.chars().filter(|&c| c == '"').count();
    if quote_count != 2 || !trimmed.starts_with('"') || !trimmed.ends_with('"') {
        return false;
    }

    let inner = &trimmed[1..trimmed.len() - 1];
    if inner.is_empty() {
        return false;
    }
    // Trigger 4: an absolute path is not relative to the generated file.
    if inner.starts_with('/') {
        return false;
    }
    // Trigger 4: control characters are invalid inside a `include!` path.
    inner.chars().all(|c| !c.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    // -- escape_rust_string unit cases --------------------------------------

    #[test]
    fn escapes_backslash_and_quote() {
        assert_eq!(escape_rust_string("a\\b\"c"), "a\\\\b\\\"c");
    }

    #[test]
    fn keeps_whitespace_escapes_short() {
        assert_eq!(escape_rust_string("\n\r\t\0"), "\\n\\r\\t\\0");
    }

    #[test]
    fn other_control_uses_unicode_escape() {
        // BEL (0x07), VT (0x0B), FF (0x0C), ESC (0x1B), DEL (0x7F).
        assert_eq!(escape_rust_string("\u{7}"), "\\u{7}");
        assert_eq!(escape_rust_string("\u{b}"), "\\u{b}");
        assert_eq!(escape_rust_string("\u{1b}"), "\\u{1b}");
        assert_eq!(escape_rust_string("\u{7f}"), "\\u{7f}");
    }

    #[test]
    fn printable_text_is_verbatim() {
        assert_eq!(escape_rust_string("x.h /path/файл"), "x.h /path/файл");
    }

    #[test]
    fn output_contains_no_bare_control_or_delimiter() {
        // Every control char must have become an escape; a bare `"` or `\`
        // could only come from the escape body, so re-count guards injection.
        let escaped = escape_rust_string("a\t\"b\\c\u{1}");
        assert!(!escaped.chars().any(|c| c.is_control()));
        // Unescaping must recover exactly the original (see roundtrip property).
        assert_eq!(unescape(&escaped), "a\t\"b\\c\u{1}");
    }

    // -- is_safe_include_arg unit cases -------------------------------------

    #[test]
    fn accepts_relative_quoted_path() {
        assert!(is_safe_include_arg("\"x.h\""));
        assert!(is_safe_include_arg("\"inc/sub/header.h\""));
    }

    #[test]
    fn rejects_angle_wrapper() {
        assert!(!is_safe_include_arg("<stdio.h>"));
    }

    #[test]
    fn rejects_bare_macro() {
        assert!(!is_safe_include_arg("HEADER_MACRO"));
        assert!(!is_safe_include_arg("MACRO/HEADER.h"));
    }

    #[test]
    fn rejects_unbalanced_or_absolute_or_control() {
        assert!(!is_safe_include_arg("\"x.h")); // one quote
        assert!(!is_safe_include_arg("\"a\" \"b\"")); // multiple quotes
        assert!(!is_safe_include_arg("\"/abs/x.h\"")); // absolute
        assert!(!is_safe_include_arg("\"\"")); // empty inner
        assert!(!is_safe_include_arg("\"a\nb\"")); // control inside
    }

    // -- decoder used by the roundtrip property -----------------------------

    /// Inverse of [`escape_rust_string`]: parse a Rust string-literal body back
    /// into the original `&str`. Only the escapes `escape_rust_string` produces
    /// are handled.
    fn unescape(body: &str) -> String {
        let mut out = String::with_capacity(body.len());
        let mut it = body.chars().peekable();
        while let Some(c) = it.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match it.next() {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('0') => out.push('\0'),
                Some('u') => {
                    // `\u{XXXX}` — consume the braces and hex digits.
                    assert_eq!(it.next(), Some('{'), "malformed \\u escape");
                    let mut hex = String::new();
                    while let Some(&c) = it.peek() {
                        if c == '}' {
                            it.next();
                            break;
                        }
                        hex.push(c);
                        it.next();
                    }
                    let code = u32::from_str_radix(&hex, 16).expect("valid hex");
                    out.push(char::from_u32(code).expect("valid scalar value"));
                }
                other => panic!("unexpected escape tail: {other:?}"),
            }
        }
        out
    }

    // -- the required property test -----------------------------------------

    /// Every character class the escaper must handle: the whole Latin-1 byte
    /// range (control, DEL, printable ASCII) plus arbitrary non-ASCII scalars.
    fn any_char() -> impl Strategy<Value = char> {
        prop_oneof![
            (0u8..=0x7F).prop_map(|b| b as char),
            // Non-ASCII scalars (surrogates filtered out) reach the escape
            // matrix as opaque printable text.
            (0x80u32..=0x10FFFE).prop_filter_map("unicode scalar value", char::from_u32),
        ]
    }

    fn any_string() -> impl Strategy<Value = String> {
        prop::collection::vec(any_char(), 0..40).prop_map(|cs| cs.into_iter().collect())
    }

    proptest! {
        /// `escape_rust_string` is lossless and injective: parsing the escaped
        /// body back as a Rust string literal recovers the exact original.
        #[test]
        fn proptest_escape_roundtrip(s in any_string()) {
            let escaped = escape_rust_string(&s);
            // No bare control character survives: nothing can break out of the
            // surrounding `"` quotes or the single-line `//` comment.
            prop_assert!(!escaped.chars().any(|c| c.is_control()));
            prop_assert_eq!(unescape(&escaped), s);
        }
    }
}
