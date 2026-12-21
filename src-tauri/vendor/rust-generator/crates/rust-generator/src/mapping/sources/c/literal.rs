//! C literal AST nodes → `IrExpr` lowering (ТЗ §13.4 / §13.5,
//! `docs/codegen-map.md` §3.7, §3.12, §3.13).
//!
//! Lowering decides *what* the literal means; the emitter only applies it:
//!
//! - `CharPrefix` comes from `CharLiteral.encoding` (`None` → narrow, `L`, `U`,
//!   `u` → UTF-16, `u8`), and the emitter renders the value per the §3.13 table
//!   (`'a'` → `b'a' as c_int`, `L'a'` → `'a' as u32`, …).
//! - `StringContext` is chosen from the **parent node** (§3.12): a declaration
//!   whose type is an array → `Array`, a pointer assignment / call argument →
//!   `Pointer`, an unresolvable context → `Unknown` plus `I_STRING_CONTEXT_ASSUMED`.
//!   The emitter never decides the context itself.
//!
//! ## Lossy rules (hard constraints)
//!
//! - **Char:** `value` contains U+FFFD, or a narrow literal is longer than one
//!   byte → `W_UNSUPPORTED_CHAR_LITERAL` and the literal is marked `lossy`, so
//!   the emitter emits the prefix-scoped stub (`0 as c_int` / `0 as u32` /
//!   `0 as u16` / `0 as u8`) with `/* TODO: invalid char literal */`. Lowering
//!   never emits `b'\u{FFFD}'` — that is syntactically invalid Rust (ТЗ §13.5).
//! - **String:** `value` contains U+FFFD → `W_STRING_LITERAL_LOSSY_UTF8` with
//!   the mandatory hint (docs/diagnostics.md §4.2). `b"…"` is forbidden as the
//!   default rendering (ТЗ §13.4); only the `Array` context renders a byte
//!   string, and only because the C object is an array of `char`.
//! - A C escape that is invalid in Rust (`\a`, `\v`, `\?`) is reported as
//!   `I_STRING_ESCAPE_CONVERTED` — the emitter renders it as `\u{07}` / `\u{0B}` / `?`.

use crate::ast::{NodeData, NodeKind};
use crate::diagnostics::{
    I_STRING_CONTEXT_ASSUMED, I_STRING_ESCAPE_CONVERTED, W_STRING_LITERAL_LOSSY_UTF8,
    W_UNSUPPORTED_CHAR_LITERAL, W_UNSUPPORTED_CONSTRUCT,
};
use crate::error::Severity;
use crate::mapping::ir::expr::IrExpr;
use crate::mapping::ir::literal::{CharPrefix, IrCharLiteral, IrStringLiteral, StringContext};
use crate::mapping::ir::{Expr, IrType};

use super::types::TypeCtx;

/// The replacement character `c-parser` leaves behind after `String::from_utf8_lossy`.
const LOSSY_PLACEHOLDER: char = '\u{FFFD}';

/// Mandatory hint for `W_STRING_LITERAL_LOSSY_UTF8` (docs/diagnostics.md §4.2).
const LOSSY_UTF8_HINT: &str = "Source byte pattern irreversibly replaced with U+FFFD during c-parser materialization; generated literal does not preserve original bytes.";

// ---------------------------------------------------------------------------
// CharLiteral
// ---------------------------------------------------------------------------

pub(crate) fn lower_char_literal(ctx: &mut TypeCtx<'_>, idx: usize) -> Option<Expr> {
    let (value, encoding) = match ctx.node_data(idx) {
        Some(NodeData::CharLiteral { value, encoding }) => (value.clone(), encoding.clone()),
        _ => return unsupported(ctx, idx, "char literal has no value"),
    };
    if value.is_empty() {
        return unsupported(ctx, idx, "char literal is empty");
    }

    let prefix = char_prefix(encoding.as_deref());

    // Lossy trigger (ТЗ §13.5): the placeholder, or a narrow literal whose
    // byte length is greater than one.
    let lossy =
        value.contains(LOSSY_PLACEHOLDER) || (prefix == CharPrefix::Narrow && value.len() > 1);
    if lossy {
        ctx.push_diag(
            Severity::Warning,
            W_UNSUPPORTED_CHAR_LITERAL,
            format!(
                "char literal {value:?} is lossy; emitted as the {} stub",
                stub_type(prefix)
            ),
            idx,
        );
    }

    Some(Expr {
        meta: ctx.meta(idx),
        expr: IrExpr::CharLiteral(IrCharLiteral {
            value: value.chars().next().unwrap_or(LOSSY_PLACEHOLDER),
            prefix,
            lossy,
        }),
    })
}

/// `CharLiteral.encoding` → `CharPrefix`. An absent or unrecognised encoding is
/// the narrow default (`docs/codegen-map.md` §3.13).
fn char_prefix(encoding: Option<&str>) -> CharPrefix {
    match encoding {
        Some("L") => CharPrefix::L,
        Some("U") => CharPrefix::U,
        Some("u") => CharPrefix::U16,
        Some("u8") => CharPrefix::U8,
        _ => CharPrefix::Narrow,
    }
}

