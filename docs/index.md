# Odoo ERP MCP

A secure, high-performance Model Context Protocol (MCP) gateway for Odoo ERP, written in Rust. It lets AI assistants inspect, query, and safely mutate Odoo data across multiple instances while keeping credentials, policy decisions, and high-risk writes under explicit human control.

![Odoo MCP admin workspace overview with instances, approval inbox, and tool surface](assets/screenshots/overview-dark.png)

## What you get

- **Complete Odoo tool surface** — CRUD, search, aggregation, metadata and relation discovery, reports, curated business workflows, typed query planning, and batch mutations across 39 MCP tools.
- **Multi-instance and folders** — keep production, staging, and sandbox Odoo databases available at the same time, and address them by ID or name on every tool call.
- **Default-deny capability policy** — scope access by capability, model, operation, field, or method, with a defensive query-protection layer that rejects malformed or oversized requests before they reach Odoo.
- **Approval-gated mutations** — high-risk writes pause for review in the admin workspace, from chat with approval tools, or through native MCP elicitation prompts on stdio.
- **Local and remote transport** — run locally over stdio, or expose `POST /mcp` behind TLS with API keys, HS256 JWTs, OAuth 2.1 resource-server validation, RBAC, and tenant scoping.
- **Admin workspace** — a responsive dark/light web console at `http://localhost:3333` for connections, folders, tool enablement, approvals, and administrator sessions.
- **Auditability** — hash-chained `audit.log.jsonl`, SQLite-backed approvals, structured stderr logs, and `/health`, `/ready`, and `/api/metrics` endpoints.
- **Odoo 12 through 19+** — JSON-RPC fallback plus Odoo 19+ JSON-2 bearer API-key transport with automatic version detection.

## Choose your path

<div class="grid cards" markdown>

-   **New here?** Start with the [Getting started](guide/getting-started.md) walkthrough: configure one instance, run the gateway, and call your first tool in about five minutes.
-   **Running locally?** Follow [Local (stdio) setup](guide/local.md) for config files, environment variables, credentials, transports, and verification.
-   **Exposing to a team or network?** Follow [Remote (HTTP) setup](guide/remote.md) for API keys, JWT/OAuth, RBAC, tenants, reverse proxies, and a curl smoke test.
-   **Managing instances?** Tour the [Web admin workspace](guide/web-ui.md) with current screenshots, then configure [instances and folders](guide/instances.md).
-   **Locking it down?** Read [Permissions and tools](guide/permissions.md), [Approvals](guide/approvals.md), and the [authorization reference](technical/authorization.md).
-   **Integrating an AI client?** Copy ready examples from [MCP clients](guide/clients.md) for Cursor, Claude Desktop, VS Code, and JetBrains.
-   **Contributing or deploying?** Use the [technical reference](technical/index.md), [deployment guide](technical/deployment.md), and [development guide](technical/development.md).

</div>

## Platform facts

| Item | Value |
| --- | --- |
| Runtime | Rust 1.88 or newer, Tokio, Axum, Reqwest, SQLite via `rusqlite` |
| MCP protocol | `2025-11-25`; stdio and JSON-RPC over HTTP |
| Odoo support | Odoo 12 to 19+, including JSON-2 bearer API keys for Odoo 19/20 |
| Transports | `auto`, `jsonrpc`, `json2` per instance |
| Credentials | Environment variable references (`password_env`) recommended; inline secrets legacy only |
| Admin UI | `http://127.0.0.1:3333` by default; dark and light themes; mobile navigation |
| Observability | `audit.log.jsonl`, `approvals.db`, `/health`, `/ready`, `/api/metrics`, structured stderr logs |
| License | MIT |

!!! info "About the screenshots"
    All admin screenshots on this site are captured from the real frontend files in `src/views` by `tools/screenshots/capture.mjs`, which mocks the admin API with fictional demo data. No live Odoo instance or real credential is required. See [Development and docs](technical/development.md#regenerating-admin-screenshots) to refresh them.

## Project links

- [Source code](https://github.com/dimastriann/odoo-erp-mcp)
- [Releases and downloads](https://github.com/dimastriann/odoo-erp-mcp/releases)
- [Changelog](https://github.com/dimastriann/odoo-erp-mcp/blob/main/CHANGELOG.md)
- [Roadmap](https://github.com/dimastriann/odoo-erp-mcp/blob/main/ROADMAP.md)
- [License](https://github.com/dimastriann/odoo-erp-mcp/blob/main/LICENSE)
