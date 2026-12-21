//! `Preprocessor*` AST nodes → IR items (ТЗ §13.16, `docs/codegen-map.md` §3.9,
//! §3.14, `docs/architecture.md` §7.5).
//!
//! Every directive is best-effort (`partial`). Two invariants drive this module:
//!
//! 1. **Escaping is mandatory.** Any `argument` that reaches a Rust string
//!    literal (`include!("…")`, `compile_error!("…")`) or a single-line `//`
//!    comment first goes through `util::escape::escape_rust_string`, so a
//!    newline / quote / backslash in the argument can neither break the comment
//!    nor inject code.
//! 2. **Fallback is mandatory.** Whenever a directive cannot be translated
//!    safely, the lowering emits
//!    `// TODO: cannot translate #<directive> <argument>` plus a
//!    `W_PREPROCESSOR_DIRECTIVE_FALLBACK` warning whose `hint` is never empty:
//!    it quotes the original directive and names the reason
//!    (`unresolved_macro`, `unbalanced_quotes`, `unsupported_include_form`,
//!    `non_encodable_argument`, …).
//!
//! `#include <x.h>` deliberately does **not** generate
//! `include!(concat!(env!("OUT_DIR"), "/x.h"))`: the generator does not control
//! the target project's `build.rs`, so a blind `include!` is a guaranteed
//! `no such file or directory`. It is translated only through an explicit
//! `GeneratorConfig::include_map` entry (`docs/codegen-map.md` §3.9).
//!
//! Conditional blocks (`#if` / `#ifdef` / `#ifndef`) are lowered by `c/mod.rs`
//! into `IrItem::CfgBlock`; this module only decides whether the condition is
//! translatable ([`cfg_condition`]) and produces the fallback when it is not.

use crate::ast::{NodeData, NodeKind};
use crate::config::IncludeTarget;
use crate::diagnostics::W_PREPROCESSOR_DIRECTIVE_FALLBACK;
use crate::error::Severity;
use crate::mapping::ir::IrItem;
use crate::util::escape::{escape_comment_text, escape_rust_string, is_safe_include_arg};

use super::items::parse_c_integer;
use super::types::TypeCtx;

