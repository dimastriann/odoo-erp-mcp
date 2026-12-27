# Audit and observability

The gateway provides a durable, tamper-evident audit trail, structured server logs, and Prometheus-style counters through simple JSON endpoints.

## Audit log

Events are appended to `audit.log.jsonl` beside the resolved `config.json`.

Each event is one JSON object per line with:

| Field | Notes |
| --- | --- |
| `version` | Format version (`1`). |
| `id` | Event UUID. |
| `timestamp` | Unix seconds. |
| `kind` | Event kind (see below). |
| `outcome` | `allowed`, `denied`, `pending`, `success`, `failure`, `unknown`. |
| `request_id`, `actor`, `agent`, `client`, `instance`, `tenant` | Optional request context. |
| `operation_id`, `model`, `risk`, `duration_ms` | Optional operation details. |
| `details` | Redacted and truncated JSON details. |
| `previous_hash`, `hash` | Hash chain linking each event to its predecessor. |

- Sensitive keys (`password`, `secret`, `token`, `api_key`, `apikey`, `authorization`, `cookie`) are replaced with `[REDACTED]`; string values longer than 512 characters are truncated.
- Events are hash-chained. On startup, existing events are loaded and each event hash and the previous-hash link are verified; invalid lines or a broken chain cause the store to fail opening, and the gateway logs a warning and falls back to a temporary audit file.
- Retention keeps the newest `global_settings.audit_retention_events` events (default `10000`) and rewrites the file when compaction is needed.
- Appends are serialized in memory and written with `audit.log.jsonl` as the durable record.

### Event kinds

`policy_decision`, `tool_disabled`, `preview_generated`, `approval_requested`, `approval_decided`, `approval_bypassed`, `execution_started`, `execution_succeeded`, `execution_failed`, `verification_succeeded`, `verification_failed`, `tool_call_completed`, `config_changed`.

### Querying and exporting

These admin routes require a valid admin workspace session cookie:

- `GET /api/audit?limit=100` — newest events, default limit 100, clamped to 1–1000. On storage errors returns `{ "events": [], "error": "..." }`.
- `GET /api/audit/export` — full audit trail as `{ "events": [...] }`.

There is no dedicated audit view in the admin workspace; use the API or read `audit.log.jsonl` directly with local filesystem access.

## Approvals storage

Approval requests and decisions live in SQLite `approvals.db` beside `config.json`:

- WAL mode (`approvals.db-wal`, `approvals.db-shm` may appear).
- Legacy `approvals.json` is imported once and renamed `approvals.json.migrated`.
- The admin workspace queries it through `/api/approvals`; decisions go through `/api/approvals/{id}/approve` or `/reject`.
- Back up `approvals.db` with `config.json` and `audit.log.jsonl`.

## HTTP endpoints

| Endpoint | Auth | Response |
| --- | --- | --- |
| `GET /health` | Public | `{ "status": "ok", "version": "<cargo version>" }` |
| `GET /ready` | Public | `{ "status": "ready" | "not_ready", "instances": <count> }`; `200` when at least one instance exists, `503` otherwise |
| `GET /api/metrics` | Admin session | Metrics snapshot JSON |
| `GET /api/version` | Public | `{ "version": "<cargo version>" }` |
| `GET /api/audit?limit=N` | Admin session | Newest audit events |
| `GET /api/audit/export` | Admin session | Full audit export |
| `GET /api/profile` | Admin session | Admin identity and session details |

## Metrics

`GET /api/metrics` returns monotonic counters and uptime:

| Metric | Meaning |
| --- | --- |
| `requests_total` / `request_errors_total` | MCP requests handled and failed. |
| `tool_calls_total` / `tool_failures_total` | Tool calls and failures (`isError` results). |
| `rpc_calls_total` / `rpc_duration_ms_total` | Odoo RPC calls and accumulated latency. |
| `retries_total` | Automatic read-only RPC retries. |
| `metadata_cache_hits_total` / `metadata_cache_misses_total` / `metadata_cache_invalidations_total` | Metadata cache behavior. |
| `uptime_seconds` | Process uptime. |

Counters are process-local and reset on restart.

## Structured logs

- JSON log events are written to stderr on every MCP request (`mcp_request`) with method, tool, duration, failure state, configuration revision, and transport (`http` for remote sessions).
- Tool operations emit `span_started` and `span_finished` events with span and request IDs.
- Odoo retries log the operation class, delay, attempt, and error code to stderr.
- Remote transport startup failures, UI bind warnings, inherited credential warnings, and password-change events (`ui_password_changed`) are logged to stderr.
- Stdout is reserved for the stdio MCP protocol when running in stdio mode.

## Operational recommendations

- Collect stderr logs with your process supervisor or container runtime.
- Poll `/api/metrics` with an authenticated session or scrape from a sidecar that holds an admin session.
- Alert on spikes in `request_errors_total`, `tool_failures_total`, `retries_total`, `permission_denied` audit events, and `approval_bypassed` events.
- Restrict filesystem access to `audit.log.jsonl`, `approvals.db`, `ui_credentials.json`, `.env`, and `config.json`.
