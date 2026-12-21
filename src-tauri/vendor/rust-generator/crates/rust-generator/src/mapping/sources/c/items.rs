//! C declaration items → `IrItem` lowering (ТЗ §13, `docs/codegen-map.md` §3.3–§3.4).
//!
//! Covers `StructDeclaration`, `UnionDeclaration`, `EnumDeclaration` and
//! `VariableDeclaration` at translation-unit / file scope. `TypedefDeclaration`
//! and function items are lowered in `mod.rs` / later tasks.
//!
//! ## Hard constraints enforced here (task hand-off)
//!
//! - `struct` / `union` always map to `#[repr(C)]` items (the emitter emits
//!   `#[repr(C)]` for every `IrItem::Struct` / `IrItem::Union`).
//! - Anonymous aggregates get a deterministic generated name
//!   (`AnonStruct1`, `AnonUnion1`, `AnonEnum1`, …) plus an
//!   `I_ANON_TYPE_GENERATED` **info** diagnostic (docs/diagnostics.md §4.3).
//! - An empty `struct` / `union` gets a single synthetic `_opaque: [u8; 0]`
//!   field so the emitted `#[repr(C)]` item has at least one field (a fieldless
//!   `#[repr(C)] struct Name { }` is not emitted).
//! - `enum` is **not** lowered to a Rust `enum`: the emitter renders it as
//!   `pub type NAME = <int>;` followed by `pub const VARIANT: NAME = <value>;`.
//!   Implicit enumerator values are counted with a `last_enum_value` counter
//!   that is **local to each `EnumDeclaration`** and never leaks across
//!   neighbouring enums (docs/codegen-map.md §3.4 `Enumerator`).
//! - `const` is a *type* qualifier, not a storage class. A `data.storage_class`
//!   of `"const"` is an artefact → `W_UNSUPPORTED_CONSTRUCT` and the
//!   declaration is then handled as if it had no storage class. The value-level
//!   `const` token is already dropped by `types.rs` (`IrType` keeps pointer
//!   `const`-ness only).
//! - Variable storage class routing (within the existing IR model):
//!   `static` → a Rust `static` (`IrItem::Variable { storage_class: "static" }`,
//!   the emitter's `IrItem::Static` outcome); `extern` → an `extern "C"` block
//!   (`IrItem::ExternBlock` outcome); everything else (file-scope C global) →
//!   a `static` item.
//!
//! ## AST layout assumptions (schema v1.0)
//!
//! - `struct` / `union` members and function parameters share one declarator
//!   form: a `ParameterDeclaration` child carrying `data.name` and a nested type
//!   subtree (lowered with `TypeCtx::lower_declaration_type`).
//! - `EnumDeclaration` children are `Enumerator` nodes (`data.type: "Enumerator"`,
//!   `{ name, value: Option<String> }`); `value: None` / absent means implicit.
//! - `VariableDeclaration` children are the type root plus an optional
//!   initialiser expression. The declaration name lives in `data.name`.

use crate::ast::{NodeData, NodeKind};
use crate::diagnostics::{I_ANON_TYPE_GENERATED, W_UNSUPPORTED_CONSTRUCT};
use crate::error::Severity;
use crate::mapping::ir::expr::IrExpr;
use crate::mapping::ir::stmt::IrStmt;
use crate::mapping::ir::{
    EnumVariant, Expr, IrIntKind, IrItem, IrType, IrUIntKind, Item, Spanned, Stmt,
    StructField,
};

use super::expr::lower_expression;
use super::stmt::{collect_assigned_names, lower_block, lower_gotos_in_body};
use super::types::TypeCtx;

// ---------------------------------------------------------------------------
// Aggregate helpers (struct / union)
// ---------------------------------------------------------------------------

/// Lower `struct Name { fields }`. `Name` may be anonymous.
pub(crate) fn lower_struct(ctx: &mut TypeCtx<'_>, idx: usize) -> Item {
    let name = anon_or_named(ctx, idx, AnonKind::Struct);
    let fields = lower_members(ctx, idx);
    Item {
        meta: ctx.meta(idx),
        item: IrItem::Struct {
            name: Some(name),
            fields: fields_or_opaque(fields),
            storage_class: String::new(),
        },
    }
}