/// `true` for every `Preprocessor*` kind — the dispatch in `c/mod.rs` routes
/// those to [`fallback`]-capable lowering and everything else to the
/// unsupported-construct policy.
pub(crate) fn is_preprocessor_kind(kind: &NodeKind) -> bool {
    matches!(
        kind,
        NodeKind::PreprocessorInclude
            | NodeKind::PreprocessorDefine
            | NodeKind::PreprocessorUndef
            | NodeKind::PreprocessorIf
            | NodeKind::PreprocessorIfdef
            | NodeKind::PreprocessorIfndef
            | NodeKind::PreprocessorElse
            | NodeKind::PreprocessorElif
            | NodeKind::PreprocessorEndif
            | NodeKind::PreprocessorPragma
            | NodeKind::PreprocessorLine
            | NodeKind::PreprocessorError
            | NodeKind::PreprocessorWarning
    )
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

/// Lower one `Preprocessor*` node. `None` means "emit nothing" — the directive
/// is a boundary marker (`#else` / `#endif`) or preprocessor translation is
/// switched off (`GenerationBehavior::preprocessor_translation = false`).
pub(crate) fn lower_preprocessor(ctx: &mut TypeCtx<'_>, idx: usize) -> Option<IrItem> {
    if !ctx.config.behavior.preprocessor_translation {
        return None;
    }
    let kind = ctx.node_kind(idx);
    match kind {
        NodeKind::PreprocessorInclude => Some(lower_include(ctx, idx)),
        NodeKind::PreprocessorDefine => Some(lower_define(ctx, idx)),
        NodeKind::PreprocessorUndef => Some(lower_undef(ctx, idx)),
        NodeKind::PreprocessorPragma => Some(lower_pragma(ctx, idx)),
        NodeKind::PreprocessorLine => Some(lower_line(ctx, idx)),
        NodeKind::PreprocessorError => Some(lower_error(ctx, idx)),
        NodeKind::PreprocessorWarning => Some(lower_warning(ctx, idx)),
        // A conditional opened by `c/mod.rs` (`cfg_condition` + `CfgBlock`); a
        // `#else` / `#elif` / `#endif` seen here is unpaired and falls back.
        NodeKind::PreprocessorIf | NodeKind::PreprocessorIfdef | NodeKind::PreprocessorIfndef => {
            Some(fallback(ctx, idx, "unpaired_conditional_directive"))
        }
        NodeKind::PreprocessorElse | NodeKind::PreprocessorElif | NodeKind::PreprocessorEndif => {
            Some(fallback(ctx, idx, "unpaired_conditional_directive"))
        }
        _ => None,
    }
}

/// Simple `#if` / `#ifdef` / `#ifndef` conditions mapped to a Rust `cfg(..)`
/// expression. `None` — the condition is not translatable and the caller must
/// use [`fallback`].
///
/// A C macro name becomes a Cargo feature (`#ifdef NAME` → `feature = "NAME"`):
/// the Rust analogue of a compile-time symbol gate, and the only `cfg` predicate
/// that is valid for an arbitrary identifier.
pub(crate) fn cfg_condition(ctx: &TypeCtx<'_>, idx: usize) -> Option<String> {
    let kind = ctx.node_kind(idx);
    let argument = directive_argument(ctx, idx);
    let arg = argument.trim();

    match kind {
        NodeKind::PreprocessorIfdef if is_c_identifier(arg) => Some(format!("feature = \"{arg}\"")),
        NodeKind::PreprocessorIfndef if is_c_identifier(arg) => {
            Some(format!("not(feature = \"{arg}\")"))
        }
        // `#elif` is the same kind of condition as `#if`, read off the `elif`
        // node by `c/mod.rs` when it folds the chain.
        NodeKind::PreprocessorIf | NodeKind::PreprocessorElif => {
            // `#if 0` / `#if 1` — the two constant conditions Rust can express.
            if arg == "1" {
                return Some("all()".to_string());
            }
            if arg == "0" {
                return Some("any()".to_string());
            }
            // `defined(NAME)` / `!defined(NAME)` — the simple `#if` forms.
            if let Some(name) = defined_predicate(arg) {
                return Some(format!("feature = \"{name}\""));
            }
            if let Some(name) = arg.strip_prefix("!defined(") {
                let name = name.strip_suffix(')')?;
                if is_c_identifier(name) {
                    return Some(format!("not(feature = \"{name}\")"));
                }
            }
            None
        }
        _ => None,
    }
}

/// `W_PREPROCESSOR_DIRECTIVE_FALLBACK` + `// TODO: cannot translate …` for a
/// node whose directive could not be translated.
pub(crate) fn fallback(ctx: &mut TypeCtx<'_>, idx: usize, reason: &str) -> IrItem {
    let directive = directive_name(ctx, idx);
    let argument = directive_argument(ctx, idx);
    // The comment must stay one line: `escape_comment_text` turns any control
    // character in the argument into a visible `\u{..}` escape.
    let shown = escape_comment_text(&argument);

    ctx.push_diag_hint(
        Severity::Warning,
        W_PREPROCESSOR_DIRECTIVE_FALLBACK,
        format!("cannot translate #{directive} {shown}"),
        Some(hint(&directive, &argument, reason)),
        idx,
    );

    IrItem::Comment {
        text: format!("TODO: cannot translate #{directive} {shown}")
            .trim_end()
            .to_string(),
    }
}

// ---------------------------------------------------------------------------
// `#include`
// ---------------------------------------------------------------------------

/// `#include "x.h"` → `include!("x.h")` when `is_safe_include_arg` accepts the
/// argument; `#include <x.h>` → the same only via `include_map`, otherwise a
/// system-include TODO; a bare macro or unbalanced quotes → fallback.
fn lower_include(ctx: &mut TypeCtx<'_>, idx: usize) -> IrItem {
    let directive = directive_name(ctx, idx);
    let raw = directive_argument(ctx, idx);
    let raw = raw.trim();

    // System form: `<x.h>`.
    if let Some(header) = angle_inner(raw) {
        if let Some(target) = ctx.config.include_map.get(header) {
            // Explicit mapping only — the configured path is escaped, too.
            let IncludeTarget::Local { path } = target;
            return IrItem::IncludeMacro {
                path: escape_rust_string(path.trim()),
            };
        }
        ctx.push_diag_hint(
            Severity::Warning,
            W_PREPROCESSOR_DIRECTIVE_FALLBACK,
            format!("system include <{header}> requires manual mapping to Rust FFI bindings"),
            Some(hint(&directive, raw, "unsupported_include_form")),
            idx,
        );
        return IrItem::Comment {
            text: format!(
                "TODO: system include <{header}> requires manual mapping to Rust FFI bindings"
            ),
        };
    }

    // Local form: `"x.h"` (relative, balanced, encodable).
    if is_safe_include_arg(raw) {
        let inner = &raw[1..raw.len() - 1];
        return IrItem::IncludeMacro {
            path: escape_rust_string(inner),
        };
    }

    let reason = classify_include_reason(raw);
    fallback_with(ctx, idx, &directive, raw, reason)
}

// ---------------------------------------------------------------------------
// `#define` / `#undef`
// ---------------------------------------------------------------------------

/// `#define NAME value` → `pub const NAME: _ = value;` for a simple
/// object-like macro whose replacement list is an integer or string literal.
/// `NAME(args)`, `#` stringification, `##` pasting, line continuations and
/// expression bodies fall back.
fn lower_define(ctx: &mut TypeCtx<'_>, idx: usize) -> IrItem {
    let directive = directive_name(ctx, idx);
    let argument = directive_argument(ctx, idx);
    let arg = argument.trim();

    let (name, value) = match arg.find(char::is_whitespace) {
        Some(pos) => (&arg[..pos], arg[pos..].trim()),
        None => (arg, ""),
    };

    // Functional / variadic macro: no constant exists to translate.
    if name.contains('(') {
        return fallback_with(ctx, idx, &directive, arg, "functional_or_variadic_macro");
    }
    if !is_c_identifier(name) {
        return fallback_with(ctx, idx, &directive, arg, "non_encodable_argument");
    }
    if value.is_empty() {
        return fallback_with(ctx, idx, &directive, arg, "empty_macro_body");
    }
    // A C integer literal that means the same thing in Rust is kept verbatim;
    // one that does not (`0777` octal, `42UL` suffixes) is normalised to its
    // decimal value, which is the only thing the two languages agree on.
    if let Some(literal) = rust_integer_literal(value) {
        return IrItem::Const {
            name: name.to_string(),
            value: literal,
        };
    }
    // A string literal body keeps its C escape sequences, re-escaped for Rust
    // (`"a\"b"` → `"a\\\"b"`, the same value).
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        let inner = &value[1..value.len() - 1];
        return IrItem::Const {
            name: name.to_string(),
            value: format!("\"{}\"", escape_rust_string(inner)),
        };
    }
    // `0777` (C octal) and `42UL` (C suffixes) mean something else, or nothing,
    // in Rust: reuse the integer parser from `items.rs` and emit the decimal
    // value the two languages agree on.
    if let Some(number) = parse_c_integer(value) {
        return IrItem::Const {
            name: name.to_string(),
            value: number.to_string(),
        };
    }
    // `#` stringification, `##` pasting and line continuations have no value.
    if value.contains('#') || value.contains('\\') {
        return fallback_with(ctx, idx, &directive, arg, "stringification_or_pasting");
    }

    fallback_with(ctx, idx, &directive, arg, "unsupported_macro_body")
}

