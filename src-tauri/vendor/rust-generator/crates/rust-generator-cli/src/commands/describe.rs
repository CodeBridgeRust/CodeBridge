//! `rust-generator-cli describe [OPTIONS]` (ТЗ §10.3).

use clap::Args;
use std::path::PathBuf;

use crate::{codegen_map, config, exit, report};

#[derive(Args)]
pub struct DescribeArgs {
    /// Machine-readable JSON (`max_ast_version` is always present, `null` when
    /// the range is open-ended).
    #[arg(long)]
    pub json: bool,

    /// TOML configuration file.
    #[arg(long, value_name = "FILE")]
    pub config: Option<PathBuf>,

    #[arg(long, value_parser = ["error", "warn", "info", "debug", "trace"])]
    pub log_level: Option<String>,
}

pub fn run(args: &DescribeArgs) -> i32 {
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

    let mut info = rust_generator::describe(&resolved.config);
    info.supported_kinds = codegen_map::supported_kinds();

    if args.json {
        match serde_json::to_string_pretty(&info) {
            Ok(text) => println!("{text}"),
            Err(e) => {
                eprintln!("error: {e}");
                return exit::FATAL;
            }
        }
        return exit::SUCCESS;
    }

    println!("generator: {}", info.generator);
    println!("version: {}", info.version);
    println!("target_language: {}", info.target_language);
    println!("supported_sources:");
    for source in &info.supported_sources {
        println!(
            "  {}: min_ast_version={}, max_ast_version={}",
            source.language,
            source.min_ast_version,
            match &source.max_ast_version {
                Some(max) => max.as_ref(),
                None => "null",
            }
        );
    }
    println!("supported_kinds:");
    for kind in &info.supported_kinds {
        println!("  {kind}");
    }
    println!("limitations:");
    for limitation in &info.limitations {
        println!("  {limitation}");
    }

    exit::SUCCESS
}
