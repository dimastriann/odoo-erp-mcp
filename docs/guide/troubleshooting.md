# Troubleshooting

Start with the runtime endpoints and logs, then work through the symptom tables below.

## Quick diagnostics

| Check | Command or location |
| --- | --- |
| Process health and version | `GET http://127.0.0.1:3333/health` |
| Readiness (at least one instance) | `GET http://127.0.0.1:3333/ready` |
| Counters | `GET http://127.0.0.1:3333/api/metrics` (admin session required) |
| Audit trail | `audit.log.jsonl` beside `config.json`, or `GET /api/audit` and `/api/audit/export` with an admin session |
| Runtime logs | JSON events on stderr, including `mcp_request` with method, tool, duration, failure state, and config revision |
| Config path in use | Log line `Loading config from: ...` |

## Startup and configuration

| Symptom | Cause and fix |
| --- | --- |
| `Failed to load config.json` / environment variable missing | A `password_env` name is not set in the process environment or `.env` next to `config.json`. Set it, or remove the instance. |
| `unknown folder` validation error | An instance references a `folder_id` not present in `folders`. Add the folder or clear `folder_id`. |
| Validation error about query limits | Every effective limit must be greater than zero and `max_query_limit` cannot exceed `max_response_records`. |
| `remote_mcp` validation error | When enabled, configure at least one API key, JWT secret, or OAuth block; environment names must be non-empty and unique; limits must be positive; `oauth.issuer` and `jwks_url` must use HTTPS. |
| `unknown tenant` or tenant secret error | Every instance needs a valid `tenant_id` when `tenants` is defined, and its `password_env` must be listed in that tenant's `secret_envs` if present. |
| `unknown tool name` in `disabled_tools` | Use exact tool names from the [tool catalog](../technical/tool-catalog.md); duplicates are rejected. |
| Startup warning about legacy inline credentials | Migrate the instance to `password_env` and remove the inline password from file and backups. |
| No UI but MCP works | The UI port is busy; startup retries briefly, then logs a warning and continues without the workspace. Change `ODOO_MCP_UI_BIND` or free the port. |

## Admin workspace login and sessions

| Symptom | Cause and fix |
| --- | --- |
| `Invalid username or password` | Check `ODOO_MCP_UI_USERNAME` (default `admin`) and the password. If you changed the password in Profile, `ui_credentials.json` overrides `ODOO_MCP_UI_PASSWORD`. Delete `ui_credentials.json` to revert. |
| Temporary password rejected | When `ODOO_MCP_UI_PASSWORD` is omitted, the generated password is printed once to stderr at startup; copy it from the console. |
| Password change rejected | Current password must match; the new password must be 12 to 256 characters, not blank, different from the current one, and confirmed. |
| Signed out unexpectedly | A password change or **Sign out all** revokes all local sessions. Sessions are in-memory and reset when the process restarts. |
| UI unreachable from another machine | The UI binds to `127.0.0.1:3333` by default. Set `ODOO_MCP_UI_BIND` intentionally and place it behind HTTPS. |
| Cannot save an instance | Check required fields; an empty env variable name, switching from environment to inline credentials without a new secret, malformed scoped policy JSON, conflicting capability chips, or an unconfirmed empty policy are rejected. |

## Odoo connections and RPC

| Symptom | Cause and fix |
| --- | --- |
| `AUTHENTICATION_FAILED` | Wrong username, password, API key, or database. Check the URL, database, and credential; use **Test connection**. |
| `TRANSPORT_ERROR` or `TIMEOUT` | Odoo unreachable, DNS/TLS failure, proxy issue, or timeout too low. Raise `rpc_connection_timeout_secs` / `rpc_request_timeout_secs` if needed. |
| JSON-2 fails with auth error | JSON-2 requires an Odoo API key with the `rpc` scope. Use `rpc_transport: "auto"` or `"jsonrpc"` with a plain password. |
| `PROTOCOL_ERROR` | The HTTP response was not valid JSON-RPC/JSON-2, or exceeded `rpc_max_response_bytes`. Check for an intercepting proxy or a too-small response limit. |
| `ODOO_ACCESS_ERROR` / `ODOO_VALIDATION_ERROR` | Odoo rejected the operation due to access rules or business validation. Read the message and fix the request or Odoo permissions. |
| Domain validation error | Use nested clauses such as `[["name", "=", "X"]]`, not flat lists; respect depth, term, `in` operand, and field limits. |

