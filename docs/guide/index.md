# User guide

This guide is task-oriented. It covers installing and running the gateway, connecting Odoo instances, using the admin workspace, controlling access, handling approvals, and wiring the server into MCP clients.

## Where to start

| Goal | Read |
| --- | --- |
| Run the gateway on your own machine in a few minutes | [Getting started](getting-started.md) |
| Understand config files, environment variables, credentials, transports, and verification for a local stdio setup | [Local (stdio) setup](local.md) |
| Publish `POST /mcp` securely with API keys, JWT/OAuth, RBAC, tenants, and TLS | [Remote (HTTP) setup](remote.md) |
| Tour the admin workspace and manage password and sessions | [Web admin workspace](web-ui.md) |
| Add, edit, test, and organize Odoo instances | [Instances and folders](instances.md) |
| Decide which capabilities and tools each instance can use | [Permissions and tools](permissions.md) |
| Review, approve, reject, or bypass high-risk mutations | [Approvals](approvals.md) |
| Connect Cursor, Claude Desktop, VS Code, JetBrains, or another MCP client | [MCP clients](clients.md) |
| Diagnose login, connection, permission, approval, and remote-transport errors | [Troubleshooting](troubleshooting.md) |

## How the pieces fit together

```mermaid
flowchart LR
    AI["AI assistant"] --> Client["MCP client"]
    Client -->|"stdio (local)"| Core["MCP core"]
    Client -->|"HTTPS POST /mcp (remote)"| HTTP["Remote transport"]
    HTTP --> Core
    Core --> Policy["Capability policy and risk checks"]
    Policy -->|"approved"| Odoo["Odoo instance"]
    Policy -->|"high risk"| Approval["Approval inbox / chat approval"]
    Approval -->|"approved"| Odoo
    Admin["Admin workspace :3333"] -->|"live config edits"| Core
    Core --> State["config.json, approvals.db, audit.log.jsonl"]
```

- The **MCP core** handles initialization, tool listing, and tool calls identically for stdio and HTTP.
- The **admin workspace** edits `config.json` live and notifies connected MCP clients with `tools/list_changed`.
- Every call runs through **authorization and query-protection checks** before any Odoo RPC is made.
- Mutations pass through the **mutation lifecycle**: preview, risk assessment, approval when required, idempotency, execution, and post-action verification.

For implementation details, continue to the [technical reference](../technical/index.md).
