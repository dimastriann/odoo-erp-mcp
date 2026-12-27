# Remote (HTTP) setup

Remote MCP is an opt-in transport that exposes the same MCP core over `POST /mcp` as JSON-RPC over HTTP. It is disabled by default. Use it when several users or services share one gateway, or when your MCP client cannot launch a local process.

```mermaid
sequenceDiagram
    participant Client as MCP client
    participant Proxy as TLS reverse proxy
    participant Gateway as Remote transport /mcp
    participant Odoo as Odoo instance
    Client->>Proxy: HTTPS POST /mcp + Authorization: Bearer
    Proxy->>Gateway: HTTP + X-Forwarded-Proto: https
    Gateway->>Gateway: HTTPS check, credential validation, rate limit, RBAC
    Gateway-->>Client: initialize result + Mcp-Session-Id
    Client->>Proxy: tools/call + Mcp-Session-Id
    Gateway->>Odoo: Authorized Odoo RPC
    Odoo-->>Gateway: Result
    Gateway-->>Client: Tool result
```

## 1. Enable the remote transport

Add `remote_mcp` to `global_settings` in `config.json`:

```json title="config.json"
{
  "global_settings": {
    "default_mode": "read_only",
    "remote_mcp": {
      "enabled": true,
      "bind_address": "127.0.0.1:3334",
      "api_key_envs": ["ODOO_MCP_REMOTE_API_KEY_CURRENT"],
      "rate_limit_per_minute": 120,
      "max_request_bytes": 1048576,
      "max_sessions": 256,
      "session_ttl_secs": 3600
    }
  },
  "instances": [
    {
      "id": "prod",
      "name": "Production Odoo",
      "url": "https://erp.acme.example",
      "db": "acme_prod",
      "username": "mcp_service",
      "password_env": "ODOO_PRODUCTION_PASSWORD",
      "active": true,
      "rpc_transport": "auto"
    }
  ],
  "prompts": []
}
```

```dotenv title=".env"
ODOO_PRODUCTION_PASSWORD=replace-with-odoo-password-or-api-key
ODOO_MCP_REMOTE_API_KEY_CURRENT=replace-with-a-long-random-api-key
ODOO_MCP_UI_USERNAME=admin
ODOO_MCP_UI_PASSWORD=replace-with-a-long-admin-password
```

Start the server and confirm the log line:

```text
Remote MCP transport started on http://127.0.0.1:3334/mcp
```

At least one credential source (API key environment variable, JWT secret, or OAuth configuration) is required when `remote_mcp.enabled` is `true`. If a referenced API key or JWT secret environment variable is missing or empty, the remote transport stays disabled and logs why while stdio and the admin workspace keep running. If OAuth JWKS cannot be fetched at startup, the remote transport fails closed.

| Setting | Default | Notes |
| --- | --- | --- |
| `enabled` | `false` | Must be `true` to start the HTTP listener. |
| `bind_address` | `127.0.0.1:3334` | Any non-loopback address switches on the HTTPS requirement. |
| `api_key_envs` | `[]` | Environment variables holding accepted API keys. The legacy scalar `api_key_env` is also accepted. Duplicate names are rejected. |
| `rate_limit_per_minute` | `120` | Per authenticated credential, 60-second window; must be greater than zero. |
| `max_request_bytes` | `1048576` | Request body cap; must be greater than zero. |
| `max_sessions` | `256` | Maximum concurrent MCP sessions; must be greater than zero. |
| `session_ttl_secs` | `3600` | Session idle expiry; must be greater than zero. |
| `jwt_hs256_secret_env` | none | Environment variable holding an HS256 signing secret. |
| `oauth` | none | OAuth 2.1 resource-server settings: `issuer`, `audience`, `jwks_url`. |
| `rbac` | none | Roles, principals, API-key subjects, tenant and instance scopes. |

## 2. Choose authentication

API keys, HS256 JWTs, and OAuth 2.1 validation can be used together. A bearer token containing two dots is validated as a JWT first, then against OAuth; anything else is treated as an API key.

### API keys

- Keys are read from the environment variables listed in `api_key_envs` (or the legacy `api_key_env`). Only SHA-256 hashes are kept in memory.
- **Zero-downtime rotation:** configure a current and a previous variable, deploy the new key to clients, then remove the old variable. For example: `"api_key_envs": ["ODOO_MCP_REMOTE_API_KEY_CURRENT", "ODOO_MCP_REMOTE_API_KEY_PREVIOUS"]`.
- Use long random values; never put the key itself in `config.json`.

### HS256 JWT

```json
"jwt_hs256_secret_env": "ODOO_MCP_REMOTE_JWT_SECRET"
```

Tokens must use `alg: HS256`, include a non-empty `sub` and an `exp` claim, and pass the optional `nbf` check with a 60-second leeway. Use a high-entropy secret of at least 32 bytes. The authenticated principal is `<iss>:<sub>`, and sessions are bound to that identity.

### OAuth 2.1 resource server

