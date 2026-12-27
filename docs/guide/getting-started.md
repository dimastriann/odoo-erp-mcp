# Getting started

This five-minute walkthrough runs the gateway locally over stdio, signs in to the admin workspace, and verifies a connection to Odoo. For production or shared use, continue with [Local (stdio) setup](local.md) or [Remote (HTTP) setup](remote.md).

## 1. Prerequisites

- [Rust and Cargo](https://rustup.rs/) 1.88 or newer (or download a release binary).
- An Odoo instance, version 12 through 19+. Odoo 19+ API-key access requires a key with the `rpc` scope.
- Node.js is only needed for the pagination tests and the documentation screenshot harness, not to run the gateway.

## 2. Get the binary

=== "Build from source"

    ```powershell
    git clone https://github.com/dimastriann/odoo-erp-mcp.git
    cd odoo-erp-mcp
    cargo build --release
    ```

    The binary is written to `target\release\odoo-erp-mcp.exe` on Windows or `target/release/odoo-erp-mcp` on Linux and macOS.

=== "Download a release"

    Download the archive for your platform from [GitHub Releases](https://github.com/dimastriann/odoo-erp-mcp/releases) and place the executable in a dedicated folder.

## 3. Create the configuration

In the project root (for `cargo run`) or next to the release executable, create `config.json` and `.env`:

```json title="config.json"
{
  "global_settings": {
    "default_mode": "read_only"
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
      "rpc_transport": "auto",
      "mode": "inherit"
    }
  ],
  "prompts": []
}
```

```dotenv title=".env"
ODOO_PRODUCTION_PASSWORD=replace-with-your-odoo-password-or-api-key
ODOO_MCP_UI_USERNAME=admin
ODOO_MCP_UI_PASSWORD=replace-with-a-long-admin-password
```

- `password_env` stores only the name of an environment variable. The value is resolved at startup and never written back to `config.json`.
- Omitting any referenced variable makes startup fail with a clear error.
- `rpc_transport: "auto"` detects the Odoo version and selects JSON-2 for Odoo 19+ or JSON-RPC otherwise.

## 4. Run the gateway

=== "PowerShell"

    ```powershell
    $env:ODOO_MCP_UI_USERNAME = "admin"
    $env:ODOO_MCP_UI_PASSWORD = "replace-with-a-long-admin-password"
    cargo run
    ```

=== "Bash"

    ```bash
    export ODOO_MCP_UI_USERNAME=admin
    export ODOO_MCP_UI_PASSWORD='replace-with-a-long-admin-password'
    cargo run
    ```

The process serves MCP over stdio (stdout/stderr are reserved for the protocol and logs) and starts the admin workspace at `http://127.0.0.1:3333`.

## 5. Sign in to the admin workspace

Open `http://127.0.0.1:3333` and sign in with `ODOO_MCP_UI_USERNAME` / `ODOO_MCP_UI_PASSWORD`. From the workspace you can:

- Add or edit Odoo instances and test connections.
- Group instances into folders, enable or disable tools, and manage prompts.
- Review pending approvals and change the administrator password.

If `ODOO_MCP_UI_PASSWORD` is omitted, a one-time password is generated and printed to stderr at startup.

![Odoo MCP admin login screen](../assets/screenshots/login.png)

## 6. Connect your MCP client

Point your client at the executable using the examples in [MCP clients](clients.md). For a local stdio client, the minimal configuration is:

```json
{
  "mcpServers": {
    "odoo-mcp": {
      "command": "C:\\path\\to\\odoo-erp-mcp.exe",
      "args": [],
      "env": {}
    }
  }
}
```

The release binary reads `.env` from the folder that contains the executable (or from the folder containing the file selected by `ODOO_MCP_CONFIG_PATH`), regardless of the client's working directory.

## 7. Verify a tool call

Ask your assistant to call `odoo-list-instances`, then a read-only query such as:

```json
{
  "name": "odoo-search-read",
  "arguments": {
    "instance": "Production Odoo",
    "model": "res.partner",
    "domain": [["is_company", "=", true]],
    "fields": ["name", "email"],
    "limit": 5
  }
}
```

`odoo-list-instances` works without contacting Odoo and confirms the active instance, folder, mode, and tool availability. A read tool proves credentials, transport, and policy end to end.

## Next steps

- Harden the local setup in [Local (stdio) setup](local.md).
- Learn the workspace views in [Web admin workspace](web-ui.md).
- Scope access with [Permissions and tools](permissions.md) and [Approvals](approvals.md).
- Expose the server to other machines in [Remote (HTTP) setup](remote.md).
