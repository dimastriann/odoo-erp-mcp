# Remote MCP and identity

This page documents the internals of the HTTP transport in `src/mcp/http.rs`. For step-by-step setup and client examples, see [Remote (HTTP) setup](../guide/remote.md).

## Listener and request pipeline

When `global_settings.remote_mcp.enabled` is `true`, startup spawns an Axum router with:

- `POST /mcp` — JSON-RPC request handler.
- `DELETE /mcp` — explicit session termination.
- `DefaultBodyLimit` set to `max_request_bytes`.
- `authorize_remote` middleware.

The listener binds to `bind_address`. Bind failures and startup configuration problems are logged to stderr and do not stop stdio or the admin workspace; the remote transport simply remains unavailable.

### Startup checks

1. Collect API-key environment names from `api_key_envs` plus the legacy `api_key_env`.
2. Resolve each from the environment. A missing/empty variable logs `Remote MCP transport disabled: ...` and aborts remote startup.
3. Compute only the SHA-256 hash of each API key for in-memory comparison. If a key has a subject in `rbac.api_key_subjects`, record the hash → subject mapping.
4. Resolve `jwt_hs256_secret_env` if configured. A missing/empty secret disables the remote transport.
5. If `oauth` is configured, fetch JWKS from `jwks_url`. Failure disables the remote transport (fail closed).
6. Build the RBAC policy, rate limiter (per principal hash, 60-second window), and session store.

### Middleware order

```mermaid
flowchart LR
    A["Request"] --> B{"HTTPS required and not TLS?"}
    B -->|reject| E1["JSON-RPC parse error"]
    B --> C{"Bearer credential valid?"}
    C -->|no| E2["401 + WWW-Authenticate: Bearer"]
    C --> D["Map API key hash to subject"]
    D --> R{"Rate limit ok?"}
    R -->|no| E3["429 + Retry-After"]
    R --> H["Handle POST/DELETE /mcp"]
```

- `require_https` is true whenever `bind_address` does not start with `127.0.0.1:` or `[::1]:`. HTTPS is accepted when the request URI scheme is `https` or the proxy supplies `X-Forwarded-Proto: https`.
- Credentials are read from `Authorization: Bearer` (case-insensitive scheme prefix).
- A token with exactly three dot-separated segments is validated as HS256 JWT first (when configured), then as OAuth JWT. Otherwise it is hashed and compared against API-key hashes in constant time.
- Rate limiting counts requests per principal hash (credential hash or `jwt:<iss>:<sub>` hash) and returns `Retry-After` seconds.

## Sessions

- `initialize` creates a new `McpCore` per session, configured with `authenticated_actor = principal.subject`, and stores it keyed by a random `Mcp-Session-Id`.
- The session record includes the owning principal hash, creation/last-used time, and the core. Sessions are capped by `max_sessions` and expire after `session_ttl_secs` of inactivity.
- Every non-`initialize` request must present the session header. Access by another principal hash is treated as an unknown session.
- Responses to `initialize` include the `Mcp-Session-Id` header. Notifications (requests with no result) return `202 Accepted` without a body.
- `DELETE /mcp` with the header removes an owned session and returns `204 No Content`; unknown or expired sessions return `404`.

Capacity exhaustion returns `503 Service Unavailable` with a session error body.

## Authorization for remote tool calls

When `rbac` is configured and the request is `tools/call` with a recognized tool name:

1. Resolve the caller's roles: assigned `principals[subject]` roles, or `default_role` when unassigned. If neither exists, deny.
2. For each role: any `deny` containing the tool capability denies immediately; otherwise any `allow` containing the capability allows.
3. `odoo-list-instances` is handled directly by the HTTP layer for RBAC sessions and returns only instances allowed by tenant/instance scopes.
4. Tools that require an Odoo client resolve the target instance and verify tenant and instance scope before delegating to the core.

Failures return HTTP `403` with JSON-RPC error code `-32004`.

### Tenant and instance scopes

- If neither `principal_tenants` nor `principal_instances` is set, all instances are visible.
- Otherwise a subject without a mapping is denied for client-requiring tools, and `odoo-list-instances` omits those instances.
- `principal_tenants`: when non-empty, the subject's mapped tenant must equal the instance's `tenant_id` (instances without `tenant_id` belong to the `default` tenant).
- `principal_instances`: when non-empty, the subject's mapping must contain the instance ID or its name (case-insensitive).
- Instance scoping is applied in the HTTP layer; the stdio transport has no RBAC.

## Credential formats

### API keys

- Arbitrary non-empty strings; long random values are recommended.
- Multiple keys are supported for zero-downtime rotation (`api_key_envs`).
- Only SHA-256 hashes are held in memory; raw keys are never stored, logged, or serialized.

### HS256 JWT

- Header `alg` must be exactly `HS256`; signature is HMAC-SHA256 over the signing input and verified in constant time.
- `exp` is required; `nbf` is optional. A 60-second leeway applies to both.
- `sub` must be a non-empty string.
- `iss` is optional and defaults to an empty string.
- Principal subject: `<iss>:<sub>`; principal hash: SHA-256 of `jwt:<iss>:<sub>`.
- There is no key ID or revocation list for local HS256 tokens; rotate the shared secret and use short expirations.

### OAuth 2.1 resource server

- `oauth.issuer`, `oauth.audience`, and `oauth.jwks_url` are required; issuer and JWKS URL must start with `https://`.
- JWKS is fetched at startup; unreachable JWKS disables the remote transport.
- Accepted algorithms: RSA `RS256`, `RS384`, `RS512` and ECDSA `ES256`, `ES384`; symmetric and unknown algorithms are rejected.
- Validation checks signature/key ID against JWKS, issuer, audience, expiry, and not-before.
- OAuth tokens do not undergo an external introspection call; validation is offline using the fetched JWKS.

## Tenant configuration rules

- When `tenants` is non-empty, every instance must declare `tenant_id`.
- A tenant's `secret_envs` (if non-empty) must include the `password_env` of every instance belonging to that tenant.
- Audit events and approval requests record the tenant (`default` when no tenant is defined).

## Operational limits

| Control | Behaviour |
| --- | --- |
| `rate_limit_per_minute` | Per-principal fixed window of 60 seconds; `Retry-After` header on `429`. |
| `max_request_bytes` | Axum body limit applied to requests. |
| `max_sessions` | Session creation fails with `503` when full. |
| `session_ttl_secs` | Idle expiry checked on every session lookup. |

## Differences from stdio

- No elicitation flow: high-risk mutations return `approval_required` and must be approved via the inbox or chat approval tools.
- Identity comes from the verified bearer credential, not from `_meta.actor`.
- RBAC and tenant/instance scoping are enforced before core execution.
- Logs include `transport: "http"`.