```json
"oauth": {
  "issuer": "https://issuer.example.com",
  "audience": "odoo-mcp",
  "jwks_url": "https://issuer.example.com/.well-known/jwks.json"
}
```

Only asymmetric RS256/384/512 and ES256/384 tokens are accepted. `issuer` and `jwks_url` must use HTTPS. The JWKS is fetched at startup; if it is unavailable, the remote transport does not start. Issuer, audience, expiry, not-before, and key ID are validated.

## 3. Restrict callers with RBAC and tenants

RBAC maps authenticated principals to capability roles. Deny wins over allow at the same scope; unmatched principals fall back to `default_role`; if there is no matching role, the call is denied. For local stdio calls the instance capability policy is authoritative; for remote calls, RBAC applies before tool execution.

```json
"remote_mcp": {
  "rbac": {
    "default_role": "viewer",
    "roles": {
      "viewer": { "allow": ["read"] },
      "editor": { "allow": ["read", "update", "workflow"], "deny": ["delete"] },
      "approver": { "allow": ["read", "approve"] }
    },
    "principals": {
      "https://issuer.example.com:user-42": ["editor", "approver"]
    },
    "api_key_subjects": {
      "ODOO_MCP_REMOTE_API_KEY_CURRENT": "service:automation"
    },
    "principal_tenants": {
      "https://issuer.example.com:user-42": "tenant-a"
    },
    "principal_instances": {
      "https://issuer.example.com:user-42": ["prod"]
    }
  }
}
```

- JWT and OAuth principals use `<issuer>:<subject>`. The `iss` claim defaults to an empty string when absent, producing `:<subject>`.
- API keys have no intrinsic subject; map them with `api_key_subjects`. The referenced environment variable must be listed in `api_key_envs` (or `api_key_env`).
- When `principal_tenants` or `principal_instances` is configured, remote callers without a matching subject are denied those tenants or instances. Instance entries may be instance IDs or names. `odoo-list-instances` returns only allowed instances to remote callers.
- Changing `rbac` requires a server restart.

### Tenants

```json
"tenants": [
  {
    "id": "tenant-a",
    "name": "Tenant A",
    "secret_envs": ["TENANT_A_ODOO_PASSWORD"]
  }
],
"instances": [
  {
    "id": "prod",
    "name": "Tenant A Production",
    "tenant_id": "tenant-a",
    "url": "https://erp.tenant-a.example",
    "db": "tenant_a",
    "username": "mcp_service",
    "password_env": "TENANT_A_ODOO_PASSWORD",
    "active": true
  }
]
```

- When `tenants` is non-empty, every instance must declare a `tenant_id` that references a defined tenant.
- When a tenant defines `secret_envs`, its instances must use one of those `password_env` names.
- Audit events and approval requests carry the tenant identity for isolation and review.
- Tenant ids and names must be non-empty and unique.

## 4. Call the endpoint

Every request needs `Authorization: Bearer <credential>`. The flow is:

1. `POST /mcp` with `initialize`. The response includes an `Mcp-Session-Id` header.
2. Send that header on every later request, including `notifications/initialized` and tool calls.
3. Send `DELETE /mcp` with the session header to terminate the session explicitly.
4. Notifications return `202 Accepted`. `DELETE` returns `204 No Content`.

| Condition | Status / behaviour |
| --- | --- |
| Missing or invalid `Authorization` | `401 Unauthorized` with `WWW-Authenticate: Bearer`. |
| Non-loopback bind without HTTPS or `x-forwarded-proto: https` | JSON-RPC parse error explaining that HTTPS is required. |
| Non-`initialize` request without `Mcp-Session-Id` | `400 Bad Request` session error. |
| Unknown, expired, or other-principal session | `404 Not Found` session error. |
| Session capacity reached | `503 Service Unavailable` session error. |
| Rate limit exceeded | `429 Too Many Requests` with `Retry-After` seconds. |
| Body larger than `max_request_bytes` | Rejected by the request body limit. |
| RBAC or tenant/instance scope denial | `403 Forbidden`. |

Sessions are bound to the authenticated credential hash (for JWTs and OAuth, the issuer/subject identity). They expire after `session_ttl_secs` of inactivity or when `max_sessions` is reached.

### Smoke test with curl

```bash
BASE=http://127.0.0.1:3334/mcp
KEY="$ODOO_MCP_REMOTE_API_KEY_CURRENT"

curl -sS -D /tmp/odoo-mcp-headers.txt \
  -H "Authorization: Bearer $KEY" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"curl","version":"1.0"}}}' \
  "$BASE"

SESSION=$(grep -i '^mcp-session-id:' /tmp/odoo-mcp-headers.txt | tr -d '\r' | awk '{print $2}')

curl -sS -o /dev/null -w "%{http_code}\n" \
  -H "Authorization: Bearer $KEY" \
  -H "Mcp-Session-Id: $SESSION" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  "$BASE"

curl -sS \
  -H "Authorization: Bearer $KEY" \
  -H "Mcp-Session-Id: $SESSION" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"odoo-list-instances","arguments":{}}}' \
  "$BASE"
```

