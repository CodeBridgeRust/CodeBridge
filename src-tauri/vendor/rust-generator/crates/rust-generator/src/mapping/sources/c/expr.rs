//! C expression AST nodes → `IrExpr` lowering (ТЗ §13.7, `docs/codegen-map.md` §3.7–§3.8).
//!
//! Covers `Identifier`, `IntegerLiteral`, `FloatLiteral`, `BinaryExpr`,
//! `UnaryExpr`, `AssignmentExpr`, `CallExpr`, `MemberExpr`, `IndexExpr`,
//! `CastExpr`, `TernaryExpr`, `SizeofExpr` and the string / char literals
//! (delegated to `literal.rs`); `ParenExpr` is a transparent wrapper.
//! Constructs that cannot be translated keep a `W_UNSUPPORTED_CONSTRUCT`
//! diagnostic plus an `IrExpr::Unsupported` stub, so the output stays valid Rust.
//!
//! ## Hard constraints enforced here (task hand-off)
//!
//! - **Keyword identifiers.** A C identifier that is a Rust keyword
//!   (`match`, `type`, …) is renamed at lowering time with the configured
//!   `naming.keyword_suffix` (`match` → `match_`) and carries an
//!   `I_KEYWORD_RENAMED` **info** diagnostic (constraint #1,
//!   `docs/codegen-map.md` §3.7). The emitter's own sanitizer is idempotent
//!   over the renamed form.
//! - **Signed-overflow warning.** `+`, `-`, `*` whose operands are not proven
//!   unsigned / float / pointer raise `W_SEMANTIC_LOSS_SIGNED_OVERFLOW`
//!   (warning) whenever `behavior.overflow_strategy == RustDefault`
//!   (constraint #2): C signed overflow is UB, Rust's is a panic (debug) or
//!   wrap (release) — the semantics diverge. `Wrapping` / `Checked` strategies
//!   emulate C and suppress the warning.
//! - **Deref is its own IR node.** `*p` lowers to `IrExpr::Deref(p)` — never
//!   a plain `UnaryExpr` — so the emitter can localise `unsafe` around it:
//!   `unsafe { (*p) }` (constraint #3, ТЗ §13.10 / codegen-map §3.7).
//! - **Increment / decrement.** In value position the postfix form becomes
//!   the block `{ let __t = x; x += 1; __t }` and the prefix form
//!   `{ x += 1; x }` (`IrExpr::Block`, constraint #3) — C's side effect plus
//!   old / new value, expressible in Rust only as a statement block. In
//!   statement position (value discarded: `ExpressionStatement`, `for`-step)
//!   the plain in-place form `x += 1` / `x -= 1` is used.
//!
//! ## Signedness heuristic (MVP, no full type analysis)
//!
//! Operand classes come from literals (`u`/`U` suffix → unsigned, otherwise
//! signed for integers; float literals are floats) and from `TypeCtx::var_types`
//! (file-scope variables and function parameters registered by `items.rs`).
//! An unknown identifier is assumed signed — the C default — so the warning
//! stays conservative on the safe side rather than silently dropping UB.

use crate::ast::{NodeData, NodeKind};
use crate::config::OverflowStrategy;
use crate::diagnostics::{
    I_KEYWORD_RENAMED, W_SEMANTIC_LOSS_SIGNED_OVERFLOW, W_UNSUPPORTED_CONSTRUCT,
};
use crate::emitter::keywords::is_rust_keyword;
use crate::error::Severity;
use crate::mapping::ir::expr::{IrExpr, SizeofOperand};
use crate::mapping::ir::stmt::IrStmt;
use crate::mapping::ir::{Expr, IrNodeMeta, IrType, Stmt};

use super::literal;
use super::types::TypeCtx;

/// Lowering-owned temporary name for the postfix increment block
/// (`{ let __t = x; x += 1; __t }`). The `__` prefix is the reserved
/// lowering namespace (`docs/codegen-map.md` §3.6).
const INCREMENT_TEMP: &str = "__t";