## Permissions and tools

| Symptom | Cause and fix |
| --- | --- |
| `PERMISSION_DENIED` | Capability policy, legacy mode, or RBAC denied the call. The error states which rule applied. Check capability chips, model rules, fields, methods, `mode`, and remote RBAC. |
| `approve` tools missing or denied | Legacy `crud`/`read_only` do not grant `approve`. Add it to `permissions.allow` or an RBAC role. |
| Tool missing from `tools/list` | It is disabled globally in the admin workspace. Check the **Tool surface** view. |
| `TOOL_DISABLED` | The tool is disabled globally or for the target instance. Re-enable it in the workspace/config, or target another instance. |
| Field denial on a read | A model `fields.deny` list includes a requested field, or `fields.allow` is set and the request asks for an unlisted field. |
| Changes in the workspace not visible to the client | Clients should handle `notifications/tools/list_changed`; reconnect if the client ignores it. Direct edits to `config.json` require a server restart. |

## Approvals

| Symptom | Cause and fix |
| --- | --- |
| `approval_required` on every write | The mutation risk meets `approval_policy.min_risk`. Approve in the inbox or with `odoo-approve`; adjust `risk_policy` or `min_risk` only if the risk is acceptable. |
| Approval rejected when retrying | Payload, actor, instance, model, or operation kind changed, or the request expired after `approval_ttl_secs`. Create a new request. |
| Chat approval tools say not found | The request belongs to another actor, or the caller lacks the `approve` capability. Remote ownership binds to the authenticated principal subject. |
| `VERIFICATION_FAILED` | The mutation executed but post-action verification did not confirm the expected state. Inspect the record in Odoo before retrying; the error may report partial coverage. |
| Approval inbox empty after restart | `approvals.db` must be beside the resolved `config.json` and writable. Check the path and file permissions. |

## Remote MCP

| Symptom | Cause and fix |
| --- | --- |
| Remote transport disabled at startup | Missing/empty API key or JWT secret env var, or OAuth JWKS fetch failed. Check stderr messages and restart. |
| `401 Unauthorized` | Missing/invalid bearer token, wrong API key, HS256 `alg` mismatch, expired token, invalid `nbf`, or OAuth issuer/audience/key mismatch. |
| HTTPS required parse error | Non-loopback bind without TLS termination or `X-Forwarded-Proto: https`. Have the reverse proxy overwrite the header. |
| `400` / `404` session errors | Include `Mcp-Session-Id` from `initialize`; sessions expire and are bound to the credential. Re-initialize. |
| `403 Forbidden` | RBAC role or tenant/instance scope denied the tool or target instance. Check `roles`, `principals`, `api_key_subjects`, `principal_tenants`, and `principal_instances`. |
| `429 Too Many Requests` | Per-credential rate limit hit. Honour `Retry-After` or adjust `rate_limit_per_minute`. |
| `503` session error | `max_sessions` reached. Close idle sessions with `DELETE /mcp` or raise the limit. |
| Reverse proxy returns 413 | Request body exceeds proxy limit or `max_request_bytes`. Align both limits. |

## Still stuck?

- Re-run the failing tool with a read-only call such as `odoo-get-server-info` or `odoo-list-models` to isolate connection vs authorization problems.
- Check the newest audit events with `GET /api/audit?limit=50` from a signed-in admin session.
- Reduce risk with `odoo-preview` and narrow the request to a single record.
- Capture stderr logs and the structured error code (`INVALID_ARGUMENTS`, `PERMISSION_DENIED`, `TOOL_DISABLED`, and so on) when reporting an issue.