PowerShell users can send the same requests with `Invoke-WebRequest` or `curl.exe`; store the session header from the response and pass `-Headers @{ Authorization = "Bearer $key"; "Mcp-Session-Id" = $session }`.

## 5. Configure an MCP client for remote use

Clients that support remote or streamable HTTP MCP accept a URL and headers. The gateway speaks JSON-RPC over HTTP (`POST /mcp`) and does not require an SSE stream.

=== "VS Code"

    ```json title=".vscode/mcp.json"
    {
      "servers": {
        "odoo-mcp": {
          "type": "http",
          "url": "https://mcp.example.com/mcp",
          "headers": {
            "Authorization": "Bearer <your-api-key>"
          }
        }
      }
    }
    ```

=== "Cursor"

    ```json title=".cursor/mcp.json"
    {
      "mcpServers": {
        "odoo-mcp": {
          "url": "https://mcp.example.com/mcp",
          "headers": {
            "Authorization": "Bearer <your-api-key>"
          }
        }
      }
    }
    ```

=== "Claude and other OAuth clients"

    Configure the remote MCP URL as `https://mcp.example.com/mcp`. If the client supports OAuth 2.1 resource discovery, configure the gateway's `oauth` settings and let the client obtain a bearer token from your identity provider. Otherwise use your client's custom header support for `Authorization: Bearer <token>`.

Exact config keys and secret interpolation differ between client versions. Check your client's MCP documentation, avoid committing real keys, and prefer environment or secret-store references where supported.

## 6. Put TLS in front

Non-loopback remote binds require HTTPS: either terminate TLS at a reverse proxy and set `X-Forwarded-Proto: https`, or use direct TLS elsewhere. Never forward a client-supplied `X-Forwarded-Proto` header unchanged; overwrite it in the proxy.

```caddyfile title="Caddyfile"
mcp.example.com {
    reverse_proxy 127.0.0.1:3334
}
```

```nginx title="nginx"
location = /mcp {
    proxy_pass http://127.0.0.1:3334;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-Proto https;
}
```

- Keep both upstream ports bound to localhost.
- If the admin workspace is also exposed, give it a separate hostname and TLS listener; the session cookie is designed for local HTTP.
- The example Kubernetes manifests include an nginx Ingress for `/mcp` with a 1 MiB body limit; see [Deployment](../technical/deployment.md).

### Containers

Inside a container, bind to all interfaces and set `ODOO_MCP_UI_BIND` accordingly:

```json
"remote_mcp": {
  "enabled": true,
  "bind_address": "0.0.0.0:3334"
}
```

`docker compose` publishes `127.0.0.1:3333` and `127.0.0.1:3334` only. Run a TLS-terminating proxy in front of the remote port; see [Deployment](../technical/deployment.md#docker).

## Security checklist

- [ ] Keep `remote_mcp.enabled` set to `false` unless you need it.
- [ ] Use long random API keys, or asymmetric OAuth 2.1 tokens; rotate keys with two environment variables.
- [ ] Set `default_role` to a minimal role, deny destructive capabilities by default, and review `principals` and scopes.
- [ ] Use `tenant_id`, `principal_tenants`, and `principal_instances` when one gateway serves multiple tenants.
- [ ] Terminate TLS at a proxy and overwrite `X-Forwarded-Proto`; never expose `:3334` directly.
- [ ] Keep the admin workspace on loopback or behind separate TLS with a strong password.
- [ ] Monitor `audit.log.jsonl` and the approval inbox for unexpected approvals or denials.
- [ ] Test a curl `initialize` and an expected `401` or `403` before enabling clients.

## Remote troubleshooting

| Symptom | Likely cause and fix |
| --- | --- |
| Log says remote transport disabled | A referenced API key/JWT secret env var is missing or empty, or OAuth JWKS could not be fetched. Set the variables; fix network/JWKS and restart. |
| `401 Unauthorized` | Missing/expired token, wrong API key, JWT `alg` not `HS256`, bad signature, missing `sub`/`exp`, or OAuth issuer/audience/key mismatch. |
| `400` or `404` session error | You did not send `Mcp-Session-Id`, or the session expired/was created by a different credential. Re-run `initialize`. |
| `429 Too Many Requests` | Exceeded `rate_limit_per_minute` for that credential. Honour `Retry-After` or raise the limit. |
| JSON-RPC parse error about HTTPS | Non-loopback bind without TLS termination or `X-Forwarded-Proto: https`. Check proxy header overwrite. |
| `403 Forbidden` | RBAC role or tenant/instance scope denied the tool or instance, or the call tried to reach an instance outside the caller's tenant. |
| `503` session error | `max_sessions` reached. Terminate idle sessions with `DELETE /mcp` or raise the limit. |
| Remote calls always return `approval_required` | Elicitation is stdio-only. Approve in the admin workspace or with `odoo-approve` when the caller has the `approve` capability. |
