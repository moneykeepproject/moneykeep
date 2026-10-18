//! mcp-server.md acceptance tests (AT-n), driven through `Server::handle_line`.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use mc_core::CommodityCode;
use mc_mcp::Server;
use mc_store::Store;
use serde_json::{Value, json};

struct Session {
    server: Server,
    next: i64,
}

impl Session {
    fn new(read_only: bool) -> Self {
        let store = Store::in_memory("T", &CommodityCode::new("USD").unwrap()).unwrap();
        let mut s = Self {
            server: Server::new(store, read_only),
            next: 1,
        };
        let init = s.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "claude-test", "version": "1"}
            }),
        );
        assert_eq!(init[0]["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(
            init[0]["result"]["capabilities"]["tools"]["listChanged"],
            true
        );
        assert!(s.notify("notifications/initialized").is_empty());
        s
    }

    fn request(&mut self, method: &str, params: Value) -> Vec<Value> {
        let id = self.next;
        self.next += 1;
        let line =
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
        let out = self.server.handle_line(&line);
        assert_eq!(out[0]["id"], json!(id));
        out
    }

    fn notify(&mut self, method: &str) -> Vec<Value> {
        self.server
            .handle_line(&json!({"jsonrpc": "2.0", "method": method}).to_string())
    }

    fn tools(&mut self) -> Vec<Value> {
        self.request("tools/list", json!({}))[0]["result"]["tools"]
            .as_array()
            .unwrap()
            .clone()
    }

    fn names(&mut self) -> Vec<String> {
        self.tools()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    }

    fn call(&mut self, tool: &str, args: Value) -> (Value, Vec<Value>) {
        let mut out = self.request("tools/call", json!({"name": tool, "arguments": args}));
        let result = out.remove(0)["result"].clone();
        (result, out)
    }

    fn ok(&mut self, tool: &str, args: Value) -> Value {
        let (r, _) = self.call(tool, args.clone());
        assert_eq!(r["isError"], false, "{tool} {args}: {r}");
        serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap()
    }
}

fn error_body(result: &Value) -> Value {
    assert_eq!(result["isError"], true, "{result}");
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn at1_core_tools_then_list_changed_on_module_toggle() {
    let mut s = Session::new(false);
    let names = s.names();
    assert!(names.contains(&"txn_create".to_owned()));
    assert!(names.contains(&"module_enable".to_owned()));
    assert!(names.iter().all(|n| {
        n.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    }));
    // All Phase 1 commands are core; each has a description.
    assert!(
        s.tools()
            .iter()
            .all(|t| t["description"].as_str().is_some_and(|d| !d.is_empty()))
    );
    let (r, extra) = s.call("module_enable", json!({"module": "estimates"}));
    assert_eq!(r["isError"], false);
    assert_eq!(
        extra.len(),
        1,
        "a tools-changed notification follows the result"
    );
    assert_eq!(extra[0]["method"], "notifications/tools/list_changed");
    assert!(extra[0].get("id").is_none());
    // A call that changes nothing about the tool list sends no notification.
    let (_, extra) = s.call("account_list", json!({}));
    assert!(extra.is_empty());
}

#[test]
fn read_only_toggle_reported_too() {
    // Disabling sends the notification as well.
    let mut s = Session::new(false);
    s.call("module_enable", json!({"module": "estimates"}));
    let (_, extra) = s.call("module_disable", json!({"module": "estimates"}));
    assert_eq!(extra[0]["method"], "notifications/tools/list_changed");
}

#[test]
fn at2_unbalanced_txn_is_error_and_book_unchanged() {
    let mut s = Session::new(false);
    s.ok(
        "account_create",
        json!({"name": "Checking", "type": "asset"}),
    );
    let before = s.ok("history_list", json!({}));
    let (r, _) = s.call(
        "txn_create",
        json!({"date": "2026-07-01", "splits": [
        {"account": "Checking", "value": "100.00"},
        {"account": "Opening Balances", "value": "-99.99"}]}),
    );
    let body = error_body(&r);
    let code = body["error"]["code"].as_str().unwrap();
    assert!(code == "invalid_args" || code == "rejected", "{code}");
    assert!(body["error"]["message"].as_str().unwrap().contains("0.01"));
    assert_eq!(s.ok("txn_list", json!({})), json!([]));
    assert_eq!(s.ok("history_list", json!({})), before);
}

#[test]
fn at3_read_only_hides_and_refuses_mutating_tools() {
    let mut s = Session::new(true);
    let names = s.names();
    for n in [
        "txn_create",
        "account_create",
        "module_enable",
        "history_undo",
        "book_set_closing_date",
    ] {
        assert!(!names.contains(&n.to_owned()), "{n}");
    }
    assert!(names.contains(&"account_list".to_owned()));
    assert!(names.contains(&"report_trial_balance".to_owned()));
    let (r, _) = s.call("account_create", json!({"name": "X", "type": "asset"}));
    let body = error_body(&r);
    assert_eq!(body["error"]["code"], "unknown_command");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("read-only")
    );
    assert_eq!(s.ok("account_list", json!({})).as_array().unwrap().len(), 1);
}

#[test]
fn at4_every_input_schema_is_valid_json_schema() {
    let mut s = Session::new(false);
    let tools = s.tools();
    assert!(tools.len() >= 30);
    for t in tools {
        let schema = &t["inputSchema"];
        assert_eq!(schema["type"], "object", "{}", t["name"]);
        assert!(
            jsonschema::meta::is_valid(schema),
            "{}: {schema}",
            t["name"]
        );
    }
}

#[test]
fn at5_audit_actor_is_client_name() {
    let mut s = Session::new(false);
    assert_eq!(s.server.actor(), "mcp:claude-test");
    s.ok(
        "account_create",
        json!({"name": "Checking", "type": "asset"}),
    );
    let log = s.ok("history_list", json!({"limit": 1}));
    assert_eq!(log[0]["actor"], "mcp:claude-test");
    assert_eq!(log[0]["command"], "account.create");
}

#[test]
fn actor_defaults_to_unknown() {
    let store = Store::in_memory("T", &CommodityCode::new("USD").unwrap()).unwrap();
    let mut server = Server::new(store, false);
    server.handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#);
    assert_eq!(server.actor(), "mcp:unknown");
}

#[test]
fn protocol_errors() {
    let mut s = Session::new(false);
    let out = s.server.handle_line("{not json");
    assert_eq!(out[0]["error"]["code"], -32700);
    let out = s.request("no/such", json!({}));
    assert_eq!(out[0]["error"]["code"], -32601);
    let out = s.request("tools/call", json!({}));
    assert_eq!(out[0]["error"]["code"], -32602);
    let out = s.request("ping", json!({}));
    assert_eq!(out[0]["result"], json!({}));
    let (r, _) = s.call("no_such_tool", json!({}));
    assert_eq!(error_body(&r)["error"]["code"], "unknown_command");
}

#[test]
fn serve_over_streams() {
    let store = Store::in_memory("T", &CommodityCode::new("USD").unwrap()).unwrap();
    let mut server = Server::new(store, false);
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"x"}}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"book_info","arguments":{}}}"#,
        "\n",
    );
    let mut out = Vec::new();
    server.serve(input.as_bytes(), &mut out).unwrap();
    let lines: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1]["result"]["structuredContent"]["name"], "T");
}
