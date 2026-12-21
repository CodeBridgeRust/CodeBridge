//! `ErrorNode` lowering (ТЗ §13.17, `docs/codegen-map.md` §3.10,
//! `docs/diagnostics.md` §4.4).
//!
//! ## Hard rules enforced here
//!
//! - **`children` are not traversed.** An `ErrorNode` marks a parse failure;
//!   its children point at fragments that were never fully parsed, so lowering
//!   must not recurse into them — the node contributes a diagnostic and, at
//!   most, one comment item.
//! - The diagnostic is **mapped from `ast.errors[data.error_index]`**, never
//!   invented: `code`, `message` and the upstream severity come from that entry.
//! - Pass-through severity (`docs/diagnostics.md` §4.4): an upstream `Error`
//!   entry is downgraded to `Warning` plus the mandated `hint` when
//!   `behavior.ast_errors_fail_on_error = false`; `Warning` / `Note` / `Info`
//!   pass through unchanged. With `fail_on_error = true` the run fails earlier
//!   (`CLowering::lower` → `GenerateError::AstErrorsFailed`), so an `Error`
//!   entry never reaches this branch.
//! - `node_kind` is `Some("ErrorNode")` for a per-node pass-through; entries
//!   that no `ErrorNode` references are emitted globally with `node_kind: None`.
//! - `span` comes from the `ErrorNode` itself when the entry is reached through
//!   a node, and from `ast.errors[i].span` for the global pass-through.
//! - The IR item is `IrItem::Comment`, produced only when
//!   `behavior.embed_diagnostics_as_comments` is true (`docs/codegen-map.md`
//!   §3.10): otherwise the diagnostic lives in `GenerateResult::diagnostics`
//!   only. In statement position there is no comment statement in the IR, so
//!   the node contributes the diagnostic and no statement.

use crate::ast::{severity_from_str, AstError, NodeData};
use crate::diagnostics::E_SCHEMA_VALIDATION;
use crate::error::{Diagnostic, Severity, Span};
use crate::mapping::ir::{IrItem, Item, Stmt};

use super::types::TypeCtx;

/// `hint` recorded when an upstream `Error` is downgraded (§4.4).
const DOWNGRADE_HINT: &str =
    "Upstream severity was 'error'; downgraded due to ast_errors_fail_on_error=false.";

/// Lower the `ErrorNode` at `idx` in item (translation-unit) position.
///
/// Returns the comment item when `embed_diagnostics_as_comments` is on, `None`
/// otherwise. Children are deliberately not visited.
pub(crate) fn lower_error_node(ctx: &mut TypeCtx<'_>, idx: usize) -> Option<Item> {
    let entry = resolve_entry(ctx, idx)?;
    push_pass_through(ctx, &entry, Some(idx));

    if !ctx.config.behavior.embed_diagnostics_as_comments {
        return None;
    }

    Some(Item {
        meta: ctx.meta(idx),
        item: IrItem::Comment {
            text: format!(
                "{}: {}",
                entry.severity.to_ascii_uppercase(),
                single_line(&entry.message)
            ),
        },
    })
}

/// Lower the `ErrorNode` at `idx` in statement position: the diagnostic is
/// recorded, no statement is produced (the IR has no comment statement).
pub(crate) fn lower_error_node_stmt(ctx: &mut TypeCtx<'_>, idx: usize) -> Option<Stmt> {
    let entry = resolve_entry(ctx, idx)?;
    push_pass_through(ctx, &entry, Some(idx));
    None
}

/// Pass through every `ast.errors[]` entry that no `ErrorNode` references.
///
/// Such entries have no node context, so `node_kind` stays `None` and the span
/// comes from the entry itself (`docs/diagnostics.md` §4.4).
pub(crate) fn pass_through_unreferenced(ctx: &mut TypeCtx<'_>) {
    let entries = ctx.ast.errors.clone();
    let mut referenced = vec![false; entries.len()];
    for idx in 0..ctx.ast.node.nodes.len() {
        if let Some(NodeData::ErrorNode { error_index }) = ctx.node_data(idx) {
            let slot = *error_index as usize;
            if slot < referenced.len() {
                referenced[slot] = true;
            }
        }
    }

    for (i, entry) in entries.iter().enumerate() {
        if referenced[i] {
            continue;
        }
        push_pass_through(ctx, entry, None);
    }
}

/// Resolve `data.error_index` to the `ast.errors[]` entry it points at.
///
/// `input/` validates `error_index < errors.len()` before lowering; the fallback
/// keeps a non-conformant AST from panicking here.
fn resolve_entry(ctx: &mut TypeCtx<'_>, idx: usize) -> Option<AstError> {
    let error_index = match ctx.node_data(idx) {
        Some(NodeData::ErrorNode { error_index }) => *error_index as usize,
        _ => usize::MAX,
    };

    match ctx.ast.errors.get(error_index) {
        Some(entry) => Some(entry.clone()),
        None => {
            ctx.push_diag_hint(
                Severity::Warning,
                E_SCHEMA_VALIDATION,
                format!("ErrorNode references error_index {error_index} outside ast.errors"),
                Some(
                    "Re-run the parser: error_index must point at an existing errors[] entry"
                        .to_string(),
                ),
                idx,
            );
            None
        }
    }
}

/// Emit one pass-through diagnostic (§4.4): original `code` / `message`,
/// `source = "c-parser"`, `node_kind = "ErrorNode"` when the entry was reached
/// through a node, and the severity downgrade when `fail_on_error = false`.
fn push_pass_through(ctx: &mut TypeCtx<'_>, entry: &AstError, node_idx: Option<usize>) {
    let upstream = severity_from_str(&entry.severity);
    let (severity, hint) =
        if upstream == Severity::Error && !ctx.config.behavior.ast_errors_fail_on_error {
            (Severity::Warning, Some(DOWNGRADE_HINT.to_string()))
        } else {
            (upstream, None)
        };

    let span = match node_idx {
        Some(idx) => ctx.node_span(idx),
        None => Span {
            start: entry.span.start as usize,
            end: entry.span.end as usize,
        },
    };

    ctx.push_diagnostic(Diagnostic {
        severity,
        code: entry.code.clone(),
        message: entry.message.clone(),
        span: Some(span),
        node_kind: node_idx.map(|_| "ErrorNode".to_string()),
        hint,
        source: Some("c-parser".to_string()),
    });
}

/// Fold embedded newlines so the comment stays a single line.
fn single_line(text: &str) -> String {
    text.chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect()
}
