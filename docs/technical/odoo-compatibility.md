# Odoo compatibility

The gateway supports Odoo 12 through Odoo 19+ and keeps compatibility fallbacks for the RPC endpoints deprecated in Odoo 19 and removed in future releases.

## Transports

| `rpc_transport` | Request path | Credential | Notes |
| --- | --- | --- | --- |
| `auto` (default) | Version-dependent | Password or API key | Detects the server version; selects JSON-2 for Odoo 19+ and JSON-RPC otherwise. |
| `jsonrpc` | `POST /jsonrpc` | Session from `authenticate` | `execute_kw` with database, uid, and password. Legacy compatibility. |
| `json2` | `POST /json/2/<model>/<method>` | `Authorization: Bearer <api-key>` | External JSON-2 API. Requires an Odoo API key with the `rpc` scope. |

Auto detection reads the server version (major version from `server_version_info` or `server_version`). If the major version is 19 or newer, JSON-2 is selected; for example, an Odoo 19 server receives `POST /json/2/res.partner/search_read`. If JSON-2 rejects the credential during an auto-transport call, the client logs a warning and falls back to deprecated JSON-RPC for that call. Plain passwords therefore still work on Odoo 19 in auto mode, while API keys use JSON-2.

Odoo 19 deprecates XML-RPC and JSON-RPC endpoints; Odoo 20 removes the `db` service. JSON-RPC and XML-RPC remain functional through Odoo 20 but are scheduled for removal in Odoo 22. Configure `json2` explicitly when you want to require API-key transport.

## Connection lifecycle

- Each instance gets an `OdooClient` created with connection timeout (`rpc_connection_timeout_secs`), request timeout (`rpc_request_timeout_secs`), maximum response bytes (`rpc_max_response_bytes`), and the selected transport.
- Authentication is performed lazily when a client is first needed, and clients are cached per instance by `ClientManager`.
- Editing, deleting, or toggling an instance invalidates its cached client so the next call re-authenticates.
- Response bodies are read with a size cap; exceeding it fails with a protocol/transport error.

## Retries and timeouts

- Only **safe read-only operations** are retried automatically, and only for retryable errors (`TIMEOUT`, `TRANSPORT_ERROR`).
- Up to 2 retries (3 attempts total) with capped exponential backoff: base 100 ms, capped at 2 seconds, jittered between half and full delay. Attempts and outcomes are counted in `retries_total` and logged.
- Mutations and authentication calls are **never** retried automatically. Use `idempotency_key` and approval retry semantics instead.
- Permanent errors (authentication, access, validation, protocol, tool disabled, verification) are never retried.

## Error contract

`src/error.rs` maps every failure to a stable code and a `retryable` flag:

| Code | Retryable | Category |
| --- | --- | --- |
| `INVALID_ARGUMENTS` | No | Typed request validation before RPC. |
| `PERMISSION_DENIED` | No | Capability policy, legacy mode, or RBAC denial. |
| `TOOL_DISABLED` | No | Tool disabled globally or per instance. |
| `AUTHENTICATION_FAILED` | No | Odoo rejected credentials. |
| `ODOO_ACCESS_ERROR` | No | Odoo `AccessError`. |
| `ODOO_VALIDATION_ERROR` | No | Odoo `ValidationError`. |
| `TRANSPORT_ERROR` | Yes | Network/TLS/HTTP failure or unreachable host. |
| `TIMEOUT` | Yes | Connect or request timeout. |
| `PROTOCOL_ERROR` | No | Malformed JSON, missing JSON-RPC result/error, oversized response. |
| `VERIFICATION_FAILED` | No | Post-action verification failed or was partial. |
| `CONFIGURATION_ERROR` | No | Missing/invalid configuration or credentials setup. |
| `INTERNAL_ERROR` | No | Unexpected server failure (Odoo tracebacks are sanitized). |

MCP tool failures return content text plus structured error JSON and `isError: true`. Odoo debug context, endpoints, and credentials are stripped from messages.

## Domain and query compatibility

- Domains must be nested arrays; flat filters such as `["name", "=", "X"]` are rejected locally with guidance.
- Allowlisted operators cover Odoo's common comparison and hierarchy operators (`=`, `!=`, comparisons, `like` family, `in`/`not in`, `child_of`, `parent_of`, `any`, `not any`, `any!`) plus `&`, `|`, `!` logical prefixes.
- `order` validation rejects injection-like tokens and restricts to field names and `asc`/`desc`.
- Query limits apply uniformly before transport selection, so Odoo versions cannot be used to bypass validation.

## API-key checklist for Odoo 19+

1. In Odoo, create an API key for the integration user with the `rpc` scope.
2. Store it in the environment variable referenced by `password_env`.
3. Set `rpc_transport` to `auto` or `json2`.
4. Use **Test connection** to confirm the detected version and latency.

## Feature differences to watch for

- Computed/defaulted field previews are estimates; behavior depends on server version and customizations.
- Metadata semantics (`get_model_schema`, relations, enums) come from `fields_get`-style inspection and the configured metadata cache TTL; call `odoo-refresh-metadata` after model customizations.
- Update verification normalizes many2one shapes, dates, floats, empty values, and x2many commands, and marks unsupported command comparisons as partial rather than false failures.
- Delete verification uses `search_read` for missing IDs because some Odoo versions return stubs when reading deleted IDs.
- Business reports and workflows target standard Odoo models; verify them against your Odoo version and customizations before relying on them for production automation.
