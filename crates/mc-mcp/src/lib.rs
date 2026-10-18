//! MoneyKeep MCP server (spec: mcp-server.md).
//!
//! Speaks the Model Context Protocol over stdio: newline-delimited JSON-RPC 2.0
//! messages. Tools are exactly the registry commands available in the book (disabled
//! modules' commands are absent), named with `.` replaced by `_`. Every call goes
//! through [`Registry::invoke`], so validation and audit logging are the same as in
//! every other front end.

use std::collections::BTreeSet;
use std::io::{BufRead, Write};

use mc_commands::{Actor, CommandError, CommandSpec, Registry, modules};
use mc_store::Store;
use serde_json::{Value, json};

/// Protocol revisions this server can speak, newest first.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const INTERNAL_ERROR: i64 = -32603;

/// MCP tool name for a command: `txn.create` → `txn_create`.
pub fn tool_name(command: &str) -> String {
    command.replace('.', "_")
}

/// One MCP server session over one open book.
#[derive(Debug)]
pub struct Server {
    registry: Registry,
    store: Store,
    read_only: bool,
    actor: Actor,
}

impl Server {
    pub fn new(store: Store, read_only: bool) -> Self {
        Self {
            registry: Registry::with_builtins(),
            store,
            read_only,
            actor: Actor("mcp:unknown".into()),
        }
    }

    /// The audit actor for changes made through this session.
    pub fn actor(&self) -> &str {
        &self.actor.0
    }

