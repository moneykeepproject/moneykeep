# Spec: MCP server

- **Area / module:** front end (`core`)
- **Spec writer:** Claude session 2026-10-18 (spec-writer role; no target or prior-art source read)
- **Date:** 2026-10-18 (revision 2: updated for MCP 2026-07-28)
- **Status:** reviewed

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Standard | MCP specification overview, revision 2026-07-28 — https://modelcontextprotocol.io/specification (text supplied by the project owner, 2026-10-18) | Current revision is 2026-07-28 |
| 2 | Standard | MCP 2026-07-28 Key Changes — https://modelcontextprotocol.io/specification/2026-07-28/changelog.md | Handshake removed, per-request `_meta`, `server/discover`, `subscriptions/listen`, `resultType`, cache fields, `ping` removed, error-code renumbering |
| 3 | Standard | MCP 2026-07-28 Versioning — https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning.md | Version negotiation, `UnsupportedProtocolVersionError`, dual-era servers |
| 4 | Standard | MCP 2026-07-28 Base protocol — https://modelcontextprotocol.io/specification/2026-07-28/basic/index.md | Required `_meta` keys, `resultType`, error-code ranges, statelessness, JSON Schema 2020-12 |
| 5 | Standard | MCP 2026-07-28 Discovery — https://modelcontextprotocol.io/specification/2026-07-28/server/discover.md | `server/discover` request and `DiscoverResult` |
| 6 | Standard | MCP 2026-07-28 Tools — https://modelcontextprotocol.io/specification/2026-07-28/server/tools.md | `tools/list`, `tools/call`, tool names, error handling, `structuredContent` |
| 7 | Standard | MCP 2026-07-28 Subscriptions — https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/subscriptions.md | `subscriptions/listen`, acknowledgment, `subscriptionId`, cancellation, graceful closure |
| 8 | Standard | MCP 2026-07-28 stdio transport — https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio.md | Framing, no server-to-client requests, shutdown, backward-compatibility probe |
| 9 | Standard | MCP 2025-11-25 and earlier lifecycle (`initialize` handshake) — https://modelcontextprotocol.io/specification/2025-11-25 | Legacy era support |
| 10 | Standard | JSON Schema 2020-12 — https://json-schema.org/ | Tool input schemas |
| 11 | Design | MoneyKeep plan ("one command registry"), Phase 0/1 `mk-commands` | |

## Purpose

AI agents and scripts drive MoneyKeep through the same commands as the GUI and CLI.

## Behaviour

### General

- `moneykeep mcp <book> [--read-only]` runs an MCP server over the stdio transport for
  one book file. Messages are newline-delimited JSON-RPC 2.0, one per line, with no
  embedded newlines. Nothing but MCP messages is written to stdout; logs go to stderr.
- The server is **dual-era**: it serves modern clients (revision `2026-07-28`) and
  legacy clients (revisions `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05`) from
  the same process, possibly interleaved.
- The server never sends JSON-RPC requests to the client.
- The server exits promptly when stdin reaches end-of-file. Before exiting it ends each
  open subscription gracefully (see Subscriptions).
- `--read-only` exposes only non-mutating commands.

### Tools (both eras)

- Tools are exactly the registry commands available in the book: disabled modules'
  commands are absent, and in read-only mode mutating commands are absent.
- Tool name = command name with `.` replaced by `_` (e.g. `txn_create`). This is kept
  for both eras so names are stable for clients.
- `tools/list` returns tools sorted by name (deterministic order). The server returns
  all tools in one page (no `nextCursor`).
- Each tool has `name`, `description` (the command summary), and `inputSchema`
  generated from the command's argument type. Schemas use JSON Schema 2020-12 (no
  `$schema` needed). A command with no arguments uses
  `{"type":"object","additionalProperties":false}`. Schemas contain no network `$ref`.
