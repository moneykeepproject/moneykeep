# Spec: MCP server

- **Area / module:** front end (`core`)
- **Spec writer:** Claude session 2026-10-18 (spec-writer role; no target or prior-art source read)
- **Date:** 2026-10-18
- **Status:** draft

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Standard | Model Context Protocol specification — https://modelcontextprotocol.io/specification | Use the latest published revision at implementation time; stdio transport, `initialize`, `tools/list`, `tools/call`, tool result `isError` |
| 2 | Spec | JSON Schema — https://json-schema.org/ | Tool input schemas |
| 3 | Design | MoneyKeep plan ("one command registry"), Phase 0 `mc-commands` | |

## Purpose

AI agents and scripts drive MoneyKeep through the same commands as the GUI and CLI.

## Behaviour

- `moneykeep mcp <book>` runs an MCP server over stdio for one book file.
- `--read-only` exposes only non-mutating commands.
- **Tools** are exactly the registry commands available in that book (disabled
  modules' commands are absent). Tool name = command name with `.` replaced by `_`
  (e.g. `txn_create`), since MCP tool names are restricted to letters, digits, `_` and
  `-`.
- Every command therefore needs a machine-readable **JSON Schema** for its arguments
  (`CommandSpec.args` becomes a schema; the human summary stays as the description).
  Schemas are generated from the argument types where possible so they cannot drift.
- Tool results are the command's JSON result as text content. Command errors are
  returned as a tool result with `isError: true` and a body
  `{"error":{"code":"…","message":"…"}}`, using the same codes as the CLI.
- When a module is enabled or disabled through the server, the server sends the MCP
  tools-changed notification so clients refresh the tool list.
- The audit actor is `mcp:<client name>` from the client's `initialize` info, or
  `mcp:unknown`.
- Only one writer at a time: the server holds the book open; SQLite locking rejects a
  second concurrent writer with a clear error.

## Ledger effect

As the invoked command.

## Acceptance tests

1. `tools/list` on a fresh book lists core commands only; after
   `module_enable {"module":"estimates"}` a tools-changed notification is sent.
2. `tools/call txn_create` with an unbalanced transaction returns `isError: true`, code
   `invalid_args` or `rejected`, and the book is unchanged.
3. `--read-only` omits every mutating tool, and calling one by name returns an error.
4. Every tool's `inputSchema` validates as JSON Schema, and the registry test asserts
   every command has one.
5. The audit log shows actor `mcp:<client>` for changes made through the server.

## Clean-room check

- [x] No code, pseudo-code from source, or internal identifiers from any target or prior-art project
- [x] No copied UI wording, layouts or screenshots
- [x] Every claim traceable to a source above
