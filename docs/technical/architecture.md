# Architecture

The gateway is a single Rust binary with three cooperating surfaces:

1. A **stdio MCP loop** that owns the process lifetime when launched by an MCP client.
2. An optional **HTTP MCP transport** (`POST/DELETE /mcp`) for remote callers.
3. A local **admin workspace** (Axum HTTP server) on `127.0.0.1:3333`.

All three share one `Arc<RwLock<Config>>`, one `ClientManager` cache of Odoo clients, and a transport-independent MCP core.

## Process startup

```mermaid
flowchart TD
    Start["main()"] --> Env["Load .env from config directory"]
    Env --> Load["Config::load(): parse, resolve password_env, validate"]
    Load --> Audit["audit::initialize(retention)"]
    Audit --> Shared["Arc<RwLock<Config>>, ClientManager, McpRuntime channel"]
    Shared --> Remote{"remote_mcp.enabled?"}
    Remote -->|yes| HTTP["Spawn HTTP /mcp listener"]
    Remote -->|no| UI["Spawn admin workspace :3333"]
    HTTP --> UI
    UI --> Stdio["Run stdio JSON-RPC loop on stdin/stdout"]
```

- Missing `config.json` is replaced with a default configuration and saved.
- A missing environment variable referenced by `password_env` aborts startup.
- The admin workspace fails soft: if its port cannot be bound after retries, a warning is logged and MCP transports continue.
- The stdio loop exits when stdin closes; background tasks (UI, remote listener) end with the process.

## Request pipeline

```mermaid
flowchart LR
    Req["tools/call"] --> Parse["Parse tool name and typed arguments"]
    Parse --> Disabled{"Globally disabled?"}
    Disabled -->|yes| Deny1["TOOL_DISABLED + audit"]
    Disabled -->|no| Local{"Local-only tool?"}
    Local -->|yes| LocalExec["list-instances, list-workflows,<br/>list-business-reports, approvals"]
    Local -->|no| Target["Resolve target instance and Odoo client"]
    Target --> InstDisabled{"Instance disabled tool?"}
    InstDisabled -->|yes| Deny2["TOOL_DISABLED + audit"]
    InstDisabled -->|no| Policy["Authorization + query protection"]
    Policy -->|denied| Deny3["PERMISSION_DENIED + audit"]
    Policy -->|allowed| Exec["Executor: read or mutation lifecycle"]
    Exec --> Verify["Risk, approval, idempotency, post-action verification"]
    Verify --> Odoo["Odoo JSON-RPC or JSON-2"]
    Odoo --> Result["Typed tool result + _meta.configRevision"]
```

Key behaviors:

- `tools/list` omits globally disabled tools and includes `_meta.configRevision`. `initialize` reports protocol version `2025-11-25`, server name `odoo-erp-mcp`, the package version, and the `tools.listChanged` capability.
- Local-only tools (`odoo-list-instances`, `odoo-list-workflows`, `odoo-list-business-reports`, `odoo-list-approvals`, `odoo-approve`, `odoo-reject`) work without an Odoo connection; approval tools still require the `approve` capability.
- Odoo-backed tools resolve `instance` by ID or case-insensitive name, falling back to the active instance.
- Successful and failed tool calls return a tool result envelope; structured failures include `{ success: false, error: { code, message, retryable } }` inside the MCP content plus `isError`.
- The MCP server currently advertises only the `tools` capability. Configured `prompts` are stored by the workspace but are not yet served through `prompts/list` or `prompts/get`.

## Live configuration

- Workspace mutations update `config.json`, invalidate cached clients and metadata for the affected instance, and call `McpRuntime::config_changed()`.
- `McpRuntime` increments the configuration revision and emits a single `notifications/tools/list_changed` after initialization per change.
- Direct edits to `config.json` are only read at process startup.

## Module map

