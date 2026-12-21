//! Mapping module: source-language lowering and intermediate representation.
//!
//! The mapping crate is the bridge between the parsed AST (produced by
//! `input::parse_and_validate`) and the emitter (not yet implemented).
//!
//! ## Structure
//!
//! - `ir` — intermediate representation types.
//! - `sources` — per-language `SourceLowering` implementations and the
//!   `select_lowering` registry.
//! - `adapters` — cross-language adaptation logic (future).

pub mod ir;
pub mod sources;
