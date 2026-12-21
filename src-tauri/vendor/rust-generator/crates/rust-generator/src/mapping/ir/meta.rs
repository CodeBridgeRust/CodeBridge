//! Diagnostics metadata carried by every IR node.
//!
//! `IrNodeMeta` is the only place where AST information leaks into the IR:
//! - `ast_span` — original source `[start, end)` for diagnostic spans
//! - `ast_kind` — original `NodeKind` for diagnostic reporting
//!
//! All other IR types are language-agnostic: no `kind`, no `data.type`,
//! no embedded source-language identifiers.

/// Metadata attached to every IR node for diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrNodeMeta {
    /// Byte range `[start, end)` into the original C source.
    pub ast_span: crate::error::Span,
    /// Original AST node kind (preserved for diagnostic reporting).
    pub ast_kind: crate::ast::NodeKind,
}

impl IrNodeMeta {
    /// Create a new `IrNodeMeta` from a source span and AST kind.
    pub fn new(span: crate::error::Span, kind: crate::ast::NodeKind) -> Self {
        Self {
            ast_span: span,
            ast_kind: kind,
        }
    }
}