/// `#undef NAME` — no Rust equivalent (a macro is not a Rust item).
fn lower_undef(ctx: &mut TypeCtx<'_>, idx: usize) -> IrItem {
    let directive = directive_name(ctx, idx);
    let raw = directive_argument(ctx, idx);
    let name = escape_comment_text(raw.trim());

    ctx.push_diag_hint(
        Severity::Info,
        W_PREPROCESSOR_DIRECTIVE_FALLBACK,
        format!("#undef {name} has no Rust equivalent"),
        Some(hint(&directive, raw.trim(), "no_rust_equivalent")),
        idx,
    );

    IrItem::Comment {
        text: format!("#undef {name} (ignored)"),
    }
}

// ---------------------------------------------------------------------------
// `#pragma` / `#line` / `#error` / `#warning`
// ---------------------------------------------------------------------------

/// `#pragma once` and other known pragmas are informational comments;
/// `#pragma pack` and `#pragma GCC …` are fallbacks (Rust has no MVP equivalent
/// of packing or GCC-specific pragmas).
fn lower_pragma(ctx: &mut TypeCtx<'_>, idx: usize) -> IrItem {
    let directive = directive_name(ctx, idx);
    let raw = directive_argument(ctx, idx);
    let arg = raw.trim();

    if arg.starts_with("pack") || arg.starts_with("GCC") || arg.starts_with("STDC") {
        return fallback_with(ctx, idx, &directive, arg, "unsupported_pragma");
    }

    let shown = escape_comment_text(arg);
    ctx.push_diag_hint(
        Severity::Info,
        W_PREPROCESSOR_DIRECTIVE_FALLBACK,
        format!("#pragma {shown} has no Rust equivalent"),
        Some(hint(&directive, arg, "no_rust_equivalent")),
        idx,
    );

    IrItem::Comment {
        text: format!("#pragma {shown} (ignored)"),
    }
}