/// The Rust type of the lossy stub, per prefix (codegen-map §3.13).
fn stub_type(prefix: CharPrefix) -> &'static str {
    match prefix {
        CharPrefix::Narrow => "c_int",
        CharPrefix::L | CharPrefix::U => "u32",
        CharPrefix::U16 => "u16",
        CharPrefix::U8 => "u8",
    }
}

// ---------------------------------------------------------------------------
// StringLiteral
// ---------------------------------------------------------------------------

pub(crate) fn lower_string_literal(ctx: &mut TypeCtx<'_>, idx: usize) -> Option<Expr> {
    let (value, encoding) = match ctx.node_data(idx) {
        Some(NodeData::StringLiteral { value, encoding }) => (value.clone(), encoding.clone()),
        _ => return unsupported(ctx, idx, "string literal has no value"),
    };

    if value.contains(LOSSY_PLACEHOLDER) {
        ctx.push_diag_hint(
            Severity::Warning,
            W_STRING_LITERAL_LOSSY_UTF8,
            "string literal contains U+FFFD; the emitted literal does not preserve the source bytes".to_string(),
            Some(LOSSY_UTF8_HINT.to_string()),
            idx,
        );
    }

    // A C escape that has no Rust spelling (`\a`, `\v`, `\?`) survives decoding
    // as a control character; the emitter renders it as `\u{XX}`.
    if value
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
    {
        ctx.push_diag(
            Severity::Info,
            I_STRING_ESCAPE_CONVERTED,
            "C escape invalid in Rust converted to a \\u{XX} escape".to_string(),
            idx,
        );
    }

    // Wide / UTF-8 encoded literals have no distinct Rust form: they are
    // lowered as `c"…"` and the non-ASCII content is flagged.
    if encoding.is_some() && !value.is_ascii() {
        ctx.push_diag(
            Severity::Warning,
            W_UNSUPPORTED_CONSTRUCT,
            format!(
                "{} string literal lowered as c\"…\" (lossy: no Rust equivalent for the encoding)",
                encoding.as_deref().unwrap_or("")
            ),
            idx,
        );
    }

    let context = string_context(ctx, idx);
    if context == StringContext::Unknown {
        ctx.push_diag(
            Severity::Info,
            I_STRING_CONTEXT_ASSUMED,
            "string literal context is unresolved; emitted as c\"…\"".to_string(),
            idx,
        );
    }

    Some(Expr {
        meta: ctx.meta(idx),
        expr: IrExpr::StringLiteral(IrStringLiteral { value, context }),
    })
}

/// Resolve `StringContext` from the parent node (codegen-map §3.12). Lowering
/// owns this decision; the emitter only applies the resulting context.
fn string_context(ctx: &mut TypeCtx<'_>, idx: usize) -> StringContext {
    let parent = match ctx.parent(idx) {
        Some(p) => p,
        None => return StringContext::Unknown,
    };

    match ctx.node_kind(parent) {
        NodeKind::VariableDeclaration | NodeKind::ParameterDeclaration => {
            let declared = ctx.lower_declaration_type(parent);
            context_of_type(&declared)
        }
        NodeKind::AssignmentExpr => {
            let kids = ctx.child_indices(parent);
            if kids.len() != 2 || kids[1] != idx {
                return StringContext::Unknown;
            }
            match ctx.infer_expr_type(kids[0]) {
                Some(ty) => context_of_type(&ty),
                None => StringContext::Unknown,
            }
        }
        NodeKind::CallExpr => {
            let kids = ctx.child_indices(parent);
            let position = match kids.iter().position(|&c| c == idx) {
                Some(0) | None => return StringContext::Unknown,
                Some(pos) => pos,
            };
            match ctx.infer_expr_type(kids[0]) {
                Some(IrType::Function { params, .. }) => {
                    match params.get(position - 1).map(|p| &p.ty) {
                        Some(ty) => context_of_type(ty),
                        // A parameter whose type is unresolvable still takes the
                        // literal through C argument-position decay → pointer.
                        None => StringContext::Pointer,
                    }
                }
                // Unknown callee: the literal decays to `char *` in an argument.
                _ => StringContext::Pointer,
            }
        }
        _ => StringContext::Unknown,
    }
}

/// A resolved type → the context the emitter must render.
fn context_of_type(ty: &IrType) -> StringContext {
    match ty {
        IrType::Pointer(..) => StringContext::Pointer,
        // Signed `char` arrays need per-byte sign conversion from the
        // byte-string literal (`[u8; N]` → `[i8; N]`).
        IrType::Array(inner, _) if matches!(inner.as_ref(), IrType::Char) => {
            StringContext::SignedCharArray
        }
        IrType::Array(..) => StringContext::Array,
        _ => StringContext::Unknown,
    }
}

/// Record a `W_UNSUPPORTED_CONSTRUCT` diagnostic and yield `None`.
fn unsupported(ctx: &mut TypeCtx<'_>, idx: usize, message: &str) -> Option<Expr> {
    ctx.push_diag(
        Severity::Warning,
        W_UNSUPPORTED_CONSTRUCT,
        message.to_string(),
        idx,
    );
    None
}
