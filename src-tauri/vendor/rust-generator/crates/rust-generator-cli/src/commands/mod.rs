//! CLI subcommands (ТЗ §10).

pub mod describe;
pub mod generate;
pub mod validate;

use clap::Subcommand;

use crate::exit;

#[derive(Subcommand)]
pub enum Command {
    /// Generate Rust source from an AST JSON file.
    Generate(generate::GenerateArgs),
    /// Validate an AST JSON file against `ast-schema.json` v1.x.
    Validate(validate::ValidateArgs),
    /// Print generator capabilities (target language, sources, kinds, limits).
    Describe(describe::DescribeArgs),
}

pub fn run(command: &Command) -> i32 {
    match command {
        Command::Generate(args) => generate::run(args),
        Command::Validate(args) => validate::run(args),
        Command::Describe(args) => describe::run(args),
    }
}

/// Map a fatal `GenerateError` to an exit code (`docs/diagnostics.md` §6).
pub fn exit_for_error(error: &rust_generator::error::GenerateError) -> i32 {
    use rust_generator::error::GenerateError;
    match error {
        GenerateError::Internal(_) => exit::FATAL,
        _ => exit::INCOMPATIBLE,
    }
}
