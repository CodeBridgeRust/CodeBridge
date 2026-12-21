//! Intermediate representation for C → Rust lowering.
//!
//! The IR is a clean, language-agnostic representation of C constructs
//! mapped to Rust equivalents. Each IR type carries `IrNodeMeta` which
//! holds the original source span and AST kind — everything else is
//! free of `kind`, `data.type`, and source-language identifiers.
//!
//! ## Modules
//!
//! - `meta` — `IrNodeMeta`: diagnostics metadata (span + AST kind).
//! - `types` — `IrType`: all C types mapped to Rust equivalents.
//! - `literal` — `IrCharLiteral`, `IrStringLiteral`, `CharPrefix`, `StringContext`.
//! - `expr` — `IrExpr`: all C expressions mapped to Rust IR.
//! - `stmt` — `IrStmt`: all C statements mapped to Rust IR.
//! - `items` — `IrItem`: functions, typedefs, structs, unions, enums, variables.
//! - `IrModule` — the container that `SourceLowering` produces.

pub mod expr;
pub mod items;
pub mod literal;
pub mod meta;
pub mod stmt;
pub mod types;

// Re-export all types for convenient access from the parent module.
pub use expr::Expr;
pub use expr::SizeofOperand;
pub use items::EnumVariant;
pub use items::IrItem;
pub use items::Item;
pub use items::StructField;
pub use literal::CharPrefix;
pub use literal::IrCharLiteral;
pub use literal::IrStringLiteral;
pub use literal::StringContext;
pub use meta::IrNodeMeta;
pub use stmt::MatchArm;
pub use stmt::MatchPattern;
pub use stmt::Stmt;
pub use types::IrFloatKind;
pub use types::IrIntKind;
pub use types::IrType;
pub use types::IrUIntKind;
pub use types::Spanned;

/// Intermediate representation of a source file after lowering.
///
/// Each `SourceLowering` implementation converts a `ParsedAst` into this
/// structure so that the emitter has a stable, language-agnostic graph to
/// walk for code generation.
///
/// **MVP shape:** a simple container holding the original AST nodes.
/// Future phases will populate this with typed IR nodes (`Item`, `Stmt`,
/// `Expr`, `IrType`).
#[derive(Debug, Clone, Default)]
pub struct IrModule {
    /// All AST nodes, each annotated with (NodeKind, Option<NodeData>).
    ///
    /// Raw lowering scratch space: the source-language lowering branch fills
    /// this while walking the parsed AST. The emitter never reads it.
    pub nodes: Vec<(crate::ast::NodeKind, Option<crate::ast::NodeData>)>,

    /// Typed, language-agnostic items produced by lowering.
    ///
    /// This is the container the emitter walks: a flat list of `Item`s
    /// (functions, structs, unions, enums, typedefs, variables), each of
    /// which carries its own statements and expressions. The emitter matches
    /// on these IR variants only — never on `NodeKind`.
    pub items: Vec<Item>,
}
