# Technical reference

This section documents the implementation contracts behind the gateway: configuration keys, authorization precedence, mutation lifecycle, secret handling, audit format, Odoo transport compatibility, remote identity, deployment, and development workflow.

The canonical sources of truth in the repository are:

- `src/config.rs` for configuration structures, defaults, and validation.
- `src/tools/catalog.rs` for tool definitions and capability mapping.
- `src/error.rs` for structured error codes.
- `config.example.json` for a complete configuration template.

Use the pages here as a guide, and update them whenever those sources change.

## Reference map

| Topic | Page |
| --- | --- |
| Process model, modules, request pipeline, transports | [Architecture](architecture.md) |
| Every `config.json` key, default, and validation rule | [Configuration reference](configuration.md) |
| All 39 MCP tools and common arguments | [Tool catalog](tool-catalog.md) |
| Capability policy precedence, query protection, legacy mapping | [Authorization](authorization.md) |
| Preview, risk, approvals, idempotency, verification, batches | [Mutation lifecycle](mutation-lifecycle.md) |
| Credential references, redaction, UI password hashing, sessions | [Secrets and credentials](secrets.md) |
| Audit chain, retention, metrics, logs, endpoints | [Audit and observability](audit-observability.md) |
| Odoo versions, JSON-RPC vs JSON-2, retries, error codes | [Odoo compatibility](odoo-compatibility.md) |
| HTTP transport internals, API keys, JWT/OAuth, RBAC, tenants | [Remote MCP and identity](remote-mcp.md) |
| Binaries, Docker, Kubernetes, TLS proxies, backups | [Deployment](deployment.md) |
| Quality gate, tests, Zensical docs, screenshot harness | [Development and docs](development.md) |

## Invariants

- **Default deny:** once a capability policy exists, unmatched requests are rejected.
- **Centralized boundaries:** RPC transport, policy decisions, secret handling, and mutation lifecycle live in dedicated modules.
- **Typed errors:** callers receive stable codes with a retryability flag; internal details and secrets never leak.
- **Redaction:** credentials are redacted from logs, serialized configuration, admin API responses, audit details, and approval summaries.
- **No silent mutation:** high-risk writes are gated by approval unless an instance explicitly disables the gate, and every bypass is audited.
- **Bounded input:** domains, field lists, record ID lists, context maps, batches, report bodies, and response sizes are limited before or during RPC.
