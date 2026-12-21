//! CLI exit codes (ТЗ §10.4, `docs/diagnostics.md` §6).

/// Success.
pub const SUCCESS: i32 = 0;
/// Fatal error: internal failure of the generator or an I/O error.
pub const FATAL: i32 = 1;
/// Argument error: bad flag, unknown flag, missing positional.
pub const ARGS: i32 = 2;
/// AST incompatible: version / language / schema / deserialization.
pub const INCOMPATIBLE: i32 = 3;
/// Unsupported constructs, or any warning with `--fail-on-warning`.
pub const UNSUPPORTED: i32 = 4;
