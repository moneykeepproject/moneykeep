//! `moneykeep` — the command-line front end.
//!
//! The CLI owns no behaviour of its own: every action goes through the shared command
//! registry, exactly as the GUI and MCP server do. Convenience subcommands (`accounts`,
//! `balance`, `undo`, …) only build the JSON arguments for one registry command.

// The CLI's job is to print to stdout.
#![allow(clippy::print_stdout)]

use std::path::PathBuf;
use std::process::ExitCode;

use mc_watch as watch;

use clap::{Parser, Subcommand};
use mc_commands::{Actor, FileReader, Registry};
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
    /// Serve a book over the Model Context Protocol on stdin/stdout.
    Mcp {
        /// Book file.
        path: PathBuf,
        /// Expose only commands that do not change the book.
        #[arg(long)]
        read_only: bool,
    },
    /// List accounts (registry command account.list).
    Accounts {
        path: PathBuf,
        /// Include archived accounts.
        #[arg(long)]
        all: bool,
    },
    /// Show an account balance (registry command account.balance).
    Balance {
        path: PathBuf,
        /// Account id, full name or code.
        account: String,
        /// Balance as of this date (YYYY-MM-DD).
        #[arg(long)]
        as_of: Option<String>,
        /// Include sub-accounts.
        #[arg(long)]
        children: bool,
    },
    /// Trial balance (registry command report.trial_balance).
    TrialBalance {
        path: PathBuf,
        #[arg(long)]
        as_of: Option<String>,
    },
    /// Undo your most recent change (registry command history.undo).
    Undo {
        path: PathBuf,
        #[arg(long, default_value = "cli")]
        actor: String,
    },
    /// Redo your most recently undone change (registry command history.redo).
    Redo {
        path: PathBuf,
        #[arg(long, default_value = "cli")]
        actor: String,
    },
    /// Stage a bank file for review (registry command import.stage).
    Import {
        path: PathBuf,
        /// The file to import (.qif, .csv; .ofx/.qfx/.qbo later).
        file: PathBuf,
        /// Target account (id, full name or code).
        #[arg(long)]
        account: Option<String>,
        /// CSV profile name.
        #[arg(long)]
        profile: Option<String>,
        /// QIF dates are day-first.
        #[arg(long)]
        dmy: bool,
        #[arg(long, default_value = "cli")]
        actor: String,
    },
    /// Watch the book's import folder until interrupted (setting import.watch_folder).
    Watch {
        path: PathBuf,
        /// Seconds a file must stay unchanged before it is imported.
        #[arg(long, default_value_t = 2)]
        settle: u64,
        /// Scan once (after waiting for the settle time) and exit.
        #[arg(long)]
        once: bool,
    },
    /// Show recent audit history (registry command history.list).
    History {
        path: PathBuf,
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        // The MCP server writes its own output.
        Ok(Value::Null) => ExitCode::SUCCESS,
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

/// The CLI can read files for commands that take a path.
struct LocalFiles;

impl FileReader for LocalFiles {
    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        std::fs::read(path).map_err(|e| e.to_string())
    }
}

/// Run one registry command against a book file.
fn invoke(path: &std::path::Path, actor: &str, command: &str, args: Value) -> Result<Value, Value> {
    let registry = Registry::with_builtins();
    let mut store = Store::open(path).map_err(|e| error("store_error", e))?;
    registry
        .invoke_with(
            &mut store,
            &Actor(actor.to_owned()),
            command,
            args,
            Some(&LocalFiles),
        )
        .map_err(|e| e.to_json())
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
            invoke(&path, &actor, &command, args)
        }
        Cmd::Mcp { path, read_only } => {
            let store = Store::open(&path).map_err(|e| error("store_error", e))?;
            let mut server = mc_mcp::Server::new(store, read_only);
            let stdin = std::io::stdin();
            server
                .serve(stdin.lock(), std::io::stdout().lock())
                .map_err(|e| error("io_error", e))?;
            Ok(Value::Null)
        }
        Cmd::Accounts { path, all } => invoke(
            &path,
            "cli",
            "account.list",
            json!({ "include_archived": all }),
        ),
        Cmd::Balance {
            path,
            account,
            as_of,
            children,
        } => invoke(
            &path,
            "cli",
            "account.balance",
            json!({ "account": account, "as_of": as_of, "include_children": children }),
        ),
        Cmd::TrialBalance { path, as_of } => invoke(
            &path,
            "cli",
            "report.trial_balance",
            json!({ "as_of": as_of }),
        ),
        Cmd::Undo { path, actor } => invoke(&path, &actor, "history.undo", json!({})),
        Cmd::Redo { path, actor } => invoke(&path, &actor, "history.redo", json!({})),
        Cmd::Import {
            path,
            file,
            account,
            profile,
            dmy,
            actor,
        } => invoke(
            &path,
            &actor,
            "import.stage",
            json!({
                "path": file.display().to_string(),
                "account": account,
                "profile": profile,
                "date_order": if dmy { "dmy" } else { "mdy" },
            }),
        ),
        Cmd::Watch { path, settle, once } => run_watch(&path, settle, once),
        Cmd::History { path, limit } => {
            invoke(&path, "cli", "history.list", json!({ "limit": limit }))
        }
    }
}

fn run_watch(path: &std::path::Path, settle: u64, once: bool) -> Result<Value, Value> {
    let registry = Registry::with_builtins();
    let mut store = Store::open(path).map_err(|e| error("store_error", e))?;
    let mut watcher = watch::Watcher::new(std::time::Duration::from_secs(settle));
    let mut all = Vec::new();
    loop {
        let outcomes = watcher
            .pass(&registry, &mut store)
            .map_err(|e| error("watch_error", e))?;
        for o in outcomes {
            let v = match o {
                watch::Outcome::Staged {
                    file,
                    batch,
                    committed,
                } => {
                    json!({"staged": file.display().to_string(), "batch": batch, "committed": committed})
                }
                watch::Outcome::Failed { file, error } => {
                    json!({"failed": file.display().to_string(), "error": error})
                }
            };
            // Progress goes to stderr; stdout carries the final JSON only.
            eprintln!("{v}");
            all.push(v);
        }
        if once && watcher_idle(&watcher) {
            return Ok(Value::Array(all));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// With `--once`, stop after the first pass that found nothing still settling.
fn watcher_idle(w: &watch::Watcher) -> bool {
    w.pending() == 0
}

fn error(code: &str, e: impl std::fmt::Display) -> Value {
    json!({ "error": { "code": code, "message": e.to_string() } })
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string())
}