/// Lower `union Name { members }`. `Name` may be anonymous.
pub(crate) fn lower_union(ctx: &mut TypeCtx<'_>, idx: usize) -> Item {
    let name = anon_or_named(ctx, idx, AnonKind::Union);
    // Register the tag so `MemberExpr` resolving to it is recognised as a union
    // access and gets the `unsafe` wrapper (codegen-map §3.7).
    ctx.union_names.insert(name.clone());
    let members = lower_members(ctx, idx);
    Item {
        meta: ctx.meta(idx),
        item: IrItem::Union {
            name: Some(name),
            members: fields_or_opaque(members),
            storage_class: String::new(),
        },
    }
}

/// Which aggregate tag an anonymous-name counter belongs to.
enum AnonKind {
    Struct,
    Union,
    Enum,
}

/// Resolve the emitted name of an aggregate / enum tag. A present, non-empty
/// `data` name wins; otherwise a deterministic `Anon{Kind}{N}` name is
/// generated and an `I_ANON_TYPE_GENERATED` info diagnostic is recorded.
fn anon_or_named(ctx: &mut TypeCtx<'_>, idx: usize, kind: AnonKind) -> String {
    let declared = match ctx.node_data(idx) {
        Some(NodeData::StructDef { name })
        | Some(NodeData::UnionDef { name })
        | Some(NodeData::EnumDef { name }) => name.clone(),
        _ => None,
    };
    if let Some(name) = declared {
        if !name.is_empty() {
            return name;
        }
    }

    let (prefix, counter) = match kind {
        AnonKind::Struct => {
            ctx.anon_struct += 1;
            ("AnonStruct", ctx.anon_struct)
        }
        AnonKind::Union => {
            ctx.anon_union += 1;
            ("AnonUnion", ctx.anon_union)
        }
        AnonKind::Enum => {
            ctx.anon_enum += 1;
            ("AnonEnum", ctx.anon_enum)
        }
    };
    let generated = format!("{prefix}{counter}");
    let noun = match kind {
        AnonKind::Struct => "struct",
        AnonKind::Union => "union",
        AnonKind::Enum => "enum",
    };
    ctx.push_diag(
        Severity::Info,
        I_ANON_TYPE_GENERATED,
        format!("anonymous {noun} got generated name '{generated}'"),
        idx,
    );
    generated
}

/// Collect the struct/union member fields. Each member is a
/// `ParameterDeclaration` declarator child; its type is lowered through the
/// shared type machinery.
fn lower_members(ctx: &mut TypeCtx<'_>, idx: usize) -> Vec<StructField> {
    let mut fields = Vec::new();
    for child in ctx.child_indices(idx) {
        if ctx.node_kind(child) != NodeKind::ParameterDeclaration {
            continue;
        }
        let name = match ctx.node_data(child) {
            Some(NodeData::ParameterDecl { name }) if !name.is_empty() => Some(name.clone()),
            _ => None,
        };
        let ty = ctx.lower_declaration_type(child);
        fields.push(StructField {
            ty: Spanned {
                meta: ctx.meta(child),
                ty,
                name: String::new(),
            },
            name,
            bit_width: None,
        });
    }
    fields
}

/// An empty `#[repr(C)]` aggregate gets the synthetic `_opaque: [u8; 0]` field
/// so the emitter produces a fieldless-but-valid layout item.
fn fields_or_opaque(fields: Vec<StructField>) -> Vec<StructField> {
    if !fields.is_empty() {
        return fields;
    }
    vec![StructField {
        ty: Spanned {
            meta: crate::mapping::ir::IrNodeMeta::new(
                crate::error::Span::default(),
                NodeKind::StructDeclaration,
            ),
            ty: IrType::Array(Box::new(IrType::UInt(IrUIntKind::UChar)), Some(0)),
            name: String::new(),
        },
        name: Some("_opaque".to_string()),
        bit_width: None,
    }]
}

