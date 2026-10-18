//! `cargo xtask <task>`
//!
//! - `ci`        fmt check, clippy (warnings denied), tests, layering, licence policy
//! - `layering`  layering check only

#![allow(clippy::print_stdout)]

mod layering;

use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let task = std::env::args().nth(1).unwrap_or_default();
    let result = match task.as_str() {
        "ci" => ci(),
        "layering" => step("layering", layering::check),
        _ => {
            eprintln!("usage: cargo xtask <ci|layering>");
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("\nxtask failed: {e}");
            ExitCode::FAILURE
        }
    }
}

fn ci() -> Result<(), String> {
    cargo("fmt", &["fmt", "--all", "--", "--check"])?;
    cargo(
        "clippy",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    cargo("test", &["test", "--workspace"])?;
    step("layering", layering::check)?;
    licence_policy()?;
    println!("\nxtask ci: all checks passed");
    Ok(())
}

fn licence_policy() -> Result<(), String> {
    let installed = Command::new(env!("CARGO"))
        .args(["deny", "--version"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if installed {
        cargo(
            "licence policy",
            &["deny", "check", "licenses", "bans", "sources"],
        )
    } else if std::env::var_os("CI").is_some() {
        Err("cargo-deny is required in CI: cargo install cargo-deny --locked".into())
    } else {
        println!(
            "==> licence policy: SKIPPED (cargo-deny not installed; \
             run `cargo install cargo-deny --locked`)"
        );
        Ok(())
    }
}

fn cargo(label: &str, args: &[&str]) -> Result<(), String> {
    println!("==> {label}");
    let status = Command::new(env!("CARGO"))
        .args(args)
        .status()
        .map_err(|e| format!("{label}: failed to start cargo: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{label} failed"))
    }
}

fn step(label: &str, f: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    println!("==> {label}");
    f().map_err(|e| format!("{label}:\n{e}"))
}
