# Odoo ERP MCP Server (Rust)

A secure, high-performance Model Context Protocol (MCP) gateway for Odoo ERP. It lets AI assistants inspect, query, and safely mutate Odoo data across multiple instances while keeping credentials, policy decisions, and high-risk writes under explicit human control.

[![Release](https://img.shields.io/github/v/release/dimastriann/odoo-erp-mcp?style=flat-square)](https://github.com/dimastriann/odoo-erp-mcp/releases)
[![Docs](https://img.shields.io/badge/docs-dimastriann.github.io%2Fodoo--erp--mcp-7c5cff?style=flat-square)](https://dimastriann.github.io/odoo-erp-mcp/)
[![License](https://img.shields.io/github/license/dimastriann/odoo-erp-mcp?style=flat-square)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-blue?style=flat-square)](#deployment)

![Odoo MCP admin workspace overview with instances, approval inbox, and tool surface](docs/assets/screenshots/overview-dark.png)

## Documentation

Full user guide and technical reference: **[dimastriann.github.io/odoo-erp-mcp](https://dimastriann.github.io/odoo-erp-mcp/)**

- **User guide:** [Getting started](https://dimastriann.github.io/odoo-erp-mcp/guide/getting-started/) · [Local (stdio) setup](https://dimastriann.github.io/odoo-erp-mcp/guide/local/) · [Remote (HTTP) setup](https://dimastriann.github.io/odoo-erp-mcp/guide/remote/) · [Web admin workspace](https://dimastriann.github.io/odoo-erp-mcp/guide/web-ui/) · [Instances and folders](https://dimastriann.github.io/odoo-erp-mcp/guide/instances/) · [Permissions and tools](https://dimastriann.github.io/odoo-erp-mcp/guide/permissions/) · [Approvals](https://dimastriann.github.io/odoo-erp-mcp/guide/approvals/) · [MCP clients](https://dimastriann.github.io/odoo-erp-mcp/guide/clients/) · [Troubleshooting](https://dimastriann.github.io/odoo-erp-mcp/guide/troubleshooting/)
- **Technical reference:** [Architecture](https://dimastriann.github.io/odoo-erp-mcp/technical/architecture/) · [Configuration](https://dimastriann.github.io/odoo-erp-mcp/technical/configuration/) · [Tool catalog](https://dimastriann.github.io/odoo-erp-mcp/technical/tool-catalog/) · [Authorization](https://dimastriann.github.io/odoo-erp-mcp/technical/authorization/) · [Mutation lifecycle](https://dimastriann.github.io/odoo-erp-mcp/technical/mutation-lifecycle/) · [Secrets](https://dimastriann.github.io/odoo-erp-mcp/technical/secrets/) · [Audit and observability](https://dimastriann.github.io/odoo-erp-mcp/technical/audit-observability/) · [Odoo compatibility](https://dimastriann.github.io/odoo-erp-mcp/technical/odoo-compatibility/) · [Remote MCP and identity](https://dimastriann.github.io/odoo-erp-mcp/technical/remote-mcp/) · [Deployment](https://dimastriann.github.io/odoo-erp-mcp/technical/deployment/) · [Development](https://dimastriann.github.io/odoo-erp-mcp/technical/development/)
- **Project:** [Changelog](CHANGELOG.md) · [Roadmap](ROADMAP.md) · [Releases](https://github.com/dimastriann/odoo-erp-mcp/releases) · [License](LICENSE)

## Features

- **39 MCP tools** for CRUD, search, counts, `read_group` aggregation, metadata and relation discovery, reports, curated business workflows, typed query planning, batch mutations, and approvals.
- **Multi-instance and folders** with per-call instance selection by ID or name, live `tools/list_changed` notifications, and per-instance tool overrides.
- **Default-deny capability policy** scoped by capability, model, operation, field, and method, with legacy `crud`/`read_only` compatibility and a defensive query-protection layer.
- **Approval-gated mutations** with risk assessment, SQLite-backed approval inbox, chat approval tools, native MCP elicitation prompts on stdio, idempotency keys, and post-action verification.
- **Local and remote transports**: stdio for desktop clients; opt-in `POST /mcp` JSON-RPC over HTTP with API keys (hashed and rotatable), HS256 JWTs, OAuth 2.1 resource-server validation, RBAC roles, and tenant/instance scoping.
- **Web admin workspace** at `http://127.0.0.1:3333` with overview, instances, folders, tool surface, approvals, profile password management, dark/light themes, and mobile navigation.
- **Odoo 12 to 19+** with JSON-RPC fallback and JSON-2 bearer API-key transport with automatic version detection.
- **Auditable and observable**: hash-chained `audit.log.jsonl`, structured stderr logs, `/health`, `/ready`, and `/api/metrics`.
- **Protocol version 2025-11-25**.

## Screenshots

All screenshots use fictional demo data captured from the real admin frontend by `tools/screenshots/capture.mjs`.

| Workspace overview | Approval inbox |
| --- | --- |
| ![Admin workspace overview](docs/assets/screenshots/overview-dark.png) | ![Approval inbox](docs/assets/screenshots/approvals.png) |

| Instance connection and policy | Workspace in light theme |
| --- | --- |
| ![Instance form with capability policy](docs/assets/screenshots/instance-policy.png) | ![Admin workspace in light theme](docs/assets/screenshots/overview-light.png) |

## Quick start (local stdio)

Prerequisites: [Rust & Cargo](https://rustup.rs/) 1.88+ (or a release binary) and an Odoo instance (v12 to v19+).

1. Create `config.json` beside the binary (or in the repository root for `cargo run`):

    ```json
    {
      "global_settings": { "default_mode": "read_only" },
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

2. Create `.env` beside `config.json` (recommended credential handling):

    ```dotenv
    ODOO_PRODUCTION_PASSWORD=replace-with-odoo-password-or-api-key
    ODOO_MCP_UI_USERNAME=admin
    ODOO_MCP_UI_PASSWORD=replace-with-a-long-admin-password
    ```

3. Run:

    ```powershell
    $env:ODOO_MCP_UI_USERNAME = "admin"
    $env:ODOO_MCP_UI_PASSWORD = "replace-with-a-long-admin-password"
    cargo run
    ```

    ```bash
    export ODOO_MCP_UI_USERNAME=admin
    export ODOO_MCP_UI_PASSWORD='replace-with-a-long-admin-password'
    cargo run
    ```

4. Open `http://127.0.0.1:3333`, sign in, and manage instances, permissions, tools, prompts, and approvals. If `ODOO_MCP_UI_PASSWORD` is omitted, a one-time password is printed to stderr at startup.
5. Point your MCP client at the executable, for example:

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

See [Local (stdio) setup](https://dimastriann.github.io/odoo-erp-mcp/guide/local/) for transports, credentials, multi-instance recipes, and verification, and [MCP clients](https://dimastriann.github.io/odoo-erp-mcp/guide/clients/) for Cursor, Claude Desktop, VS Code, and JetBrains.

## Remote MCP

Remote MCP is disabled by default. Enable it explicitly in `global_settings.remote_mcp`:

```json
"remote_mcp": {
  "enabled": true,
  "bind_address": "127.0.0.1:3334",
  "api_key_envs": ["ODOO_MCP_REMOTE_API_KEY"],
  "rate_limit_per_minute": 120,
  "max_request_bytes": 1048576,
  "max_sessions": 256,
  "session_ttl_secs": 3600
}
```

The server then exposes `POST /mcp` as JSON-RPC over HTTP. Requests require `Authorization: Bearer <credential>` (API key, HS256 JWT, or OAuth 2.1 token) and later requests also require the `Mcp-Session-Id` returned by `initialize`. Non-loopback binds require HTTPS or a reverse proxy that overwrites `X-Forwarded-Proto: https`. Never expose the port directly; see [Remote (HTTP) setup](https://dimastriann.github.io/odoo-erp-mcp/guide/remote/) for RBAC, tenants, reverse proxy examples, client configuration, and a curl smoke test.

## Deployment

- **Binaries:** download from [Releases](https://github.com/dimastriann/odoo-erp-mcp/releases) or run `cargo build --release`.
- **Docker:** `Dockerfile` and `docker-compose.yml` run as a non-root user with a read-only root filesystem; `/data` holds configuration and runtime state.
- **Kubernetes:** manifests in [`deploy/k8s`](deploy/k8s) include namespace, PVC, ConfigMap, Secret example, Deployment, Service, and an nginx Ingress for `/mcp`.

Full instructions, TLS proxy examples, and backup/recovery notes: [Deployment](https://dimastriann.github.io/odoo-erp-mcp/technical/deployment/).

## Development

Quality gate before every commit:

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo check --all-targets --all-features
cargo build --all-targets --all-features
node --test src/views/pagination.test.js
```

Documentation is built with [Zensical](https://zensical.org) from `docs/`:

```powershell
uvx --with-requirements requirements-docs.txt zensical serve
uvx --with-requirements requirements-docs.txt zensical build --clean --strict
```

Regenerate admin screenshots after UI changes:

```powershell
npm --prefix tools/screenshots install
npm --prefix tools/screenshots exec playwright install chromium
node tools/screenshots/capture.mjs
```

See [Development and docs](https://dimastriann.github.io/odoo-erp-mcp/technical/development/) for source layout, testing approach, docs maintenance rules, and screenshot harness details.

## Tech stack

- **Rust** with Tokio (async runtime), Axum (admin workspace and HTTP MCP transport), Reqwest (Odoo RPC), Serde (JSON), and rusqlite (approval storage).
- **Vue 3** (single-page admin workspace) with a small dependency-free pagination helper.
- **Zensical** for documentation, deployed to GitHub Pages.

## License

MIT. See [LICENSE](LICENSE).