/// `#line N "file"` — position information the Rust compiler does not take.
/// The comment text keeps the quotes verbatim; only control characters are
/// escaped so the comment stays one line.
fn lower_line(ctx: &mut TypeCtx<'_>, idx: usize) -> IrItem {
    let shown = escape_comment_text(directive_argument(ctx, idx).trim());
    IrItem::Comment {
        text: format!("#line {shown} (ignored)"),
    }
}

/// `#error "msg"` → `compile_error!("msg")`: the message is reported by `rustc`
/// when the generated file is built.
fn lower_error(ctx: &mut TypeCtx<'_>, idx: usize) -> IrItem {
    let raw = directive_argument(ctx, idx);
    let trimmed = raw.trim();
    let message = if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    IrItem::CompileError {
        message: escape_rust_string(message),
    }
}

/// `#warning "msg"` — Rust has no `compile_warning!`, so the text becomes a
/// comment and the diagnostic is reported to the caller.
fn lower_warning(ctx: &mut TypeCtx<'_>, idx: usize) -> IrItem {
    let directive = directive_name(ctx, idx);
    let argument = directive_argument(ctx, idx);
    let shown = escape_comment_text(argument.trim());

    ctx.push_diag_hint(
        Severity::Warning,
        W_PREPROCESSOR_DIRECTIVE_FALLBACK,
        format!("#warning {shown} cannot be emitted as a Rust compile warning"),
        Some(hint(&directive, argument.trim(), "no_rust_equivalent")),
        idx,
    );

    IrItem::Comment {
        text: format!("#warning {shown}"),
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// `data.directive` of a `PreprocessorDirective` node (empty when the payload is
/// missing — the fallback path still produces a valid comment).
fn directive_name(ctx: &TypeCtx<'_>, idx: usize) -> String {
    match ctx.node_data(idx) {
        Some(NodeData::PreprocessorDirective { directive, .. }) => directive.clone(),
        _ => String::new(),
    }
}

/// `data.argument` of a `PreprocessorDirective` node.
fn directive_argument(ctx: &TypeCtx<'_>, idx: usize) -> String {
    match ctx.node_data(idx) {
        Some(NodeData::PreprocessorDirective { argument, .. }) => argument.clone(),
        _ => String::new(),
    }
}

/// Fallback with an already-known directive / argument (avoids re-reading the
/// node for the comment while `fallback` re-reads it for the diagnostic text).
fn fallback_with(
    ctx: &mut TypeCtx<'_>,
    idx: usize,
    directive: &str,
    argument: &str,
    reason: &str,
) -> IrItem {
    let shown = escape_comment_text(argument);
    ctx.push_diag_hint(
        Severity::Warning,
        W_PREPROCESSOR_DIRECTIVE_FALLBACK,
        format!("cannot translate #{directive} {shown}"),
        Some(hint(directive, argument, reason)),
        idx,
    );
    IrItem::Comment {
        text: format!("TODO: cannot translate #{directive} {shown}")
            .trim_end()
            .to_string(),
    }
}

/// Mandatory `hint` for `W_PREPROCESSOR_DIRECTIVE_FALLBACK`: the original
/// directive plus the machine-readable reason
/// (`docs/diagnostics.md` §4.2).
fn hint(directive: &str, argument: &str, reason: &str) -> String {
    let shown = escape_comment_text(argument);
    format!("Failed to translate '#{directive} {shown}': {reason} in {directive} argument.")
}

/// Why `is_safe_include_arg` rejected a non-angle include argument, using the
/// reason vocabulary of `docs/diagnostics.md` §4.2.
fn classify_include_reason(raw: &str) -> &'static str {
    let quotes = raw.chars().filter(|&c| c == '"').count();
    if raw.is_empty() {
        "non_encodable_argument"
    } else if quotes == 0 {
        // A bare token: the macro was never expanded by the preprocessor.
        "unresolved_macro"
    } else if quotes != 2 || !raw.starts_with('"') || !raw.ends_with('"') {
        "unbalanced_quotes"
    } else {
        // Balanced quotes rejected for another reason: absolute path, empty
        // path, or control characters inside the path.
        "non_encodable_argument"
    }
}

/// A C integer literal that denotes the same value in Rust, returned verbatim:
/// decimal (no leading-zero octal), `0x`, `0b`, `0o`, optional sign. `None` for
/// anything else — including C suffixes (`42UL`), digit separators and
/// expressions.
fn rust_integer_literal(text: &str) -> Option<String> {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => match text.strip_prefix('+') {
            Some(rest) => ("", rest),
            None => ("", text),
        },
    };

    let (radix_digits, valid) =
        if let Some(hex) = digits.strip_prefix("0x").or(digits.strip_prefix("0X")) {
            (hex, hex.chars().all(|c| c.is_ascii_hexdigit()))
        } else if let Some(bin) = digits.strip_prefix("0b") {
            (bin, bin.chars().all(|c| matches!(c, '0' | '1')))
        } else if let Some(oct) = digits.strip_prefix("0o") {
            (oct, oct.chars().all(|c| matches!(c, '0'..='7')))
        } else {
            let all_digits = !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit());
            // A leading `0` is C octal, not Rust: only a lone `0` is identical.
            let same_meaning = all_digits && (digits == "0" || !digits.starts_with('0'));
            (digits, same_meaning)
        };

    if !valid || radix_digits.is_empty() {
        return None;
    }
    Some(format!("{sign}{digits}"))
}

/// Inner text of a `<…>` include argument, if the argument is angle-wrapped.
fn angle_inner(raw: &str) -> Option<&str> {
    if raw.len() >= 3 && raw.starts_with('<') && raw.ends_with('>') {
        Some(&raw[1..raw.len() - 1])
    } else {
        None
    }
}

/// `defined(NAME)` → `NAME` when `NAME` is a plain identifier.
fn defined_predicate(arg: &str) -> Option<&str> {
    let inner = arg.strip_prefix("defined(")?.strip_suffix(')')?;
    is_c_identifier(inner).then_some(inner)
}

/// A C identifier: `[A-Za-z_][A-Za-z0-9_]*`.
fn is_c_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