    /// Serve until the input closes. Each input line is one JSON-RPC message; each
    /// output line is one response or notification.
    pub fn serve(&mut self, input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
        for line in input.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            for msg in self.handle_line(&line) {
                writeln!(output, "{msg}")?;
                output.flush()?;
            }
        }
        Ok(())
    }

    /// Handle one input line; returns the messages to send, in order.
    pub fn handle_line(&mut self, line: &str) -> Vec<Value> {
        match serde_json::from_str::<Value>(line) {
            Err(e) => vec![error_response(Value::Null, PARSE_ERROR, &e.to_string())],
            // Batches (older revisions) are answered element by element.
            Ok(Value::Array(items)) => {
                let mut out = Vec::new();
                for item in items {
                    out.extend(self.handle_message(item));
                }
                out
            }
            Ok(msg) => self.handle_message(msg),
        }
    }

    fn handle_message(&mut self, msg: Value) -> Vec<Value> {
        let method = msg.get("method").and_then(Value::as_str).map(str::to_owned);
        let id = msg.get("id").cloned();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let Some(method) = method else {
            // A response from the client (we send no requests) or garbage.
            return match id {
                Some(id) if msg.get("result").is_none() && msg.get("error").is_none() => {
                    vec![error_response(id, INVALID_REQUEST, "missing method")]
                }
                _ => Vec::new(),
            };
        };
        let Some(id) = id else {
            // Notifications (initialized, cancelled, …) need no answer.
            return Vec::new();
        };
        let mut extra = Vec::new();
        let result = match method.as_str() {
            "initialize" => Ok(self.initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => self.list_tools().map(|tools| json!({ "tools": tools })),
            "tools/call" => self.call_tool(&params, &mut extra),
            _ => Err((METHOD_NOT_FOUND, format!("method {method:?} not found"))),
        };
        let mut out = vec![match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err((code, message)) => error_response(id, code, &message),
        }];
        out.extend(extra);
        out
    }

    fn initialize(&mut self, params: &Value) -> Value {
        let name = params
            .pointer("/clientInfo/name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .unwrap_or("unknown");
        self.actor = Actor(format!("mcp:{name}"));
        let requested = params.get("protocolVersion").and_then(Value::as_str);
        let version = requested
            .filter(|v| PROTOCOL_VERSIONS.contains(v))
            .or_else(|| PROTOCOL_VERSIONS.first().copied())
            .unwrap_or_default();
        let book = self.store.info().map(|i| i.name).unwrap_or_default();
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": { "listChanged": true } },
            "serverInfo": { "name": "moneykeep", "version": env!("CARGO_PKG_VERSION") },
            "instructions": format!(
                "MoneyKeep book {book:?}. Amounts are decimal strings; debits are positive, \
                 credits negative. Errors come back as isError results with \
                 {{\"error\":{{\"code\",\"message\"}}}}.{}",
                if self.read_only { " This server is read-only." } else { "" }
            ),
        })
    }

    /// Commands exposed as tools right now.
    fn exposed(&self) -> Result<Vec<&CommandSpec>, (i64, String)> {
        let specs = self
            .registry
            .available_specs(&self.store)
            .map_err(|e| (INTERNAL_ERROR, e.to_string()))?;
        Ok(specs
            .into_iter()
            .filter(|s| !self.read_only || !s.mutates)
            .collect())
    }

    /// What clients see of the tool list: tool names plus enabled modules. A change in
    /// either (a module toggled, directly or by undo/redo) triggers the tools-changed
    /// notification.
    fn tool_state(&self) -> Result<BTreeSet<String>, (i64, String)> {
        let mut state: BTreeSet<String> =
            self.exposed()?.iter().map(|s| tool_name(s.name)).collect();
        for m in modules::CATALOG {
            let on = self
                .store
                .get_setting(m.name, "enabled")
                .map_err(|e| (INTERNAL_ERROR, e.to_string()))?;
            if on == Some(Value::Bool(true)) {
                state.insert(format!("module:{}", m.name));
            }
        }
        Ok(state)
    }

    fn list_tools(&self) -> Result<Vec<Value>, (i64, String)> {
        Ok(self
            .exposed()?
            .into_iter()
            .map(|s| {
                json!({
                    "name": tool_name(s.name),
                    "title": s.name,
                    "description": s.summary,
                    "inputSchema": s.args_schema(),
                    "annotations": { "readOnlyHint": !s.mutates },
                })
            })
            .collect())
    }

    fn call_tool(
        &mut self,
        params: &Value,
        extra: &mut Vec<Value>,
    ) -> Result<Value, (i64, String)> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or((INVALID_PARAMS, "tools/call needs a tool name".to_owned()))?;
        let args = params.get("arguments").cloned().unwrap_or(json!({}));
        let exposed = self.exposed()?;
        let Some(spec) = exposed.iter().find(|s| tool_name(s.name) == name) else {
            let blocked_by_read_only = self.read_only
                && self
                    .registry
                    .specs()
                    .iter()
                    .any(|s| s.mutates && tool_name(s.name) == name);
            let message = if blocked_by_read_only {
                format!("tool {name:?} changes the book and this server is read-only")
            } else {
                format!("tool {name:?} is not available in this book")
            };
            return Ok(tool_error("unknown_command", &message));
        };
        let command = spec.name;
        let mutates = spec.mutates;
        let before = if mutates {
            Some(self.tool_state()?)
        } else {
            None
        };
        let outcome = self
            .registry
            .invoke(&mut self.store, &self.actor, command, args);
        if let Some(before) = before {
            if self.tool_state()? != before {
                extra.push(json!({
                    "jsonrpc": "2.0",
                    "method": "notifications/tools/list_changed",
                }));
            }
        }
        Ok(match outcome {
            Ok(value) => json!({
                "content": [{ "type": "text", "text": value.to_string() }],
                "structuredContent": structured(&value),
                "isError": false,
            }),
            Err(e) => command_error(&e),
        })
    }
}

/// MCP structured content must be an object; wrap other values.
fn structured(v: &Value) -> Value {
    if v.is_object() {
        v.clone()
    } else {
        json!({ "result": v })
    }
}

fn command_error(e: &CommandError) -> Value {
    tool_error(e.code(), &e.to_string())
}

fn tool_error(code: &str, message: &str) -> Value {
    let body = json!({ "error": { "code": code, "message": message } });
    json!({
        "content": [{ "type": "text", "text": body.to_string() }],
        "structuredContent": body,
        "isError": true,
    })
}

fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}
