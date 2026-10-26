//! `moneykeep-server`: the phone capture server's command line
//! (mobile-capture.md "Commands").

#![allow(clippy::print_stdout)]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use moneykeep_server::{Clock, KeyHome, Options};

#[derive(Debug, Parser)]
#[command(
    name = "moneykeep-server",
    version,
    about = "MoneyKeep phone capture server (an inbox for your phone's expenses)"
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Create the data folder, server.toml, the inbox and the desktop token.
    Init {
        #[arg(long)]
        data: PathBuf,
    },
    /// Run the server in the foreground (for systemd or a Windows service wrapper).
    Run {
        #[arg(long)]
        data: PathBuf,
        /// Allow listening on a non-loopback address.
        #[arg(long)]
        allow_lan: bool,
        /// Override `listen` from server.toml.
        #[arg(long)]
        listen: Option<String>,
    },
    /// Replace the desktop token (the old one stops working).
    RotateDesktopToken {
        #[arg(long)]
        data: PathBuf,
    },
    /// Show the data folder's state.
    Status {
        #[arg(long)]
        data: PathBuf,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let now = Clock::default().now();
    let result = match cli.command {
        Cmd::Init { data } => moneykeep_server::init(&data, KeyHome::Auto, now).map(|token| {
            println!("Created {}.", data.display());
            println!(
                "Edit {} (access_team_domain, access_aud), then run: moneykeep-server run --data {}",
                data.join("server.toml").display(),
                data.display()
            );
            println!();
            println!("Desktop token (shown once; enter it in MoneyKeep > Settings > Phone capture):");
            println!("{}", token.as_str());
        }),
        Cmd::Run {
            data,
            allow_lan,
            listen,
        } => Options::for_dir(&data, allow_lan).and_then(|mut o| {
            if let Some(l) = listen {
                o.config.listen = l;
            }
            moneykeep_server::start(o).map(moneykeep_server::Running::wait)
        }),
        Cmd::RotateDesktopToken { data } => {
            moneykeep_server::rotate_desktop_token(&data, KeyHome::Auto, now).map(|token| {
                println!("New desktop token (shown once; the old one no longer works):");
                println!("{}", token.as_str());
            })
        }
        Cmd::Status { data } => {
            moneykeep_server::status(&data, KeyHome::Auto).map(|s| println!("{s}"))
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("moneykeep-server: {e}");
            ExitCode::FAILURE
        }
    }
}
