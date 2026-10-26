//! `cargo xtask <task>`
//!
//! - `ci`        fmt check, clippy (warnings denied), tests, layering, wasm build of the
//!   phone client, Pages Function test, licence policy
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
    // The phone client's browser layer, type-checked natively (mobile-capture.md).
    cargo(
        "clippy (capture web layer)",
        &[
            "clippy",
            "-p",
            "moneykeep-capture",
            "--features",
            "web-check",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    cargo("test", &["test", "--workspace"])?;
    step("layering", layering::check)?;
    wasm_build()?;
    pages_function_test()?;
    licence_policy()?;
    println!("\nxtask ci: all checks passed");
    Ok(())
}

const WASM: &str = "wasm32-unknown-unknown";

/// Whether the standard library for `target` is installed in the active toolchain.
fn target_installed(target: &str) -> bool {
    Command::new("rustc")
        .args(["--print", "sysroot"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .is_some_and(|root| {
            std::path::Path::new(&root)
                .join("lib/rustlib")
                .join(target)
                .join("lib")
                .is_dir()
        })
}

/// mobile-capture.md AT17: build the phone client for wasm32, installing the target
/// when it is missing; skipped with a clear message only when it cannot be installed.
fn wasm_build() -> Result<(), String> {
    if !target_installed(WASM) {
        let added = Command::new("rustup")
            .args(["target", "add", WASM])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !added || !target_installed(WASM) {
            println!(
                "==> wasm build: SKIPPED (the {WASM} target is not installed and `rustup target add {WASM}` failed in this environment; the browser layer was type-checked natively with --features web-check)"
            );
            return Ok(());
        }
    }
    cargo(
        "wasm build",
        &["build", "-p", "moneykeep-capture", "--target", WASM],
    )
}

/// mobile-capture.md AT18: the Pages Function's tests, with Node when available.
fn pages_function_test() -> Result<(), String> {
    let has_node = Command::new("node")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !has_node {
        println!(
            "==> pages function test: SKIPPED (Node.js is not installed; apps/moneykeep-capture/web/functions/api/[[path]].js is untested here)"
        );
        return Ok(());
    }
    println!("==> pages function test");
    let status = Command::new("node")
        .args(["--test", "apps/moneykeep-capture/tests-js/proxy.test.mjs"])
        .status()
        .map_err(|e| format!("pages function test: failed to start node: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("pages function test failed".into())
    }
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
