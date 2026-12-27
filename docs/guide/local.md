# Local (stdio) setup

In the default local mode, an MCP client launches `odoo-erp-mcp` as a child process and exchanges JSON-RPC messages over stdin/stdout. The admin workspace runs alongside the MCP loop so you can configure instances without editing JSON by hand.

```mermaid
sequenceDiagram
    participant AI as AI assistant
    participant Client as MCP client
    participant Gateway as odoo-erp-mcp (stdio)
    participant UI as Admin workspace :3333
    participant Odoo as Odoo instance
    AI->>Client: "Show open invoices from Production"
    Client->>Gateway: JSON-RPC over stdin (tools/call)
    Gateway->>Gateway: Authorization, query limits, risk checks
    Gateway->>Odoo: JSON-RPC or JSON-2 request
    Odoo-->>Gateway: Result or error
    Gateway-->>Client: Tool result over stdout
    Client-->>AI: Response
    UI-->>Gateway: Live config edits + tools/list_changed
```

## Deployment folder layout

Place the executable, configuration, and `.env` file together:

```text
odoo-mcp/
├── .env                  # optional local secret file, never commit
├── config.json           # excluded from version control
├── approvals.db          # created at runtime
├── audit.log.jsonl       # created at runtime
├── ui_credentials.json   # created after a password change
└── odoo-erp-mcp(.exe)
```

![Example release folder with .env, config.json, and the executable](../assets/screenshots/release-folder-layout.png)

### Where configuration is read from

| Situation | Config path |
| --- | --- |
| `ODOO_MCP_CONFIG_PATH` is set | That exact file path |
| Debug build (`cargo run`) | `<repository root>/config.json` |
| Release build | `config.json` next to the executable |
| Config file missing | A default empty configuration is created and saved |

- `.env` is loaded from the directory containing the resolved `config.json`, not from the MCP client's working directory.
- Runtime files are stored beside `config.json`: `approvals.db`, `audit.log.jsonl`, and `ui_credentials.json`.
- Direct edits to `config.json` require a server restart. Changes made through the admin workspace apply live.

## Environment variables

| Variable | Default | Purpose |
| --- | --- | --- |
| `ODOO_MCP_CONFIG_PATH` | see above | Absolute or relative path to `config.json`; runtime files are stored beside it. |
| `ODOO_MCP_UI_USERNAME` | `admin` | Admin workspace username. |
| `ODOO_MCP_UI_PASSWORD` | generated one-time UUID printed to stderr | Initial admin password until a new password is stored from the Profile view. |
| `ODOO_MCP_UI_BIND` | `127.0.0.1:3333` | Admin workspace listener. Use `0.0.0.0:3333` only behind HTTPS. |
| `<your password env>` | required | One variable per instance referenced by `password_env`, set in the process environment or `.env`. |

## Minimal configuration

```json title="config.json"
{
  "global_settings": {
    "default_mode": "read_only"
  },
  "folders": [
    { "id": "f-prod", "name": "Production", "description": "Live ERP" }
  ],
  "instances": [
    {
      "id": "prod",
      "name": "Production Odoo",
      "url": "https://erp.acme.example",
      "db": "acme_prod",
      "username": "mcp_service",
      "password_env": "ODOO_PRODUCTION_PASSWORD",
      "active": true,
      "rpc_transport": "auto",
      "folder_id": "f-prod",
      "mode": "inherit"
    }
  ],
  "prompts": []
}
```

```dotenv title=".env"
ODOO_PRODUCTION_PASSWORD=replace-with-odoo-password-or-api-key
ODOO_MCP_UI_USERNAME=admin
ODOO_MCP_UI_PASSWORD=replace-with-a-long-admin-password
```

Start the server:

=== "PowerShell"

    ```powershell
    $env:ODOO_MCP_CONFIG_PATH = "C:\odoo-mcp\config.json"
    $env:ODOO_MCP_UI_USERNAME = "admin"
    $env:ODOO_MCP_UI_PASSWORD = "replace-with-a-long-admin-password"
    C:\odoo-mcp\odoo-erp-mcp.exe
    ```

=== "Bash"

    ```bash
    ODOO_MCP_CONFIG_PATH=/opt/odoo-mcp/config.json \
    ODOO_MCP_UI_USERNAME=admin \
    ODOO_MCP_UI_PASSWORD='replace-with-a-long-admin-password' \
    /opt/odoo-mcp/odoo-erp-mcp
    ```

When launched by an MCP client, the client starts the process over stdio. Keep a separate terminal or the admin workspace for configuration tasks.

## Credentials