// ---------------------------------------------------------------------------
// Enum
// ---------------------------------------------------------------------------

/// Lower `enum Name { enumerators }`.
///
/// Produces `IrItem::Enum` with an explicit `c_int`-backed underlying type so
/// the emitter can render `pub type NAME = <int>;` + `pub const VARIANT: NAME = value;`.
/// Implicit values are counted with a **local** `next` value (the C-correct
/// `last_enum_value + 1`), reset for every `EnumDeclaration`.
pub(crate) fn lower_enum(ctx: &mut TypeCtx<'_>, idx: usize) -> Item {
    let name = anon_or_named(ctx, idx, AnonKind::Enum);

    let declared: Vec<usize> = ctx
        .child_indices(idx)
        .into_iter()
        .filter(|&c| ctx.node_kind(c) == NodeKind::Enumerator)
        .collect();

    let mut variants = Vec::new();
    // `next` is the value an implicit enumerator receives; equivalently
    // `last_enum_value + 1` seeded so the *first* implicit value is 0 (C rule).
    let mut next: i64 = 0;

    for child in declared {
        let (name, explicit) = match ctx.node_data(child) {
            Some(NodeData::Enumerator { name, value }) => (name.clone(), value.clone()),
            _ => (String::new(), None),
        };

        let value = match explicit {
            Some(text) => match parse_c_integer(&text) {
                Some(v) => {
                    next = v + 1;
                    integer_expr(v.to_string(), ctx.meta(child))
                }
                None => {
                    ctx.push_diag(
                        Severity::Warning,
                        W_UNSUPPORTED_CONSTRUCT,
                        format!(
                            "enumerator '{name}' has a non-constant value '{text}'; using implicit counting"
                        ),
                        child,
                    );
                    let implicit = next;
                    next += 1;
                    integer_expr(implicit.to_string(), ctx.meta(child))
                }
            },
            None => {
                let implicit = next;
                next += 1;
                integer_expr(implicit.to_string(), ctx.meta(child))
            }
        };

        variants.push(EnumVariant {
            name,
            value: Some(value),
        });
    }

    Item {
        meta: ctx.meta(idx),
        item: IrItem::Enum {
            name: Some(name),
            underlying_type: Some(Spanned {
                meta: ctx.meta(idx),
                ty: IrType::Int(IrIntKind::Int),
                name: String::new(),
            }),
            variants,
            storage_class: String::new(),
        },
    }
}

// ---------------------------------------------------------------------------
// Variable
// ---------------------------------------------------------------------------

/// Lower a file-scope `VariableDeclaration`.
///
/// Storage-class routing follows the task hand-off:
/// `static` → Rust `static`, `extern` → `extern "C"` block, otherwise a
/// file-scope `static` global. A `storage_class == "const"` (which is not a
/// real C storage class) yields `W_UNSUPPORTED_CONSTRUCT` and is then treated
/// as having no storage class.
pub(crate) fn lower_variable(ctx: &mut TypeCtx<'_>, idx: usize) -> Item {
    let (mut name, mut storage_class) = match ctx.node_data(idx) {
        Some(NodeData::VariableDecl {
            name,
            storage_class,
        }) => (name.clone(), storage_class.clone()),
        _ => (String::new(), String::new()),
    };

    if storage_class == "const" {
        // `const` is a type qualifier, never a storage class (task hard rule).
        ctx.push_diag(
            Severity::Warning,
            W_UNSUPPORTED_CONSTRUCT,
            "unexpected storage_class = const; `const` is a type qualifier, not a storage class"
                .to_string(),
            idx,
        );
        storage_class = String::new();
    }

    let ty = ctx.lower_declaration_type(idx);
    let init = lower_variable_init(ctx, idx);

    if name.is_empty() {
        name = format!("anon_var_{}", ctx.meta(idx).ast_span.start);
    } else {
        // Register the global's type so expression lowering can decide
        // operand signedness for the overflow warning.
        ctx.var_types.insert(name.clone(), ty.clone());
    }

    Item {
        meta: ctx.meta(idx),
        item: IrItem::Variable {
            name,
            ty: Spanned {
                meta: ctx.meta(idx),
                ty,
                name: String::new(),
            },
            init,
            storage_class,
        },
    }
}

