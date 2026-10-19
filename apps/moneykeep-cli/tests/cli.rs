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

#[test]
fn ledger_conveniences_wrap_registry_commands() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("t.moneykeep");
    let book = book.to_str().unwrap();
    run_ok(&["init", book]);
    run_ok(&[
        "run",
        book,
        "account.create",
        r#"{"name":"Checking","type":"asset","subtype":"bank"}"#,
    ]);
    run_ok(&[
        "run",
        book,
        "txn.create",
        r#"{"date":"2026-07-01","splits":[{"account":"Checking","value":"1000.00"},{"account":"Opening Balances","value":"-1000.00"}]}"#,
    ]);
    let accounts = run_ok(&["accounts", book]);
    assert_eq!(accounts.as_array().unwrap().len(), 2);
    let bal = run_ok(&["balance", book, "Checking"]);
    assert_eq!(bal["display"]["USD"], "1000.00");
    let tb = run_ok(&["trial-balance", book]);
    assert_eq!(tb["balanced"], true);
    run_ok(&["undo", book]);
    let after_undo = run_ok(&["balance", book, "Checking"]);
    assert_eq!(after_undo["raw"], serde_json::json!({}));
    assert_eq!(after_undo["display"]["USD"], "0.00");
    assert!(after_undo.get("shown").is_none());
    run_ok(&["redo", book]);
    let hist = run_ok(&["history", book, "--limit", "1"]);
    assert_eq!(hist[0]["command"], "history.redo");
}

#[test]
fn mcp_subcommand_speaks_json_rpc_over_stdio() {
    use std::io::Write;
    use std::process::Stdio;

    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("t.moneykeep");
    let book = book.to_str().unwrap();
    run_ok(&["init", book]);
    let mut child = bin()
        .args(["mcp", book, "--read-only"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-06-18","clientInfo":{{"name":"cli-test"}}}}}}"#).unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
        )
        .unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list"}}"#).unwrap();
    }
    drop(child.stdin.take());
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let lines: Vec<serde_json::Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    let tools = lines[1]["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "account_list"));
    assert!(!tools.iter().any(|t| t["name"] == "txn_create"));
}

#[test]
fn mcp_subcommand_modern_request_and_eof_closure() {
    use std::io::Write;
    use std::process::Stdio;

    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("t.moneykeep");
    let book = book.to_str().unwrap();
    run_ok(&["init", book]);
    let mut child = bin()
        .args(["mcp", book])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        let meta = r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}"#;
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{{{meta}}}}}"#
        )
        .unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":2,"method":"subscriptions/listen","params":{{"notifications":{{"toolsListChanged":true}},{meta}}}}}"#).unwrap();
    }
    drop(child.stdin.take());
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let lines: Vec<serde_json::Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["result"]["resultType"], "complete");
    assert_eq!(
        lines[1]["method"],
        "notifications/subscriptions/acknowledged"
    );
    assert_eq!(lines[2]["id"], 2);
    assert_eq!(lines[2]["result"]["resultType"], "complete");
}

#[test]
fn second_writer_gets_a_clear_busy_error() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("t.moneykeep");
    let book_s = book.to_str().unwrap();
    run_ok(&["init", book_s]);
    // Hold a write lock from another connection, as a running MCP server mid-write would.
    let mut holder = mc_store::Store::open(&book).unwrap();
    let out = std::thread::scope(|scope| {
        let (tx, rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        scope.spawn(move || {
            holder
                .write(|_| -> mc_store::StoreResult<()> {
                    tx.send(()).unwrap();
                    done_rx.recv().unwrap();
                    Ok(())
                })
                .unwrap();
        });
        rx.recv().unwrap();
        let out = bin()
            .args(["run", book_s, "module.enable", r#"{"module":"estimates"}"#])
            .output()
            .unwrap();
        done_tx.send(()).unwrap();
        out
    });
    assert!(!out.status.success());
    let err: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(err["error"]["code"], "busy", "{err}");
}
