//! C-language lowering branch.
//!
//! Implemented so far: type lowering (`types.rs` — `TypeSpecifier`,
//! `PointerType`, `ArrayType`, `FunctionType`, typedef chains),
//! `TypedefDeclaration` items, aggregate / variable / function declarations
//! (`items.rs` — `StructDeclaration`, `UnionDeclaration`, `EnumDeclaration`,
//! `VariableDeclaration`, `FunctionDefinition`), `ErrorNode` diagnostics
//! (`error_node.rs`), preprocessor directives (`preprocessor.rs` —
//! `#include` / `#define` / `#undef` / `#pragma` / `#line` / `#error` /
//! `#warning`, plus `#if`-family blocks as [`IrItem::CfgBlock`]) and the
//! unsupported-construct policy (`unsupported.rs`): a `kind` the schema knows
//! but no branch handles is recorded as `W_UNSUPPORTED_CONSTRUCT` and rendered
//! per `behavior.unsupported_policy` (`// TODO: unsupported <kind>`,
//! `compile_error!(…)` or nothing).

mod error_node;
mod expr;
mod items;
mod literal;
mod preprocessor;
mod stmt;
mod types;
mod unsupported;

use crate::ast::{severity_from_str, NodeData, NodeId, NodeKind};
use crate::config::GeneratorConfig;
use crate::diagnostics::collector::DiagnosticCollector;
use crate::error::Severity;
use crate::input::ParsedAst;
use crate::mapping::ir::{IrItem, IrModule, Item, Spanned};
use crate::mapping::sources::{LoweringError, SourceLowering};

use types::TypeCtx;

use error_node::{lower_error_node, pass_through_unreferenced};
use items::{lower_enum, lower_function, lower_struct, lower_union, lower_variable};
use preprocessor::{cfg_condition, is_preprocessor_kind, lower_preprocessor};
use unsupported::unsupported_item;

/// C lowering implementation.
#[derive(Debug, Clone, Copy, Default)]
pub struct CLowering;

impl SourceLowering for CLowering {
    fn language(&self) -> &'static str {
        "c"
    }

    fn lower(
        &self,
        ast: &ParsedAst,
        config: &GeneratorConfig,
        diagnostics: &mut DiagnosticCollector,
    ) -> Result<IrModule, LoweringError> {
        let mut module = IrModule::default();

        // An AST without nodes has no resolvable root — empty module.
        let root_idx = match ast.node_index.get(&NodeId(ast.info.root)) {
            Some(&idx) if ast.node.nodes.get(idx).is_some() => idx,
            _ => return Ok(module),
        };

        let mut ctx = TypeCtx::new(ast, config, diagnostics);

        // `ast.errors[]` policy (docs/diagnostics.md §4.1, §4.4): with
        // `ast_errors_fail_on_error` an upstream `Error` entry is fatal;
        // otherwise every entry that no `ErrorNode` references is passed
        // through without node context.
        if config.behavior.ast_errors_fail_on_error {
            let count = ast
                .errors
                .iter()
                .filter(|e| severity_from_str(&e.severity) == Severity::Error)
                .count();
            if count > 0 {
                return Err(LoweringError::AstErrorsFatal { count });
            }
        }
        pass_through_unreferenced(&mut ctx);

        // `TranslationUnit` children in document order (no reordering, §3.1).
        for idx in ctx.child_indices(root_idx) {
            let (kind, data) = ast.kind_data[idx].clone();
            module.nodes.push((kind.clone(), data.clone())); // raw scratch space

            for item in lower_items(&mut ctx, idx) {
                module.items.push(item);
            }
        }

        Ok(module)
    }
}

// ---------------------------------------------------------------------------
// Item dispatch
// ---------------------------------------------------------------------------

/// Lower the item rooted at `idx`. `None` — the kind has no lowering branch or
/// produces no item of its own.
fn lower_item(ctx: &mut TypeCtx<'_>, idx: usize) -> Option<IrItem> {
    match ctx.node_kind(idx) {
        NodeKind::TypedefDeclaration => {
            let name = match ctx.node_data(idx) {
                Some(NodeData::TypedefDecl { name }) => name.clone(),
                _ => String::new(),
            };
            let aliased_ty = ctx.lower_declaration_type(idx);
            // Register the resolved alias so later typedef chains
            // (`typedef A B; typedef B C;`) expand recursively.
            ctx.typedefs.insert(name.clone(), aliased_ty.clone());
            Some(IrItem::Typedef {
                name,
                aliased: Spanned {
                    meta: ctx.meta(idx),
                    ty: aliased_ty,
                    name: String::new(),
                },
            })
        }
        NodeKind::StructDeclaration => Some(lower_struct(ctx, idx).item),
        NodeKind::UnionDeclaration => Some(lower_union(ctx, idx).item),
        NodeKind::EnumDeclaration => Some(lower_enum(ctx, idx).item),
        NodeKind::VariableDeclaration => Some(lower_variable(ctx, idx).item),
        NodeKind::FunctionDefinition => Some(lower_function(ctx, idx).item),
        // `ErrorNode`: diagnostic only, its `children` are never walked
        // (ТЗ §13.17). The comment item appears only when
        // `embed_diagnostics_as_comments` is on.
        NodeKind::ErrorNode => lower_error_node(ctx, idx).map(|item| item.item),
        kind if is_preprocessor_kind(&kind) => lower_preprocessor(ctx, idx),
        // Known to the schema but with no lowering branch: the policy decides
        // what the node contributes (`docs/diagnostics.md` §4.2).
        _ => unsupported_item(ctx, idx),
    }
}