/// Extract the initialiser expression. The initialiser is the first child that
/// is not the declared type; string literals reach `literal.rs`, which resolves
/// `StringContext` from this declaration (`char s[] = "hello"` → `Array`).
fn lower_variable_init(ctx: &mut TypeCtx<'_>, idx: usize) -> Option<Expr> {
    for child in ctx.child_indices(idx) {
        if ctx.is_type_kind(&ctx.node_kind(child)) {
            continue;
        }
        return lower_expression(ctx, child);
    }
    None
}

// ---------------------------------------------------------------------------
// Function definition / prototype
// ---------------------------------------------------------------------------

/// Lower a `FunctionDefinition`.
///
/// The prototype / definition split follows the ТЗ §5.7 heuristic: a
/// `CompoundStatement` child marks a full definition (its children become the
/// function body); without one the item is a prototype and becomes
/// `IrItem::ExternFnDecl`, which the emitter renders inside an `extern "C"`
/// block (`docs/codegen-map.md` §3.2). The return type is the first explicit
/// type subtree among the children that is not a parameter, the body, or the
/// declarator's own name — its absence means `void` (a `void` return emits no
/// `-> ()` arrow).
pub(crate) fn lower_function(ctx: &mut TypeCtx<'_>, idx: usize) -> Item {
    let (name, storage_class) = match ctx.node_data(idx) {
        Some(NodeData::FunctionDef {
            name,
            storage_class,
        }) => (name.clone(), storage_class.clone()),
        _ => (String::new(), String::new()),
    };

    let kids = ctx.child_indices(idx);

    // A `CompoundStatement` child is the definition marker (ТЗ §5.7); the last
    // such child is the body.
    let body_idx = kids
        .iter()
        .rev()
        .find(|&&c| ctx.node_kind(c) == NodeKind::CompoundStatement)
        .copied();

    // Parameters are the `ParameterDeclaration` children. A childless one is a
    // C `(void)` placeholder and produces no Rust parameter.
    let param_idxs: Vec<usize> = kids
        .iter()
        .filter(|&&c| ctx.node_kind(c) == NodeKind::ParameterDeclaration)
        .filter(|&&c| !ctx.child_indices(c).is_empty())
        .copied()
        .collect();
    let params: Vec<Spanned> = param_idxs
        .into_iter()
        .map(|c| {
            let name = match ctx.node_data(c) {
                Some(NodeData::ParameterDecl { name }) => name.clone(),
                _ => String::new(),
            };
            let ty = ctx.lower_declaration_type(c);
            if !name.is_empty() {
                // Register parameter types (last declaration wins) so the
                // expression stage can read operand signedness. This is a
                // flat heuristic — MVP has no scope tracking.
                ctx.var_types.insert(name.clone(), ty.clone());
            }
            Spanned {
                meta: ctx.meta(c),
                ty,
                name,
            }
        })
        .collect();

    // Return type: the first explicit type subtree that is not a parameter, the
    // body, or the declarator's name. Absent → `void`.
    let ret_ty = kids
        .iter()
        .find(|&&c| is_return_type_kind(ctx, c, &name))
        .map(|&c| ctx.lower_type(c))
        .unwrap_or(IrType::Void);

    // ТЗ §5.7: a `FunctionDefinition` with no `CompoundStatement` child is a
    // prototype, not a definition → `IrItem::ExternFnDecl` (the emitter renders
    // it inside an `extern "C"` block, `docs/codegen-map.md` §3.2). The storage
    // class carries no meaning there: the linkage is already `extern "C"`.
    if body_idx.is_none() {
        return Item {
            meta: ctx.meta(idx),
            item: IrItem::ExternFnDecl {
                abi: "C",
                name,
                ret: Spanned {
                    meta: ctx.meta(idx),
                    ty: ret_ty,
                    name: String::new(),
                },
                params,
            },
        };
    }

    // goto / labels anywhere in the body are rewritten into the function-local
    // `__state` state machine here — inside `IrFn.body`, never at module level
    // (docs/codegen-map.md §3.6 `GotoStatement`). The assigned-name pre-pass
    // runs first so block-scope `let` bindings can pick the right mutability.
    let body = body_idx.map(|b| {
        ctx.assigned_names.clear();
        collect_assigned_names(ctx, b);
        let mut stmts = lower_block(ctx, b);
        lower_gotos_in_body(ctx, &mut stmts, idx);
        // C fall-through: a non-void function whose block ends without
        // `return` still needs a tail value in Rust (C's `main` implicitly
        // returns 0 on fall-through).
        if !matches!(ret_ty, IrType::Void) {
            let ends_with_return = stmts
                .last()
                .map_or(false, |s| matches!(s.stmt, IrStmt::Return { .. }));
            if !ends_with_return {
                stmts.push(Stmt {
                    meta: ctx.meta(b),
                    stmt: IrStmt::Return {
                        value: Some(Expr {
                            meta: ctx.meta(b),
                            expr: IrExpr::IntegerLiteral {
                                value: "0".to_string(),
                                suffix: None,
                            },
                        }),
                    },
                });
            }
        }
        stmts
    });

    Item {
        meta: ctx.meta(idx),
        item: IrItem::Function {
            name,
            ret: Spanned {
                meta: ctx.meta(idx),
                ty: ret_ty,
                name: String::new(),
            },
            params,
            body,
            storage_class,
        },
    }
}