- **Recommended: `password_env`.** Store only the variable name in `config.json`; put the password, or an Odoo 19+ API key, in the environment or `.env`. Startup fails if a referenced variable is missing. Resolved values are redacted from logs, API responses, and saved configuration.
- **Legacy: inline `password`.** Still accepted and emits a migration warning. Use the admin workspace's **Inline secret** option only during migration. Switching an instance from environment to inline credentials requires entering a new secret.
- When both `password` and `password_env` exist, `password_env` wins and `config.json` is written with an empty `password`.
- Keep `.env` and `config.json` readable only by the service account. On Unix use mode `0600`; on Windows restrict ACLs to the service account and administrators.
- In the admin workspace, credentials are write-only. The API returns `password: ""` and `has_password: true`.

## Choose an RPC transport

| `rpc_transport` | Behaviour |
| --- | --- |
| `auto` (default) | Detect the Odoo version; use JSON-2 for Odoo 19+ and fall back to JSON-RPC. |
| `jsonrpc` | `POST /jsonrpc` with `execute_kw`. Works from Odoo 12 onward, including Odoo 19/20 compatibility endpoints. |
| `json2` | `POST /json/2/<model>/<method>` with `Authorization: Bearer <api-key>`. Requires an Odoo API key with the `rpc` scope. |

Use **Test connection** in the admin workspace to verify URL, database, username, credential source, and transport without saving. The result reports the detected Odoo version and latency.

## Multiple instances and folders

Each entry in `instances` has a unique `id` and a display `name`. Tool calls accept `"instance": "<id or name>"`; omitted values select the active instance. Only one instance is the default active target at a time, but tools can address any active instance by ID or name.

- Set `active: true` on the instance that should answer calls without an explicit `instance`. When multiple instances are active, the first active entry in `instances` is used for calls that omit `instance`.
- Toggling or editing an instance invalidates its cached Odoo client and notifies MCP clients that the tool surface changed.
- Folders are single-level groups stored in `folders`; each instance points to one `folder_id`. Deleting a folder leaves its instances ungrouped.
- Existing configurations without `folders` or `folder_id` load unchanged.

## Common local recipes

### Read-only production and full-access staging

```json
"instances": [
  {
    "id": "prod",
    "name": "Production Odoo",
    "url": "https://erp.acme.example",
    "db": "acme_prod",
    "username": "mcp_readonly",
    "password_env": "ODOO_PROD_PASSWORD",
    "active": true,
    "mode": "read_only"
  },
  {
    "id": "staging",
    "name": "Staging Odoo",
    "url": "https://staging-erp.acme.example",
    "db": "acme_staging",
    "username": "mcp_editor",
    "password_env": "ODOO_STAGING_PASSWORD",
    "active": true,
    "mode": "crud"
  }
]
```

### Capability policy with scoped model rules

```json
"permissions": {
  "allow": ["read", "create", "update", "workflow", "approve"],
  "deny": ["delete"],
  "models": {
    "account.move": {
      "allow": ["read"],
      "deny": ["delete"],
      "fields": { "deny": ["payment_state"] },
      "methods": { "action_cancel": "deny" }
    }
  },
  "operations": {
    "sale_order_confirm": "allow"
  }
}
```

Once `permissions` is present, unmatched requests are denied. See [Permissions and tools](permissions.md) for the full precedence order.

### Query limits and approvals per instance

```json
"query_limits": {
  "max_query_limit": 250,
  "max_response_records": 250
},
"approval_policy": {
  "mode": "required",
  "min_risk": "high"
},
"risk_policy": {
  "models": { "account.move": "critical" },
  "fields": {},
  "bulk": { "medium": 10, "high": 100, "critical": 1000 }
}
```

## Admin workspace security in local mode

- The workspace binds to `127.0.0.1:3333` by default. If that port is occupied, startup retries briefly, then logs a warning and keeps the MCP transports running without the UI.
- Session cookies are `HttpOnly` and `SameSite=Strict`. Changing the admin password rotates the current session and signs out all other sessions.
- In the Profile view you can change the password (12 to 256 characters) and sign out all sessions. The new password is stored as a salted hash in `ui_credentials.json`; delete that file to fall back to `ODOO_MCP_UI_PASSWORD`.
- Only expose `ODOO_MCP_UI_BIND` beyond loopback behind HTTPS, because the session cookie is designed for the local HTTP default.

## Verify the setup

- `GET http://127.0.0.1:3333/health` returns `{"status":"ok","version":"0.13.0"}`.
- `GET http://127.0.0.1:3333/ready` returns `200` once at least one instance is configured and `503` otherwise.
- In your MCP client, call `odoo-list-instances` (does not contact Odoo) and then a read tool such as `odoo-search-read`.

Continue with [MCP clients](clients.md) for client configuration files, or [Troubleshooting](troubleshooting.md) if startup fails.
