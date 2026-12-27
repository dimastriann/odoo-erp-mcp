# MCP clients

The gateway works with any MCP client that can launch a local stdio process or connect to a remote HTTP MCP endpoint.

## Local stdio clients

Use the absolute path to the executable. On Windows include `.exe`; on Linux and macOS point to the binary directly.

```json
{
  "mcpServers": {
    "odoo-mcp": {
      "command": "C:\\odoo-mcp\\odoo-erp-mcp.exe",
      "args": [],
      "env": {}
    }
  }
}
```

- The release binary loads `.env` from the folder containing the executable (or the folder containing the file selected by `ODOO_MCP_CONFIG_PATH`), not from the client's working directory.
- Put `config.json` and `.env` beside the binary so both interactive runs and client launches see the same configuration.
- You can also pass `ODOO_MCP_CONFIG_PATH`, `ODOO_MCP_UI_BIND`, or instance credential variables in the client's `env` block. Do not commit real values to shared client configs.
- The admin workspace starts automatically at `http://127.0.0.1:3333` alongside stdio. If the port is busy, the MCP loop keeps running without it.

### Cursor

1. Open **Cursor Settings → Features → MCP Servers**.
2. Click **+ Add new MCP server**.
3. Set **Name** to `odoo-mcp`, **Type** to `command`, and **Command** to the absolute executable path.

Or create `.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "odoo-mcp": {
      "command": "C:\\odoo-mcp\\odoo-erp-mcp.exe",
      "args": []
    }
  }
}
```

### Claude Desktop / Antigravity

Add the server to `mcp_config.json`:

```json
{
  "mcpServers": {
    "odoo-mcp": {
      "command": "/opt/odoo-mcp/odoo-erp-mcp",
      "args": [],
      "env": {}
    }
  }
}
```

### VS Code (Cline / Claude Dev)

Edit `cline_mcp_settings.json`:

```json
{
  "mcpServers": {
    "odoo-mcp": {
      "command": "C:\\odoo-mcp\\odoo-erp-mcp.exe",
      "args": [],
      "env": {}
    }
  }
}
```

### PyCharm / JetBrains IDEs

Open the plugin's MCP server configuration, add a new **Stdio** server, and set the command to the absolute path of `odoo-erp-mcp`.

## Remote HTTP clients

First configure and enable the gateway as described in [Remote (HTTP) setup](remote.md). The endpoint is `https://<your-host>/mcp` (or `http://127.0.0.1:3334/mcp` for local testing) and requires `Authorization: Bearer <credential>`.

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

=== "OAuth-capable clients"

    Use the remote URL `https://mcp.example.com/mcp` and configure `remote_mcp.oauth` on the gateway. The client obtains a bearer token from your identity provider; the gateway validates issuer, audience, signature, expiry, and scopes.

Client configuration keys and secret interpolation vary by version. Check your client's MCP documentation, never commit real keys, and prefer your client's secret-store or environment interpolation if available.

## Local vs remote

| Aspect | Local stdio | Remote HTTP |
| --- | --- | --- |
| How the client connects | Launches the executable as a child process | Sends JSON-RPC to `POST /mcp` over HTTP |
| Authentication | Process environment and local file permissions | Bearer API key, HS256 JWT, or OAuth 2.1 token |
| Session model | One process per client session | `Mcp-Session-Id` header, session bound to credential |
| Network exposure | None; loopback UI only | Must be behind TLS; non-loopback requires HTTPS |
| Approvals | Inbox, chat approval tools, native elicitation prompts | Inbox or chat approval tools (`approval_required` only) |
| Best for | Single user, desktop assistant | Teams, shared services, hosted agents |

## Verify the client connection

1. Call `odoo-list-instances`. It returns configured instances, folders, active state, and disabled tools without contacting Odoo.
2. Call a read tool such as `odoo-search-read` against the active instance.
3. If a tool is missing from the client's tool list, check whether it is disabled globally in the admin workspace.
4. If a call fails with `PERMISSION_DENIED`, review [Permissions and tools](permissions.md) and the policy explanation in the error message.
5. If a call returns `approval_required`, approve it in the [approval inbox](approvals.md) or from chat with `odoo-approve`.

For client-specific failures, see [Troubleshooting](troubleshooting.md).
