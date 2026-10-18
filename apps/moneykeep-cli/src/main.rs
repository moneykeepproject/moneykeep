//! `moneykeep` — the command-line front end.
//!
//! The CLI owns no behaviour of its own: every action goes through the shared command
//! registry, exactly as the GUI and MCP server will.

// The CLI's job is to print to stdout.
#![allow(clippy::print_stdout)]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use mc_commands::{Actor, Registry};
use mc_core::CommodityCode;
use mc_store::Store;
use serde_json::{Value, json};

#[derive(Parser)]
#[command(
    name = "moneykeep",
    version,
    about = "MoneyKeep personal and business accounting"
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create a new book file.
    Init {
        /// Path of the new book file (e.g. household.moneykeep).
        path: PathBuf,
        /// Book name.
        #[arg(long, default_value = "My Books")]
        name: String,
        /// Base currency (ISO 4217).
        #[arg(long, default_value = "USD")]
        currency: String,
    },
    /// List commands. With a book path, only commands enabled in that book.
    Commands {
        /// Optional book file.
        path: Option<PathBuf>,
    },
    /// Run a registry command against a book.
    Run {
        /// Book file.
        path: PathBuf,
        /// Command name, e.g. module.enable.
        command: String,
        /// JSON arguments, e.g. '{"module":"estimates"}'.
        #[arg(default_value = "{}")]
        args: String,
        /// Actor name recorded in the audit log.
        #[arg(long, default_value = "cli")]
        actor: String,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(value) => {
            println!("{}", pretty(&value));
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{}", pretty(&err));
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<Value, Value> {
    let registry = Registry::with_builtins();
    match cli.command {
        Cmd::Init {
            path,
            name,
            currency,
        } => {
            let currency = CommodityCode::new(&currency).map_err(|e| error("invalid_args", e))?;
            let store =
                Store::create(&path, &name, &currency).map_err(|e| error("store_error", e))?;
            let info = store.info().map_err(|e| error("store_error", e))?;
            Ok(json!({ "created": path.display().to_string(), "book": info }))
        }
        Cmd::Commands { path } => {
            let specs = match path {
                Some(p) => {
                    let store = Store::open(&p).map_err(|e| error("store_error", e))?;
                    registry
                        .available_specs(&store)
                        .map_err(|e| error(e.code(), e))?
                        .into_iter()
                        .cloned()
                        .collect::<Vec<_>>()
                }
                None => registry.specs().into_iter().cloned().collect(),
            };
            serde_json::to_value(specs).map_err(|e| error("internal", e))
        }
        Cmd::Run {
            path,
            command,
            args,
            actor,
        } => {
            let args: Value = serde_json::from_str(&args).map_err(|e| error("invalid_args", e))?;
            let mut store = Store::open(&path).map_err(|e| error("store_error", e))?;
            registry
                .invoke(&mut store, &Actor(actor), &command, args)
                .map_err(|e| error(e.code(), e))
        }
    }
}

fn error(code: &str, e: impl std::fmt::Display) -> Value {
    json!({ "error": { "code": code, "message": e.to_string() } })
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string())
}
