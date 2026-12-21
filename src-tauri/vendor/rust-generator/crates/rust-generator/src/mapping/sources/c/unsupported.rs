//! Unsupported-construct policy (`behavior.unsupported_policy`, ТЗ §8,
//! `docs/diagnostics.md` §4.2).
//!
//! A `kind` that the schema knows but the C lowering branch has no rule for is
//! recorded as `W_UNSUPPORTED_CONSTRUCT` and rendered according to the policy:
//!
//! | `unsupported_policy` | Output at the node |
//! |---|---|
//! | `TodoComment` (default) | `// TODO: unsupported <kind>` |
//! | `CompileError` | `compile_error!("unsupported construct: <kind>")` |
//! | `Skip` | nothing |
//!
//! The warning is recorded for **every** policy: `Skip` suppresses the output,
//! not the diagnostic, so `GenerationStatus` stays `Partial` and the caller can
//! still see what was dropped.
//!
//! The policy is applied in item position only — the IR has no comment statement
//! (`error_node.rs`), so a statement-position unsupported construct contributes
//! the warning and no code.

use crate::config::UnsupportedPolicy;
use crate::diagnostics::W_UNSUPPORTED_CONSTRUCT;
use crate::error::Severity;
use crate::mapping::ir::IrItem;

use super::types::TypeCtx;

/// Record `W_UNSUPPORTED_CONSTRUCT` for the node at `idx` and build the item the
/// policy prescribes (`None` for `Skip`).
pub(crate) fn unsupported_item(ctx: &mut TypeCtx<'_>, idx: usize) -> Option<IrItem> {
    let kind_name = format!("{:?}", ctx.node_kind(idx));

    ctx.push_diag(
        Severity::Warning,
        W_UNSUPPORTED_CONSTRUCT,
        format!("unsupported construct: {kind_name}"),
        idx,
    );

    match ctx.config.behavior.unsupported_policy {
        UnsupportedPolicy::TodoComment => Some(IrItem::Comment {
            text: format!("TODO: unsupported {kind_name}"),
        }),
        UnsupportedPolicy::CompileError => Some(IrItem::CompileError {
            message: format!("unsupported construct: {kind_name}"),
        }),
        UnsupportedPolicy::Skip => None,
    }
}