- `tools/call` with an unknown tool name, a tool hidden by a disabled module, or a
  mutating tool in read-only mode is a **protocol error**: JSON-RPC error `-32602` with
  a message naming the tool. (This replaces revision 1's `isError` behaviour.)
- A call whose arguments are not an object, or that is otherwise malformed, is a
  protocol error `-32602`.
- A command that runs and fails (validation, business rule, busy book) is a **tool
  execution error**: a result with `isError: true`, a text content item holding
  `{"error":{"code":"…","message":"…"}}`, and the same JSON as `structuredContent`.
  Codes are the CLI's codes.
- A successful call returns a text content item with the command's JSON result and the
  same JSON as `structuredContent`, with `isError: false`.
- Error codes: the server uses standard JSON-RPC codes and the MCP-defined codes only.
  It never emits codes in `-32000`…`-32019`, nor any code in `-32020`…`-32099` that MCP
  does not define, nor `-32002`.

### Modern era (revision 2026-07-28)

A request is modern when its `params._meta` contains
`io.modelcontextprotocol/protocolVersion`.

- **Required metadata.** Every modern request must carry
  `io.modelcontextprotocol/protocolVersion` and
  `io.modelcontextprotocol/clientCapabilities` in `_meta`. If either is missing, the
  server rejects the request with `-32602` (Invalid params).
- **Version check.** If the requested version is not supported, the server replies
  with error `-32022`, message "Unsupported protocol version", and
  `data: {"supported": [<all supported versions, modern first>], "requested": "<v>"}`.
- **Statelessness.** Each modern request is handled using only its own metadata. No
  state from earlier requests (including any legacy `initialize` on the same process)
  affects it.
- **Every result** includes `"resultType": "complete"` and
  `_meta: {"io.modelcontextprotocol/serverInfo": {"name": "moneykeep", "version": "<crate version>"}}`.
- **Audit actor** for a modern mutating call is `mcp:<clientInfo.name>` from that
  request's `io.modelcontextprotocol/clientInfo`, or `mcp:unknown` if absent.
- **`server/discover`** returns `supportedVersions` (all supported versions, modern
  first), `capabilities: {"tools": {"listChanged": true}}`, `serverInfo` in `_meta`,
  a short `instructions` string (one or two sentences: what the server does, that
  amounts are decimal strings, and that changes are audited and undoable),
  `ttlMs: 3600000` and `cacheScope: "private"`.
- **`tools/list`** results also carry `ttlMs: 60000` and `cacheScope: "private"`
  (the list depends on the book's modules, so it is not shareable).
- **Methods removed in this revision** (`initialize` aside, see Legacy era), such as
  `ping` and `logging/setLevel`, are answered with `-32601` (Method not found) on
  modern requests.
- **Logging.** The server does not emit `notifications/message`.

### Subscriptions (modern era)

- `subscriptions/listen` with `params.notifications` opens a subscription. The only
  supported notification type is `toolsListChanged`. Other requested types are
  omitted from the acknowledgment.
- The server first sends `notifications/subscriptions/acknowledged` with
  `params.notifications` = the honoured subset and
  `params._meta["io.modelcontextprotocol/subscriptionId"]` = the JSON-RPC id of the
  `subscriptions/listen` request. It sends nothing on that subscription before the
  acknowledgment.
- While a subscription with `toolsListChanged: true` is open, every change to the
  available tool set (a module enabled or disabled by any command, including undo or
  redo, through this server) sends `notifications/tools/list_changed` carrying that
  subscription's `subscriptionId` in `_meta`. A tool-set change is a change in the
  sorted list of tool names, not merely a module toggle.
- The `subscriptions/listen` request has no immediate response; it stays open. It ends
  when the client sends `notifications/cancelled` with that request id (the server
  then sends nothing more for it), or when the server shuts down, in which case the
  server first sends the graceful-closure result for that id:
  `{"resultType":"complete","_meta":{"io.modelcontextprotocol/subscriptionId": <id>}}`.
- Multiple concurrent subscriptions are allowed; each receives its own tagged copy.
- Modern clients never receive untagged or unsolicited notifications.

### Legacy era (revisions 2025-11-25 and earlier)

- An `initialize` request without modern `_meta` starts a legacy session scoped to the
  process. The server negotiates the version as those revisions define: it echoes the
  client's requested version if supported, otherwise replies with its latest legacy
  version (`2025-11-25`). It declares `capabilities: {"tools": {"listChanged": true}}`
  and `serverInfo`.
- Legacy clients send `notifications/initialized`, may use `ping`, `tools/list` and
  `tools/call`, and receive untagged `notifications/tools/list_changed` when the tool
  set changes (revision 1 behaviour).
- The legacy audit actor is `mcp:<clientInfo.name>` from `initialize`.
- Legacy results do not need `resultType`; including it is harmless and allowed.
- A request that has neither modern `_meta` nor a prior legacy `initialize` on this
  process is rejected with `-32602`, with a message stating that this server supports
  `2026-07-28` (per-request `_meta`) and legacy `initialize`.

### Single writer

The server holds the book open. SQLite locking makes a second concurrent writer fail
with the `busy` tool execution error, as in revision 1.

## Ledger effect

As the invoked command.

## Acceptance tests

1. **Modern discover.** `server/discover` with modern `_meta` returns
   `supportedVersions` starting with `2026-07-28` and including `2025-11-25`,
   `capabilities.tools.listChanged = true`, `resultType: "complete"`, `serverInfo` in
   `_meta`, `ttlMs` and `cacheScope: "private"`.
2. **Modern without handshake.** A first-ever `tools/list` carrying modern `_meta`
   (no `initialize`) succeeds, tools sorted by name, with `resultType`, `ttlMs`,
   `cacheScope`.
3. **Missing metadata.** A modern-looking request with `protocolVersion` but no
   `clientCapabilities` gets `-32602`. A request with no `_meta` and no prior
   `initialize` gets `-32602`.
4. **Unsupported version.** `protocolVersion: "1900-01-01"` gets `-32022` with
   `data.supported` (containing `2026-07-28`) and `data.requested = "1900-01-01"`.
5. **Unknown tool.** `tools/call` for `no_such_tool`, and for `txn_create` in
   `--read-only`, both get protocol error `-32602` (both eras).
6. **Tool execution error.** An unbalanced `txn_create` returns `isError: true`, a
   `structuredContent.error.code` of `invalid_args`, and the book is unchanged.
7. **Subscriptions.** (No shipped module has commands yet, so tests register a
   test-only command in a module, e.g. `estimates`, to make the tool set change.)
   `subscriptions/listen {toolsListChanged: true}` with id 7 gets
   an acknowledgment tagged `subscriptionId: 7` before anything else for it. A tool
   call that enables a module whose commands change the tool set triggers a
   `notifications/tools/list_changed` tagged `7`. A module toggle that does not change
   the tool set sends nothing. After `notifications/cancelled` for id 7, further
   changes send nothing. On stdin EOF with an open subscription, the server sends the
   graceful-closure result for that id and exits.
8. **No unsolicited modern notifications.** A modern client with no subscription that
   enables a module receives only the tool result.
9. **Legacy client.** `initialize` with `2025-06-18`, `notifications/initialized`,
   `ping`, `tools/list`, `tools/call` all work; the negotiated version is echoed;
   tool-set changes send untagged `notifications/tools/list_changed`.
10. **Modern `ping`.** `ping` with modern `_meta` gets `-32601`.
11. **Dual-era in one process.** A legacy `initialize` followed by a modern
    `tools/call` from a different `clientInfo` audits the modern call as
    `mcp:<modern client name>`.
12. **Audit actor.** Modern mutating calls are audited as `mcp:<clientInfo.name>`, or
    `mcp:unknown` when `clientInfo` is absent.
13. **Schemas.** Every tool's `inputSchema` validates as JSON Schema 2020-12, contains
    no network `$ref`, and no-argument tools use
    `{"type":"object","additionalProperties":false}`.
14. **Success shape.** A successful call has `isError: false`, one text content item
    whose text parses to the same JSON as `structuredContent`.
15. **Error-code hygiene.** A test drives every error path above and asserts no code in
    `-32000`…`-32019`, no `-32002`, and only `-32022` from the MCP-reserved range.

## Clean-room check

- [x] No code, pseudo-code from source, or internal identifiers from any target or prior-art project
- [x] No copied UI wording, layouts or screenshots
- [x] Every claim traceable to a source above