/// Whether the child at `idx` supplies a function's return type. A bare
/// identifier counts only when it is not the declarator's own name (which the
/// schema also nests as an `Identifier` child).
fn is_return_type_kind(ctx: &TypeCtx<'_>, idx: usize, fn_name: &str) -> bool {
    match ctx.node_kind(idx) {
        NodeKind::TypeSpecifier
        | NodeKind::PointerType
        | NodeKind::ArrayType
        | NodeKind::FunctionType
        | NodeKind::StructDeclaration
        | NodeKind::UnionDeclaration
        | NodeKind::EnumDeclaration => true,
        NodeKind::Identifier => match ctx.node_data(idx) {
            Some(NodeData::Identifier { name }) => !name.is_empty() && name != fn_name,
            _ => false,
        },
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Small shared helpers
// ---------------------------------------------------------------------------

fn integer_expr(value: String, meta: crate::mapping::ir::IrNodeMeta) -> Expr {
    Expr {
        meta,
        expr: IrExpr::IntegerLiteral {
            value,
            suffix: None,
        },
    }
}

/// Parse a C integer literal into an `i64`. Supports decimal, `0x` / `0b` /
/// `0o` / legacy `0`-octal, leading `+`/`-`, and strips C integer suffixes
/// (`u`, `l`, `ul`, `ll`, `ull`). Returns `None` for non-numeric expressions.
pub(crate) fn parse_c_integer(text: &str) -> Option<i64> {
    let t = text.trim();
    let (neg, t) = if let Some(rest) = t.strip_prefix('-') {
        (true, rest.trim_start())
    } else if let Some(rest) = t.strip_prefix('+') {
        (false, rest.trim_start())
    } else {
        (false, t)
    };

    let lower = t.to_ascii_lowercase();
    let (digits, radix) = if let Some(hex) = lower.strip_prefix("0x") {
        (hex, 16)
    } else if let Some(bin) = lower.strip_prefix("0b") {
        (bin, 2)
    } else if let Some(oct) = lower.strip_prefix("0o") {
        (oct, 8)
    } else if lower.len() > 1 && lower.starts_with('0') {
        (&lower[1..], 8)
    } else {
        (lower.as_str(), 10)
    };

    let cleaned: String = digits
        .chars()
        .filter(|c| !matches!(c, 'u' | 'U' | 'l' | 'L'))
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    let value = i64::from_str_radix(&cleaned, radix).ok()?;
    Some(if neg { -value } else { value })
}
