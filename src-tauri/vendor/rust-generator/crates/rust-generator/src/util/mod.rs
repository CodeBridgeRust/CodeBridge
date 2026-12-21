//! Small cross-cutting helpers shared by the lowering branches.
//!
//! `escape` is the single source of truth for turning an arbitrary source
//! string (a `PreprocessorDirective.argument`) into a valid Rust string-literal
//! body, plus the `is_safe_include_arg` predicate that decides whether an
//! include argument may be substituted into `include!(…)` directly or must fall
//! back to a TODO comment.

pub mod escape;
