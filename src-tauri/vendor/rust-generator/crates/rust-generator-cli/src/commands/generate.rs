//! `rust-generator-cli generate <ast.json> [OPTIONS]` (ТЗ §10.1).
//!
//! `--include-comments` is deliberately absent from the MVP CLI (ТЗ §0.5).

use clap::Args;
use std::io::Read;
use std::path::PathBuf;

use rust_generator::config::*;
use rust_generator::diagnostics::{
    E_AST_ERRORS_FAILED, E_AST_VERSION_MISMATCH, E_DESERIALIZATION, E_SCHEMA_VALIDATION,
    E_UNKNOWN_NODE_KIND, E_UNSUPPORTED_LANGUAGE, W_UNKNOWN_NODE_KIND, W_UNSUPPORTED_CONSTRUCT,
};
use rust_generator::error::{Diagnostic, Severity};
use rust_generator::{create_generator, GenerateInput};

use crate::commands::exit_for_error;
use crate::{config, exit, report};

#[derive(Args)]
pub struct GenerateArgs {
    /// AST JSON file; `-` reads from stdin.
    pub ast: String,

    /// Write the generated Rust to `FILE` instead of stdout.
    #[arg(short = 'o', long, value_name = "FILE")]
    pub output: Option<PathBuf>,

    /// Write the diagnostics as a JSON array to `FILE`.
    #[arg(long, value_name = "FILE")]
    pub diagnostics_output: Option<PathBuf>,

    /// Rust edition (overrides the config layers).
    #[arg(long, value_parser = ["2021", "2024"])]
    pub edition: Option<String>,

    /// Target platform profile (overrides the config layers).
    #[arg(long, value_parser = ["posix64", "windows64", "custom"])]
    pub target_profile: Option<String>,

    /// Unknown/unsupported `kind` becomes a warning instead of an error.
    #[arg(long)]
    pub allow_unsupported: bool,

    /// Exit `4` when any warning diagnostic is present.
    #[arg(long)]
    pub fail_on_warning: bool,

    /// Duplicate diagnostics as comments in the generated code.
    #[arg(long)]
    pub embed_diagnostics_as_comments: bool,

    #[arg(long, value_parser = ["error", "warn", "info", "debug", "trace"])]
    pub log_level: Option<String>,

    /// TOML configuration file.
    #[arg(long, value_name = "FILE")]
    pub config: Option<PathBuf>,
}

pub fn run(args: &GenerateArgs) -> i32 {
    let overrides = build_overrides(args);
    let resolved = match config::resolve(&overrides) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return exit::FATAL;
        }
    };
    let json = match read_input(&args.ast) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("error: {e}");
            return exit::FATAL;
        }
    };

    let generator = create_generator(resolved.config.clone());
    let result = match generator.generate(GenerateInput {
        ast_json: &json,
        config: resolved.config.clone(),
    }) {
        Ok(result) => result,
        Err(error) => {
            eprintln!("error: {error}");
            return exit_for_error(&error);
        }
    };

    if let Some(path) = &args.output {
        if let Err(e) = std::fs::write(path, &result.code) {
            eprintln!("error: {e}");
            return exit::FATAL;
        }
    } else {
        print!("{}", result.code);
    }

    let all: Vec<Diagnostic> = resolved
        .warnings
        .iter()
        .chain(result.diagnostics.iter())
        .cloned()
        .collect();

    if let Some(path) = &args.diagnostics_output {
        let text = match serde_json::to_string_pretty(&all) {
            Ok(text) => text,
            Err(e) => {
                eprintln!("error: {e}");
                return exit::FATAL;
            }
        };
        if let Err(e) = std::fs::write(path, text) {
            eprintln!("error: {e}");
            return exit::FATAL;
        }
    }

    report::print(&all, resolved.log_level);
    exit_code(&all, resolved.config.diagnostics.fail_on_warning)
}

/// Exit code for a completed run (`docs/diagnostics.md` §5.2, §6).
fn exit_code(diagnostics: &[Diagnostic], fail_on_warning: bool) -> i32 {
    // "Input is structurally unusable or incompatible" — exit 3.
    const INCOMPATIBLE: &[&str] = &[
        E_SCHEMA_VALIDATION,
        E_DESERIALIZATION,
        E_UNKNOWN_NODE_KIND,
        E_UNSUPPORTED_LANGUAGE,
        E_AST_VERSION_MISMATCH,
        E_AST_ERRORS_FAILED,
    ];
    if diagnostics
        .iter()
        .any(|d| INCOMPATIBLE.contains(&d.code.as_str()))
    {
        return exit::INCOMPATIBLE;
    }

    // Unsupported constructs are exit 4 regardless of `--fail-on-warning`.
    if diagnostics
        .iter()
        .any(|d| d.code == W_UNSUPPORTED_CONSTRUCT || d.code == W_UNKNOWN_NODE_KIND)
    {
        return exit::UNSUPPORTED;
    }
    if fail_on_warning && diagnostics.iter().any(|d| d.severity == Severity::Warning) {
        return exit::UNSUPPORTED;
    }
    exit::SUCCESS
}

fn build_overrides(args: &GenerateArgs) -> config::Overrides {
    let mut overrides = config::Overrides {
        config_path: args.config.clone(),
        log_level: args.log_level.as_deref().and_then(config::LogLevel::parse),
        ..Default::default()
    };

    if let Some(edition) = &args.edition {
        overrides.edition = Some(match edition.as_str() {
            "2024" => RustEdition::Edition2024,
            _ => RustEdition::Edition2021,
        });
    }
    if let Some(profile) = &args.target_profile {
        overrides.profile = Some(match profile.as_str() {
            "windows64" => TargetProfile::Windows64,
            "custom" => TargetProfile::Custom(config::custom_default()),
            _ => TargetProfile::Posix64,
        });
    }
    // A flag that was not passed must not overwrite the env/TOML layers.
    if args.allow_unsupported {
        overrides.allow_unsupported = Some(true);
    }
    if args.fail_on_warning {
        overrides.fail_on_warning = Some(true);
    }
    if args.embed_diagnostics_as_comments {
        overrides.embed_diagnostics_as_comments = Some(true);
    }

    overrides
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
