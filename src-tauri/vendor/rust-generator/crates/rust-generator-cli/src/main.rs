//! CLI entry point for `rust-generator` (ТЗ §10).
//!
//! Subcommands: `generate`, `validate`, `describe`.
//! Exit codes: `0` success, `1` fatal/I-O, `2` arguments, `3` AST incompatible,
//! `4` unsupported constructs or a warning with `--fail-on-warning` (ТЗ §10.4).

use clap::Parser;

mod codegen_map;
mod commands;
mod config;
mod exit;
mod report;

#[derive(Parser)]
#[command(
    name = "rust-generator-cli",
    version,
    about = "Generate Rust source code from a c-parser AST JSON"
)]
struct Cli {
    #[command(subcommand)]
    command: commands::Command,
}

fn main() {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => {
            // Help and version are a successful invocation; anything else is a
            // bad call (ТЗ §10.4, code `2`).
            let code = match err.kind() {
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion => {
                    exit::SUCCESS
                }
                _ => exit::ARGS,
            };
            eprintln!("{err}");
            std::process::exit(code);
        }
    };

    std::process::exit(commands::run(&cli.command));
}
