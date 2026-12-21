//! `rust-generator-cli validate <ast.json> [OPTIONS]` (ТЗ §10.2).

use clap::Args;
use std::io::Read;
use std::path::PathBuf;

use rust_generator::error::AstInfo;

use crate::{config, exit, report};

#[derive(Args)]
pub struct ValidateArgs {
    /// AST JSON file; `-` reads from stdin.
    pub ast: String,

    /// Machine-readable JSON summary.
    #[arg(long)]
    pub json: bool,

    /// TOML configuration file.
    #[arg(long, value_name = "FILE")]
    pub config: Option<PathBuf>,

    #[arg(long, value_parser = ["error", "warn", "info", "debug", "trace"])]
    pub log_level: Option<String>,
}

pub fn run(args: &ValidateArgs) -> i32 {
    let overrides = config::Overrides {
        config_path: args.config.clone(),
        log_level: args.log_level.as_deref().and_then(config::LogLevel::parse),
        ..Default::default()
    };
    let resolved = match config::resolve(&overrides) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return exit::FATAL;
        }
    };
    report::print(&resolved.warnings, resolved.log_level);

    let json = match read_input(&args.ast) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("error: {e}");
            return exit::FATAL;
        }
    };

    let info = match rust_generator::validate_ast_json(&json) {
        Ok(info) => info,
        Err(e) => {
            eprintln!("error: {e}");
            return exit::INCOMPATIBLE;
        }
    };

    if args.json {
        match serde_json::to_string_pretty(&info) {
            Ok(text) => println!("{text}"),
            Err(e) => {
                eprintln!("error: {e}");
                return exit::FATAL;
            }
        }
    } else {
        print_summary(&info);
    }

    // §10.2: `version` and `language ∈ supported_sources()` are part of the
    // validation contract, so an incompatible AST exits 3 even when the JSON
    // itself is structurally valid.
    if info.supported {
        exit::SUCCESS
    } else {
        exit::INCOMPATIBLE
    }
}

fn print_summary(info: &AstInfo) {
    println!("version: {}", info.version);
    println!("language: {}", info.language);
    println!("source_length: {}", info.source_length);
    println!("root: {}", info.root);
    println!("nodes: {}", info.node_count);
    println!("errors: {}", info.error_count);
    println!("supported: {}", info.supported);
    println!("kind_counts:");
    for (kind, count) in &info.kind_counts {
        println!("  {kind}: {count}");
    }
    if info.unknown_kinds.is_empty() {
        println!("unknown_kinds: none");
    } else {
        println!("unknown_kinds:");
        for kind in &info.unknown_kinds {
            println!("  {kind}");
        }
    }
}

fn read_input(path: &str) -> Result<String, String> {
    if path == "-" {
        let mut buffer = String::new();
        std::io::stdin()
            .read_to_string(&mut buffer)
            .map_err(|e| format!("cannot read stdin: {e}"))?;
        return Ok(buffer);
    }
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))
}