/// C binary operators that translate 1:1 into Rust (`docs/codegen-map.md`
/// §3.7 `BinaryExpr` — identity mapping).
const BINARY_OPS: &[&str] = &[
    "+", "-", "*", "/", "%", "<<", ">>", "&", "|", "^", "==", "!=", "<", ">", "<=", ">=", "&&",
    "||",
];

/// Compound and plain assignment operators (`docs/codegen-map.md` §3.7
/// `AssignmentExpr`).
const ASSIGN_OPS: &[&str] = &[
    "=", "+=", "-=", "*=", "/=", "%=", "<<=", ">>=", "&=", "|=", "^=",
];

// ---------------------------------------------------------------------------
// Entry points
// ---------------------------------------------------------------------------

/// Lower the expression at `idx` in **value position** (its result is used).
pub(crate) fn lower_expression(ctx: &mut TypeCtx<'_>, idx: usize) -> Option<Expr> {
    let meta = ctx.meta(idx);
    let expr = match ctx.node_kind(idx) {
        NodeKind::Identifier => {
            let name = match ctx.node_data(idx) {
                Some(NodeData::Identifier { name }) if !name.is_empty() => name.clone(),
                _ => return unsupported(ctx, idx, "identifier has no name"),
            };
            lower_identifier(ctx, idx, &name)
        }

        NodeKind::IntegerLiteral => match ctx.node_data(idx) {
            Some(NodeData::IntegerLiteral { value, suffix }) => IrExpr::IntegerLiteral {
                value: value.clone(),
                suffix: suffix.clone(),
            },
            _ => return unsupported(ctx, idx, "integer literal has no value"),
        },

        NodeKind::FloatLiteral => {
            let (value, suffix) = match ctx.node_data(idx) {
                Some(NodeData::FloatLiteral { value, suffix }) => (value.clone(), suffix.clone()),
                _ => return unsupported(ctx, idx, "float literal has no value"),
            };
            if matches!(suffix.as_deref(), Some(s) if s.ends_with('l') || s.ends_with('L')) {
                // `long double` has no Rust counterpart: emit the literal as
                // `f64` and flag the precision loss (codegen-map §3.8).
                ctx.push_diag(
                    Severity::Warning,
                    W_UNSUPPORTED_CONSTRUCT,
                    "long-double float literal lowered as f64 (no Rust `long double`)".to_string(),
                    idx,
                );
            }
            IrExpr::FloatLiteral { value, suffix }
        }

        NodeKind::ParenExpr => {
            // Transparent wrapper: grouping is recovered by the emitter.
            return match ctx.child_indices(idx).first() {
                Some(&c) => lower_expression(ctx, c),
                None => unsupported(ctx, idx, "parenthesised expression is empty"),
            };
        }

        NodeKind::BinaryExpr => {
            let op = match ctx.node_data(idx) {
                Some(NodeData::BinaryExpr { op }) => op.clone(),
                _ => return unsupported(ctx, idx, "binary expression has no operator"),
            };
            if !BINARY_OPS.contains(&op.as_str()) {
                return unsupported(
                    ctx,
                    idx,
                    &format!("binary operator '{op}' has no Rust mapping"),
                );
            }
            let kids = ctx.child_indices(idx);
            if kids.len() != 2 {
                return unsupported(ctx, idx, "binary expression needs two operands");
            }
            let left = Box::new(lower_expression(ctx, kids[0])?);
            let right = Box::new(lower_expression(ctx, kids[1])?);
            check_signed_overflow(ctx, idx, &op, kids[0], kids[1]);
            IrExpr::BinaryExpr { op, left, right }
        }

        NodeKind::UnaryExpr => {
            let (op, prefix) = match ctx.node_data(idx) {
                Some(NodeData::UnaryExpr { op, prefix }) => (op.clone(), *prefix),
                _ => return unsupported(ctx, idx, "unary expression has no operator"),
            };
            let kids = ctx.child_indices(idx);
            if kids.len() != 1 {
                return unsupported(ctx, idx, "unary expression needs one operand");
            }
            match op.as_str() {
                // Constraint #3: dereference is a dedicated IR node so the
                // emitter wraps it in a localised `unsafe` block.
                "*" if prefix => IrExpr::Deref {
                    operand: Box::new(lower_expression(ctx, kids[0])?),
                },
                "++" | "--" => return lower_increment(ctx, idx, kids[0], &op, prefix),
                "+" | "-" | "!" | "~" | "&" => IrExpr::UnaryExpr {
                    op,
                    operand: Box::new(lower_expression(ctx, kids[0])?),
                },
                other => {
                    return unsupported(
                        ctx,
                        idx,
                        &format!("unary operator '{other}' is unsupported"),
                    )
                }
            }
        }

        NodeKind::AssignmentExpr => {
            let op = match ctx.node_data(idx) {
                Some(NodeData::AssignmentExpr { op }) => op.clone(),
                _ => return unsupported(ctx, idx, "assignment has no operator"),
            };
            if !ASSIGN_OPS.contains(&op.as_str()) {
                return unsupported(
                    ctx,
                    idx,
                    &format!("assignment operator '{op}' is unsupported"),
                );
            }
            let kids = ctx.child_indices(idx);
            if kids.len() != 2 {
                return unsupported(ctx, idx, "assignment needs left and right operands");
            }
            // C `p = 0` assigns the null pointer: capture the LHS type and
            // the RHS literal shape before lowering consumes them.
            let lhs_ty = ctx.infer_expr_type(kids[0]);
            let rhs_is_zero = matches!(
                ctx.node_data(kids[1]),
                Some(NodeData::IntegerLiteral { value, .. }) if value.trim() == "0"
            );
            let left = Box::new(lower_expression(ctx, kids[0])?);
            let right_raw = Box::new(lower_expression(ctx, kids[1])?);
            let right = if op == "="
                && rhs_is_zero
                && matches!(lhs_ty, Some(IrType::Pointer(..)))
            {
                // `p = 0` → `p = (0 as *mut T)` — a bare `0` is not a pointer
                // in Rust.
                Box::new(Expr {
                    meta: ctx.meta(kids[1]),
                    expr: IrExpr::CastExpr {
                        target: Box::new(lhs_ty.clone().expect("checked above")),
                        operand: right_raw,
                        via_transmute: false,
                        source: None,
                    },
                })
            } else {
                right_raw
            };
            IrExpr::AssignmentExpr { op, left, right }
        }

        NodeKind::StringLiteral => return literal::lower_string_literal(ctx, idx),

        NodeKind::CharLiteral => return literal::lower_char_literal(ctx, idx),

        NodeKind::CallExpr => {
            let is_macro = match ctx.node_data(idx) {
                Some(NodeData::CallExpr { is_macro }) => *is_macro,
                _ => None,
            };
            let kids = ctx.child_indices(idx);
            if kids.is_empty() {
                return unsupported(ctx, idx, "call expression has no callee");
            }
            let callee_type = ctx.infer_expr_type(kids[0]);
            let callee = Box::new(lower_expression(ctx, kids[0])?);
            let mut args = Vec::new();
            for &c in &kids[1..] {
                args.push(lower_expression(ctx, c)?);
            }

            // Hard rule (codegen-map §3.7): `is_macro == Some(true)` must never
            // produce `IrExpr::Call` — macro expansion is the preprocessor's job.
            if is_macro == Some(true) {
                ctx.push_diag(
                    Severity::Warning,
                    W_UNSUPPORTED_CONSTRUCT,
                    "macro invocation is not expanded in MVP".to_string(),
                    idx,
                );
                let mut operands = vec![*callee];
                operands.extend(args);
                return Some(Expr {
                    meta,
                    expr: IrExpr::Unsupported {
                        kind: "CallExpr".to_string(),
                        reason: "macro invocation".to_string(),
                        operands,
                    },
                });
            }

            let ret_type = Box::new(match callee_type {
                Some(IrType::Function { ret, .. }) => *ret,
                Some(ty) => ty,
                None => IrType::Opaque {
                    reason: "call return type unresolved".to_string(),
                },
            });
            IrExpr::CallExpr {
                callee,
                args,
                ret_type,
            }
        }

        NodeKind::MemberExpr => {
            let op = match ctx.node_data(idx) {
                Some(NodeData::MemberExpr { op }) => op.clone(),
                _ => return unsupported(ctx, idx, "member expression has no operator"),
            };
            if op != "." && op != "->" {
                return unsupported(
                    ctx,
                    idx,
                    &format!("member operator '{op}' is not `.` or `->`"),
                );
            }
            let kids = ctx.child_indices(idx);
            if kids.len() != 2 {
                return unsupported(ctx, idx, "member expression needs object and field");
            }
            let member = match ctx.ident_name(kids[1]) {
                Some(name) => name,
                None => return unsupported(ctx, idx, "member expression has no field name"),
            };
            let object = Box::new(lower_expression(ctx, kids[0])?);

            // Union access is `unsafe` in Rust, and `->` always is under Strict:
            // the flag tells the emitter which form to wrap.
            let base_type = ctx.infer_expr_type(kids[0]);
            let aggregate = match &base_type {
                Some(IrType::Named { name }) | Some(IrType::Typedef { name }) => Some(name.clone()),
                Some(IrType::Pointer(inner, _)) if op == "->" => match inner.as_ref() {
                    IrType::Named { name } | IrType::Typedef { name } => Some(name.clone()),
                    _ => None,
                },
                _ => None,
            };
            let is_union = aggregate
                .as_ref()
                .is_some_and(|name| ctx.union_names.contains(name));

            IrExpr::MemberExpr {
                op,
                object,
                member,
                is_union,
            }
        }

        NodeKind::IndexExpr => {
            let kids = ctx.child_indices(idx);
            if kids.len() != 2 {
                return unsupported(ctx, idx, "index expression needs base and index");
            }
            let base = Box::new(lower_expression(ctx, kids[0])?);
            let index = Box::new(lower_expression(ctx, kids[1])?);
            // `ptr_arith` is a lowering decision: the emitter renders
            // `unsafe { *base.add(index) }` only for a pointer base.
            let ptr_arith = matches!(ctx.infer_expr_type(kids[0]), Some(IrType::Pointer(..)));
            IrExpr::IndexExpr {
                base,
                index,
                ptr_arith,
            }
        }

        NodeKind::CastExpr => {
            let kids = ctx.child_indices(idx);
            if kids.len() != 2 {
                return unsupported(ctx, idx, "cast needs an operand and a target type");
            }
            let (expr_idx, type_idx) = if ctx.is_type_kind(&ctx.node_kind(kids[1])) {
                (kids[0], kids[1])
            } else {
                (kids[1], kids[0])
            };
            let operand = Box::new(lower_expression(ctx, expr_idx)?);
            let target = ctx.lower_type(type_idx);

            if let IrType::Opaque { reason } = &target {
                return Some(Expr {
                    meta,
                    expr: IrExpr::Unsupported {
                        kind: "CastExpr".to_string(),
                        reason: format!("cast to incomplete type: {reason}"),
                        operands: vec![*operand],
                    },
                });
            }

            // Rust cannot `as`-cast a data pointer to a function pointer, so the
            // emitter renders an `unsafe` `transmute` (codegen-map §3.7).
            let via_transmute = matches!(target, IrType::Function { .. });
            if via_transmute {
                ctx.push_diag(
                    Severity::Warning,
                    W_UNSUPPORTED_CONSTRUCT,
                    "function pointer cast requires unsafe transmute; verify ABI".to_string(),
                    idx,
                );
            }
            let source = ctx.infer_expr_type(expr_idx).map(Box::new);

            IrExpr::CastExpr {
                target: Box::new(target),
                operand,
                via_transmute,
                source,
            }
        }

        NodeKind::TernaryExpr => {
            let kids = ctx.child_indices(idx);
            if kids.len() != 3 {
                return unsupported(ctx, idx, "ternary expression needs three operands");
            }
            // C truthiness: the condition is tested against zero, never coerced
            // to a Rust `bool` (codegen-map §3.6).
            let condition = Box::new(Expr {
                meta: ctx.meta(kids[0]),
                expr: IrExpr::Truthy {
                    operand: Box::new(lower_expression(ctx, kids[0])?),
                },
            });
            IrExpr::TernaryExpr {
                condition,
                then_branch: Box::new(lower_expression(ctx, kids[1])?),
                else_branch: Box::new(lower_expression(ctx, kids[2])?),
            }
        }

        NodeKind::SizeofExpr => {
            let is_variadic = match ctx.node_data(idx) {
                Some(NodeData::SizeofExpr { is_variadic }) => *is_variadic,
                _ => false,
            };
            let kids = ctx.child_indices(idx);
            if kids.len() != 1 {
                return unsupported(ctx, idx, "sizeof needs one operand");
            }
            let operand_idx = kids[0];

            if is_variadic {
                return Some(unsupported_expr(ctx, idx, "sizeof... (variadic pack)"));
            }

            if ctx.is_type_kind(&ctx.node_kind(operand_idx)) {
                let ty = ctx.lower_type(operand_idx);
                if matches!(ty, IrType::Function { .. }) {
                    return Some(unsupported_expr(
                        ctx,
                        idx,
                        "sizeof of a function type; use core::mem::size_of::<Option<unsafe extern \"C\" fn(...)>>()",
                    ));
                }
                IrExpr::SizeofExpr {
                    is_variadic,
                    operand: SizeofOperand::Type(Box::new(ty)),
                }
            } else {
                // lvalue-only: `sizeof expr` maps to `size_of_val(&expr)`.
                if ctx.node_kind(operand_idx) != NodeKind::Identifier {
                    return Some(unsupported_expr(
                        ctx,
                        idx,
                        "sizeof operand is not a simple lvalue",
                    ));
                }
                IrExpr::SizeofExpr {
                    is_variadic,
                    operand: SizeofOperand::Expr(Box::new(lower_expression(ctx, operand_idx)?)),
                }
            }
        }

        other => {
            return unsupported(
                ctx,
                idx,
                &format!("expression {other:?} is lowered in a later task"),
            );
        }
    };

    Some(Expr { meta, expr })
}

