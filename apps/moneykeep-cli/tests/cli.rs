//! End-to-end CLI tests. Test helpers may unwrap (test code only).
#![allow(clippy::unwrap_used)]

use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_moneykeep"))
}

fn run_ok(args: &[&str]) -> serde_json::Value {
    let out = bin().args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn init_enable_and_audit_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("t.moneykeep");
    let book = book.to_str().unwrap();

    let created = run_ok(&["init", book, "--name", "Church", "--currency", "USD"]);
    assert_eq!(created["book"]["name"], "Church");

    run_ok(&["run", book, "module.enable", r#"{"module":"funds"}"#]);
    let modules = run_ok(&["run", book, "module.list"]);
    let funds = modules
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == "funds")
        .unwrap();
    assert_eq!(funds["enabled"], true);

    let audit = run_ok(&["run", book, "audit.list"]);
    assert_eq!(audit[0]["command"], "module.enable");
    assert_eq!(audit[0]["actor"], "cli");
}

#[test]
fn errors_are_json_with_codes_and_nonzero_exit() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("t.moneykeep");
    let book = book.to_str().unwrap();
    run_ok(&["init", book]);

    let out = bin()
        .args(["run", book, "no.such.command"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(err["error"]["code"], "unknown_command");
}

#[test]
fn init_refuses_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("t.moneykeep");
    let book = book.to_str().unwrap();
    run_ok(&["init", book]);
    assert!(
        !bin()
            .args(["init", book])
            .output()
            .unwrap()
            .status
            .success()
    );
}