| Path | Responsibility |
| --- | --- |
| `src/main.rs` | Bootstrap, `.env` loading, task composition. |
| `src/mcp/server.rs` | Standalone stdio loop, shared `McpCore` request handling, identity/session capture, elicitation flow. |
| `src/mcp/http.rs` | Remote HTTP transport: auth, RBAC, rate limits, sessions, tool dispatch. |
| `src/mcp/runtime.rs` | Outgoing notification channel and revision tracking. |
| `src/mcp/elicitation.rs` | Pending `elicitation/create` request broker. |
| `src/odoo/client.rs` | JSON-RPC and JSON-2 clients, transport detection, response validation, error classification. |
| `src/odoo/manager.rs` | Per-instance client cache and invalidation. |
| `src/odoo/retry.rs` | Retry policy and backoff for safe read-only calls. |
| `src/tools/catalog.rs` | `ToolName`, capability mapping, JSON schemas and descriptions. |
| `src/tools/arguments.rs` | Typed argument deserialization. |
| `src/tools/executor.rs` | Tool execution, policy checks, mutation lifecycle integration. |
| `src/tools/approvals.rs` | Chat approval tools. |
| `src/tools/context.rs` | Allowlisted Odoo context validation. |
| `src/tools/fields.rs`, `records.rs`, `pagination.rs`, `protection.rs` | Field, ID, pagination, order, and query-limit validation. |
| `src/tools/result.rs` | Typed success/failure envelopes. |
| `src/lifecycle/operation.rs` | Mutation kinds, classes, canonical payload hashing. |
| `src/lifecycle/preview.rs` | Non-mutating create/update/delete previews. |
| `src/lifecycle/approval.rs` | Risk policy, approvals, SQLite storage, migration. |
| `src/lifecycle/idempotency.rs` | Idempotency keys and replay records. |
| `src/lifecycle/verification.rs` | Post-action read-back verification. |
| `src/policy.rs` | Capabilities, capability permissions, evaluation, legacy mapping. |
| `src/risk.rs` | Risk levels, model/field/bulk overrides, assessment reasons. |
| `src/config.rs` | Configuration structures, defaults, validation, secret resolution, persistence. |
| `src/secret.rs` | Redacted `SecretString`, environment secret provider. |
| `src/ui_auth.rs` | Salted iterative SHA-256 admin password storage and validation. |
| `src/views/` | Admin workspace HTML, Vue app, CSS, pagination helper, Axum routes. |
| `src/audit.rs` | Versioned hash-chained `audit.log.jsonl` storage, retention, query, export. |
| `src/observability.rs` | Metrics snapshot, structured stderr logs, spans. |
| `src/context.rs` | Typed request context and identity separation. |
| `src/domain.rs` | Odoo domain parsing and validation. |
| `src/metadata.rs` | Metadata cache with TTL and invalidation. |
| `src/planner.rs`, `src/intent.rs` | Typed natural-language query planning. |
| `src/analytics.rs` | Protected aggregation and curated business reports. |
| `src/workflows.rs` | Curated workflow registry. |
| `src/error.rs` | Typed errors and stable wire codes. |

## Identity

`RequestContext` separates client, agent, actor, trust source, and selected instance. Remote HTTP sessions bind the authenticated principal subject (`<iss>:<sub>` or API-key subject) into the core; tool calls use that identity for approval ownership and audit records instead of trusting `_meta.actor` claims. Stdio sessions capture declared client identity from `initialize` as untrusted context.

## Concurrency and caching

- Tokio drives all I/O. Stdio dispatches messages as tasks but serializes MCP core handling with a mutex; each HTTP session owns its own core instance.
- `ClientManager` caches authenticated Odoo clients per instance; edits, deletion, active toggles, and global setting changes invalidate the relevant clients.
- Metadata responses are cached per instance/model with `metadata_cache_ttl_secs` (default 300 seconds), bounded by `max_metadata_fields`, with hit, miss, and invalidation counters.
- Rate limiting is per principal credential hash in a 60-second window; the session store is capped and TTL-expired.