/// Items produced by the node at `idx`. A vector because a conditional region
/// yields several items (a `CfgBlock`, or a fallback comment plus the items the
/// directive guards), while every other item yields exactly one.
fn lower_items(ctx: &mut TypeCtx<'_>, idx: usize) -> Vec<Item> {
    match ctx.node_kind(idx) {
        // `#if` / `#ifdef` / `#ifndef` guard a *region* of items, so the region
        // is assembled here; every other directive is self-contained.
        NodeKind::PreprocessorIf | NodeKind::PreprocessorIfdef | NodeKind::PreprocessorIfndef => {
            if ctx.config.behavior.preprocessor_translation {
                lower_conditional(ctx, idx)
            } else {
                Vec::new()
            }
        }
        _ => lower_item(ctx, idx)
            .map(|item| Item {
                meta: ctx.meta(idx),
                item,
            })
            .into_iter()
            .collect(),
    }
}

/// One `cfg` branch of a conditional region: the Rust condition (`None` for the
/// `#else` branch), the directive node the branch came from (its meta marks the
/// generated item) and the branch's items.
type CfgBranch = (Option<String>, usize, Vec<Item>);

/// `#if` / `#ifdef` / `#ifndef` (with `#elif` / `#else`): the guarded children
/// become `IrItem::CfgBlock`s (`codegen-map.md` §3.9). An `#elif` chain is
/// flattened into sibling blocks whose conditions carry the negations of every
/// branch above them — `#[cfg(A)] …`, `#[cfg(all(not(A), B))] …`,
/// `#[cfg(not(any(A, B)))] …` — because a nested block could not inherit the
/// `not(...)` guard of its parent. `CfgBlock::else_items` therefore stays
/// empty: the `#else` branch is its own block with a negated condition.
fn lower_conditional(ctx: &mut TypeCtx<'_>, idx: usize) -> Vec<Item> {
    let condition = match cfg_condition(ctx, idx) {
        Some(cond) => cond,
        None => return conditional_fallback(ctx, idx, "unsupported_conditional"),
    };

    let mut branches: Vec<CfgBranch> = vec![(Some(condition), idx, Vec::new())];

    for child in ctx.child_indices(idx) {
        match ctx.node_kind(child) {
            // Boundary markers carry no items of their own.
            NodeKind::PreprocessorEndif => continue,
            NodeKind::PreprocessorElse => {
                let already_has_else = branches.iter().any(|branch| branch.0.is_none());
                if already_has_else {
                    return conditional_fallback(ctx, idx, "malformed_conditional_region");
                }
                branches.push((None, child, Vec::new()));
                continue;
            }
            NodeKind::PreprocessorElif => {
                // `#elif` after `#else` is not a conditional the parser should
                // have produced; the region extent is then unknown.
                match cfg_condition(ctx, child) {
                    Some(cond) if branches.last().is_some_and(|branch| branch.0.is_some()) => {
                        branches.push((Some(cond), child, Vec::new()));
                    }
                    _ => return conditional_fallback(ctx, idx, "unsupported_conditional"),
                }
                continue;
            }
            _ => {}
        }
        let items = lower_items(ctx, child);
        if let Some((_, _, last)) = branches.last_mut() {
            last.extend(items);
        }
    }

    if branches.iter().all(|(_, _, items)| items.is_empty()) {
        // The parser emitted the guarded items as siblings instead of nesting
        // them: the extent of the region is unknown, so the whole directive
        // falls back rather than guessing.
        return conditional_fallback(ctx, idx, "unpaired_conditional_directive");
    }

    let mut out: Vec<Item> = Vec::new();

    for (i, (condition, branch_idx, items)) in branches.iter().enumerate() {
        if items.is_empty() {
            continue;
        }

        // A branch is reachable only when every condition above it is false.
        let positives: Vec<String> = branches[..i]
            .iter()
            .filter_map(|branch| branch.0.clone())
            .collect();
        let negated: Vec<String> = positives
            .iter()
            .map(|cond| format!("not({cond})"))
            .collect();

        let rendered = match condition {
            Some(cond) if positives.is_empty() => cond.clone(),
            Some(cond) => {
                let mut parts = negated;
                parts.push(cond.clone());
                format!("all({})", parts.join(", "))
            }
            // `#else`: none of the conditions above held. With a single
            // condition above, `not(c)` is the shorter spelling of the same
            // thing (`codegen-map.md` §3.9 shows `#[cfg(not(condition))]`).
            None if positives.len() == 1 => format!("not({})", positives[0]),
            None => format!("not(any({}))", positives.join(", ")),
        };

        out.push(Item {
            meta: ctx.meta(*branch_idx),
            item: IrItem::CfgBlock {
                condition: rendered,
                then_items: items.clone(),
                else_items: Vec::new(),
            },
        });
    }

    out
}

/// Conditional a Rust `cfg` cannot express: TODO comment plus
/// `W_PREPROCESSOR_DIRECTIVE_FALLBACK`, followed by the guarded items lowered
/// unguarded — dropping a whole region is a bigger semantic loss than emitting
/// it with a warning the caller sees.
fn conditional_fallback(ctx: &mut TypeCtx<'_>, idx: usize, reason: &str) -> Vec<Item> {
    let comment = Item {
        meta: ctx.meta(idx),
        item: preprocessor::fallback(ctx, idx, reason),
    };
    let mut out = vec![comment];
    for child in ctx.child_indices(idx) {
        match ctx.node_kind(child) {
            NodeKind::PreprocessorElse
            | NodeKind::PreprocessorElif
            | NodeKind::PreprocessorEndif => continue,
            _ => out.extend(lower_items(ctx, child)),
        }
    }
    out
}