/// Lower the expression at `idx` in **statement position** — its value is
/// discarded (`ExpressionStatement`, `for`-step). Postfix / prefix `++` / `--`
/// collapse to the in-place `x += 1` / `x -= 1` form instead of the
/// value-position temp block.
pub(crate) fn lower_expression_statement(ctx: &mut TypeCtx<'_>, idx: usize) -> Option<Expr> {
    let idx = unwrap_statement_expr(ctx, idx);
    let meta = ctx.meta(idx);

    if ctx.node_kind(idx) == NodeKind::UnaryExpr {
        let op = match ctx.node_data(idx) {
            Some(NodeData::UnaryExpr { op, .. }) => op.clone(),
            _ => String::new(),
        };
        if matches!(op.as_str(), "++" | "--") {
            let kids = ctx.child_indices(idx);
            if kids.len() != 1 {
                return unsupported(ctx, idx, "unary expression needs one operand");
            }
            return Some(increment_assignment(
                &meta,
                lower_expression(ctx, kids[0])?,
                &op,
            ));
        }
    }

    lower_expression(ctx, idx)
}

// ---------------------------------------------------------------------------
// Identifier
// ---------------------------------------------------------------------------

/// Lower an identifier reference, renaming Rust keywords with the configured
/// suffix and recording the mandated info diagnostic (constraint #1).
fn lower_identifier(ctx: &mut TypeCtx<'_>, idx: usize, name: &str) -> IrExpr {
    if is_rust_keyword(name) {
        let renamed = format!("{name}{}", ctx.config.naming.keyword_suffix);
        ctx.push_diag(
            Severity::Info,
            I_KEYWORD_RENAMED,
            format!("C identifier '{name}' renamed to '{renamed}' (Rust keyword)"),
            idx,
        );
        return IrExpr::Identifier { name: renamed };
    }
    IrExpr::Identifier {
        name: name.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Increment / decrement
// ---------------------------------------------------------------------------

/// Value-position `x++` / `++x` / `x--` / `--x` as a Rust block:
/// postfix → `{ let __t = x; x op= 1; __t }`, prefix → `{ x op= 1; x }`
/// (constraint #3 — the C side effect and old / new value both survive).
fn lower_increment(
    ctx: &mut TypeCtx<'_>,
    idx: usize,
    operand_idx: usize,
    op: &str,
    prefix: bool,
) -> Option<Expr> {
    let meta = ctx.meta(idx);
    let operand = lower_expression(ctx, operand_idx)?;

    let update = increment_assignment(&meta, operand.clone(), op);
    let update_stmt = Stmt {
        meta: meta.clone(),
        stmt: IrStmt::Expression(update),
    };

    let stmts = if prefix {
        vec![update_stmt, tail_expr(operand)]
    } else {
        vec![
            Stmt {
                meta: meta.clone(),
                stmt: IrStmt::Let {
                    name: INCREMENT_TEMP.to_string(),
                    mutable: false,
                    ty: None,
                    init: Some(operand.clone()),
                },
            },
            update_stmt,
            tail_expr(ident_expr(&meta, INCREMENT_TEMP)),
        ]
    };

    Some(Expr {
        meta,
        expr: IrExpr::Block { stmts },
    })
}

/// The in-place twin: `x += 1` / `x -= 1` as a value-less assignment.
fn increment_assignment(meta: &IrNodeMeta, operand: Expr, op: &str) -> Expr {
    let assign_op = if op == "++" { "+=" } else { "-=" };
    Expr {
        meta: meta.clone(),
        expr: IrExpr::AssignmentExpr {
            op: assign_op.to_string(),
            left: Box::new(operand),
            right: Box::new(Expr {
                meta: meta.clone(),
                expr: IrExpr::IntegerLiteral {
                    value: "1".to_string(),
                    suffix: None,
                },
            }),
        },
    }
}

/// An expression wrapped as the tail of an `IrExpr::Block`.
fn tail_expr(expr: Expr) -> Stmt {
    Stmt {
        meta: expr.meta.clone(),
        stmt: IrStmt::Expression(expr),
    }
}

fn ident_expr(meta: &IrNodeMeta, name: &str) -> Expr {
    Expr {
        meta: meta.clone(),
        expr: IrExpr::Identifier {
            name: name.to_string(),
        },
    }
}

// ---------------------------------------------------------------------------
// Signed-overflow detection
// ---------------------------------------------------------------------------

/// The C operand class the lowering can attribute to an expression subtree.
enum OperandClass {
    Signed,
    Unsigned,
    /// Float operand — signed-integer overflow semantics do not apply.
    Float,
    /// Pointer operand — `add`/`offset` lowering is a later task.
    Pointer,
    /// Type unknown; an identifier is treated as the C default (signed) only
    /// through [`OperandClass::assumed_signed`].
    Unknown,
}

impl OperandClass {
    /// Types that rule the signed-integer overflow warning out.
    fn excludes_overflow_warning(&self) -> bool {
        matches!(self, Self::Unsigned | Self::Float | Self::Pointer)
    }
}

/// Constraint #2: `+`, `-`, `*` over operands that are not proven unsigned /
/// float / pointer warn under the `RustDefault` overflow strategy.
fn check_signed_overflow(ctx: &mut TypeCtx<'_>, idx: usize, op: &str, left: usize, right: usize) {
    if !matches!(op, "+" | "-" | "*") {
        return;
    }
    if !matches!(
        ctx.config.behavior.overflow_strategy,
        OverflowStrategy::RustDefault
    ) {
        return;
    }
    if operand_class(ctx, left).excludes_overflow_warning()
        || operand_class(ctx, right).excludes_overflow_warning()
    {
        return;
    }
    ctx.push_diag(
        Severity::Warning,
        W_SEMANTIC_LOSS_SIGNED_OVERFLOW,
        format!(
            "`{op}` over signed operands: C signed overflow is UB, Rust panics (debug) or wraps (release)"
        ),
        idx,
    );
}

/// Classify the expression subtree at `idx` (best effort — unknown is
/// permitted and treated as signed by the warning gate).
fn operand_class(ctx: &TypeCtx<'_>, idx: usize) -> OperandClass {
    match ctx.node_kind(idx) {
        NodeKind::ParenExpr => ctx
            .child_indices(idx)
            .first()
            .map_or(OperandClass::Unknown, |&c| operand_class(ctx, c)),
        NodeKind::IntegerLiteral => match ctx.node_data(idx) {
            Some(NodeData::IntegerLiteral { suffix, .. }) => {
                if suffix
                    .as_deref()
                    .is_some_and(|s| s.to_ascii_lowercase().contains('u'))
                {
                    OperandClass::Unsigned
                } else {
                    OperandClass::Signed
                }
            }
            _ => OperandClass::Unknown,
        },
        NodeKind::FloatLiteral => OperandClass::Float,
        NodeKind::Identifier => match ctx.node_data(idx) {
            Some(NodeData::Identifier { name }) => match ctx.var_types.get(name) {
                Some(IrType::Int(_)) | Some(IrType::Char) => OperandClass::Signed,
                Some(IrType::UInt(_)) => OperandClass::Unsigned,
                Some(IrType::Float(_)) => OperandClass::Float,
                Some(IrType::Pointer(..)) => OperandClass::Pointer,
                _ => OperandClass::Unknown,
            },
            _ => OperandClass::Unknown,
        },
        NodeKind::AssignmentExpr => ctx
            .child_indices(idx)
            .first()
            .map_or(OperandClass::Unknown, |&c| operand_class(ctx, c)),
        NodeKind::UnaryExpr => {
            let op = match ctx.node_data(idx) {
                Some(NodeData::UnaryExpr { op, .. }) => op.clone(),
                _ => return OperandClass::Unknown,
            };
            match op.as_str() {
                "&" => OperandClass::Pointer,
                "*" => OperandClass::Unknown, // pointee type unresolvable without full analysis
                _ => ctx
                    .child_indices(idx)
                    .first()
                    .map_or(OperandClass::Unknown, |&c| operand_class(ctx, c)),
            }
        }
        _ => OperandClass::Unknown,
    }
}

// ---------------------------------------------------------------------------
// Small shared helpers
// ---------------------------------------------------------------------------

/// Peel a transparent `ExpressionStatement` / `ParenExpr` wrapper so the
/// statement-position entry point reaches the inner expression node.
fn unwrap_statement_expr(ctx: &mut TypeCtx<'_>, idx: usize) -> usize {
    if matches!(
        ctx.node_kind(idx),
        NodeKind::ExpressionStatement | NodeKind::ParenExpr
    ) {
        if let Some(&c) = ctx.child_indices(idx).first() {
            return unwrap_statement_expr(ctx, c);
        }
    }
    idx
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

/// Record a `W_UNSUPPORTED_CONSTRUCT` diagnostic and yield the `Unsupported`
/// stub, so the emitter still renders a syntactically valid expression with a
/// `// TODO` marker (codegen-map §3.7).
fn unsupported_expr(ctx: &mut TypeCtx<'_>, idx: usize, reason: &str) -> Expr {
    ctx.push_diag(
        Severity::Warning,
        W_UNSUPPORTED_CONSTRUCT,
        reason.to_string(),
        idx,
    );
    Expr {
        meta: ctx.meta(idx),
        expr: IrExpr::Unsupported {
            kind: format!("{:?}", ctx.node_kind(idx)),
            reason: reason.to_string(),
            operands: ctx
                .child_indices(idx)
                .into_iter()
                .filter_map(|c| lower_expression(ctx, c))
                .collect(),
        },
    }
}
