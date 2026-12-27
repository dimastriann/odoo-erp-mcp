# Changelog

All notable changes to this project are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.13.0] - 2026-12-27

### Added

- Persistent Web UI admin password storage: `POST /api/profile/password`
  stores a salted hash in `ui_credentials.json`, rotates the current session,
  and signs out other sessions; deleting the file reverts to
  `ODOO_MCP_UI_PASSWORD`.
- Profile APIs `/api/profile` and `DELETE /api/profile/sessions` for identity,
  credential source, UI bind address, active session count, and signing out all
  sessions.
- Redesigned admin workspace with overview, instances, folders, tool surface,
  AI prompts, approvals, and profile views, plus a collapsible desktop sidebar
  and mobile navigation drawer.
- Profile view with password strength feedback, show/hide controls, session
  security details, workspace access summary, and sign-out-all action.
- Polished instance form with segmented credential and authorization controls,
  capability allow/deny chips, folded tool override and scoped policy editors,
  test status banners, and inline validation.
- Custom keyboard-accessible dropdowns for every selection, including filters,
  pagination, folders, RPC transport, and tool capabilities, replacing native
  HTML select elements.

### Changed

- Unified responsive layouts, light/dark themes, and dashboard summaries on the
  revised design tokens and component styles.
- Global default access mode updates optimistically and rolls back on failure.
- Added focused workspace tests and refreshed README documentation for the
  redesigned UI.

### Fixed

- Prevented stale unauthenticated session probes from signing out a freshly
  authenticated workspace.
- Kept custom dropdown Escape handling inside the instance modal from closing
  the modal itself.

### Security

- Persisted admin passwords use a per-password salt with iterative SHA-256,
  are never returned by the API, and rotate all UI session state on change.

## [0.12.0] - 2026-12-27

### Added

- Per-instance `approval_policy` (`mode`, `min_risk`) and `risk_policy`
  configuration, with `approval_bypassed` audit events when an instance
  disables the approval gate.
- Chat approval tools `odoo-list-approvals`, `odoo-approve`, and `odoo-reject`
  plus the default-deny `approve` capability.
- Stdio MCP `elicitation/create` approval prompts for clients advertising the
  elicitation capability; accepting approves and retries the mutation once,
  declining rejects it, and cancelling leaves it pending.
- Approval inbox details showing requester, risk level and reason, record
  targets, and redacted operation values; legacy approval records remain
  loadable.
- SQLite-backed approval storage (`approvals.db`) with one-time automatic
  migration of legacy `approvals.json` files.
- Web UI **Test connection** actions in the instance form and beside each saved
  instance's Enable/Active action.
- Curated `purchase_order_cancel` workflow (`purchase.order.button_cancel`).
- Typed `VERIFICATION_FAILED` error code for post-execution verification
  failures.

### Changed

- High-risk retries reuse or consume the matching approved request once, even
  when the client omits `approval_id`, and return explicit retry instructions.
- Update verification compares Odoo read-back values semantically (many2one
  `[id, name]` shapes, dates, floats, empty values, x2many ids/commands) and
  marks unsupported command comparisons as partial.
- Remote MCP binds approval ownership and decisions to the authenticated
  principal subject rather than `_meta.actor` claims.
- Web UI startup retries a busy port briefly, then logs a warning and keeps MCP
  transports running without the UI.
- Approval and audit metadata remain backward compatible through defaulted
  fields.

### Fixed

- Prevented repeated approval prompts after an approved request was never
  consumed, and expired approved requests at their TTL.
- Fixed false-positive delete verification on Odoo 16 where `read(["id"])`
  returns stubs for missing records.
- Fixed update verification false failures for normalized Odoo field values and
  clarified that executed-but-unverified mutations must not be blindly retried.
- Fixed a workflow registry Clippy assertion.

### Security

- Enforced actor ownership on chat approval tools, kept the `approve`
  capability default-deny, and recorded authenticated approver identity in audit
  events.

## [0.11.0] - 2026-12-02

### Added

- OAuth 2.1 resource-server validation with issuer, audience, JWKS, and asymmetric JWT checks.
- Remote RBAC roles with principal and API-key subject mapping.
- Tenant and instance scoping with tenant secret allowlists, tenant-tagged audit/approvals, and cross-tenant isolation tests.
- Kubernetes manifests with namespace, PVC, ConfigMap, Deployment, Service, and Ingress.
- Typed natural-language query intent schema with domain, field, metric, and limit validation.
- `odoo-plan-query` for resolving models, fields, relationship paths, domains, explanations, and cost estimates into read-only plans, with evaluation cases for common queries.

### Fixed

- Instance settings now accept the UI's `jsonrpc` and `json2` transport values instead of rejecting non-auto transports on save.

## [0.10.0] - 2026-11-22

### Added

- Production Dockerfile, Compose deployment, configurable `ODOO_MCP_CONFIG_PATH`, and reverse-proxy/TLS documentation.
- Optional HTTP JSON-RPC remote MCP transport (`POST /mcp`), disabled by
  default, with HTTPS enforcement for non-loopback binds and hashed Bearer
  API-key authentication backed by environment variables, with support for
  key rotation, per-key request rate limits, configurable request-body limits,
  principal-bound session management, and HS256 JWT validation.
- Protected aggregation (`odoo-aggregate`) with typed metrics, typed
  group-by expressions, and optional company context. Business reports resolve
  the selected company's currency when a company is supplied.
- Curated business reports for sales, inventory, CRM, accounting, and
  purchasing, including inactive customers, stock levels, pending deliveries,
  lead conversion, activities, overdue invoices, cash flow, and supplier
  analysis.
  These reports still require live Odoo validation before they are considered
  stable.

### Changed

- Raised the minimum supported Rust version to 1.88.
- Extracted a transport-independent MCP core so future remote transports reuse
  the same request handling and session identity.

## [0.9.0] - 2026-11-14

### Added

- Versioned, hash-chained audit events for policy decisions, disabled tools,
  approvals, execution attempts, and tool outcomes.
- Durable local audit storage with retention, secret redaction, authorized
  query/export endpoints, and `audit.log.jsonl` persistence.
- Structured JSON request logs, request/error and tool counters, RPC latency
  and retry metrics, and `/health`, `/ready`, and `/api/metrics` endpoints.
- `odoo-preview` for non-mutating create/update/delete previews, plus audit
  events for previews, verification results, and tool spans with request IDs.
- Typed model schema tools (`odoo-get-model-schema`, relations, enum values,
  required fields, relation-path search) with a per-instance TTL metadata cache.
- Curated `odoo-workflow` actions for sales confirmation, invoice posting, stock
  validation, purchase confirmation, cancellation, and chatter messages, with
  method-specific argument validation, policy checks, and approval gating.
- `odoo-explain-relation`, deduplicated concurrent metadata cache misses, and
  metadata cache hit/miss/invalidation metrics.

## [0.8.0] — 2026-10-28

### Added

- Durable approval requests for high-risk mutations, a single-use approval
  workflow, and an approval inbox with approve/reject controls.
- Odoo 19/20 JSON-2 bearer transport alongside the JSON-RPC compatibility
  fallback, with automatic version detection and per-instance selection.
- New tools for model discovery, access checks, onchange evaluation, name
  search, view metadata, report discovery/rendering, and batch mutations.
- Allowlisted Odoo context propagation with size and key limits.
- Global and per-instance tool enablement with `TOOL_DISABLED` responses.
- Live MCP `tools/list_changed` notifications, configuration revisions, and
  Odoo client cache invalidation without restarting the server.
- Single-level instance folders persisted in `config.json`.
- Admin list pagination with 20/50/100/1000 page sizes.
- Ordered search results and paginated `odoo-read-group` output.
- Configurable report size limit via `max_report_bytes`.

### Changed

- High-risk mutations now return `approval_required` instead of executing
  until an administrator approves the exact payload.
- `tools/list` omits globally disabled tools and advertises
  `listChanged: true`.
- Tool responses include `_meta.configRevision` for freshness detection.
- `config.example.json` documents the new transport, folder, approval, batch,
  context, and tool-enablement fields.

### Fixed

- Cached Odoo clients are invalidated when an instance is edited, deleted, or
  toggled active.

## [0.7.0] — 2026-09-18

### Added

- Safe mutation lifecycle modules for typed operations, previews, approvals, idempotency, and post-action verification.
- Durable approval and idempotency schemas with actor, instance, payload, expiration, replay, and concurrency safeguards.
- Runtime idempotency replay protection and post-action verification for create, update, copy, and delete mutations.
- Administrative approval inbox UI contract and lifecycle verification result reporting.

### Notes

- Approval request creation and human approval transport remain the final integration hardening item before high-risk mutations can be enforced end-to-end.

## [0.6.0] — 2026-09-08

### Added

- Added typed request context with correlation IDs and distinct client, agent,
  actor, trust-source, and selected-instance identities.
- Added redacted Odoo credential types and an environment-backed secret
  provider configured through `password_env`.
- Added typed read, create, update, delete, workflow, financial, and
  administrative capabilities with explicit allow and deny decisions.
- Added instance, model, operation, field, and method policy scopes with
  deterministic precedence and default-deny behavior.
- Added explanatory authorization denials and compatibility-policy regression
  coverage.
- Added Web UI controls for credential sources, instance capabilities, scoped
  policies, default-deny guidance, and policy validation.

### Changed

- Authorization now evaluates typed capabilities and request targets instead
  of depending only on MCP tool names.
- New `permissions` configurations fail closed when no rule matches.
- Odoo passwords and API keys are redacted from debug output, generic
  serialization, Web UI responses, and policy errors.
- Environment-backed credential values are resolved at startup and are never
  persisted into `config.json`.

### Fixed

- Prevented environment-resolved credentials from being written back as
  plaintext configuration values.
- Prevented unsafe credential-source changes from silently persisting a
  previously resolved environment secret as an inline credential.
- Added local configuration permission warnings and secret-redaction canary
  tests across storage and browser response boundaries.

### Compatibility notes

- Existing `0.5.0` configurations using `crud`, `read_only`, `allowed_tools`,
  or inline `password` values remain supported.
- Inline credentials now emit a migration warning; `password_env` is the
  recommended configuration.
- Legacy access settings continue to apply when `permissions` is absent. Once
  `permissions` is present, it takes precedence and unmatched requests are
  denied.
- No MCP tools were removed or renamed.

## [0.5.0] — 2026-09-06

### Added

- Added consistent pagination to search and search-read results, including
  optional total counts through `include_total`.
- Added configurable global and per-instance limits for query size, requested
  fields, read IDs, domain depth, domain terms, membership values, and response
  record counts.
- Added typed Odoo domain parsing with explicit logical operators and a safe
  comparison-operator allowlist.
- Added security regression coverage proving malformed and excessive domains
  are rejected before any Odoo RPC call.

### Changed

- Applied a safe default limit to search operations when callers omit `limit`.
- Standardized paginated responses with `items`, `offset`, `limit`, and
  `has_more` metadata.
- Enforced logical operator arity and bounded `in` and 
ot in` operands.
- Exposed query-protection settings in the administration UI while preserving
  valid custom settings during configuration updates.

### Fixed

- Prevented malformed flat domains and unsupported operators from reaching
  Odoo and returning server-side tracebacks.
- Stabilized retry timeout fixtures under local scheduler contention.

### Compatibility notes

- Existing `0.4.0` configuration files remain compatible; query-protection
  settings use secure defaults when absent.
- No MCP tools were removed or renamed.
- Search and search-read success payloads now use the documented pagination
  envelope instead of returning an unwrapped array.

## [0.4.0] — 2026-09-03

### Added

- Added structured MCP error responses with stable machine-readable codes and
  retryability metadata.
- Added configurable Odoo connection and request timeouts.
- Added a configurable response-body size limit with bounded streaming.
- Added conservative automatic retries for proven-safe read-only operations
  using capped exponential backoff with jitter.
- Added sanitized retry events that can feed logging and metrics observers.
- Added regression coverage for authentication, HTTP failures, malformed
  responses, timeouts, retry exhaustion, eventual recovery, and mutation safety.

### Changed

- Classified configuration, authentication, authorization, Odoo business,
  transport, timeout, protocol, and internal failures with typed errors.
- Assigned a unique identifier to every JSON-RPC request attempt.
- Validated HTTP status and JSON-RPC response envelopes before returning data.
- Organized MCP transport, Odoo integration, and tool implementation into
  dedicated `mcp`, `odoo`, and `tools` modules.

### Fixed

- Prevented Odoo traceback, context, endpoint, and credential details from
  leaking through MCP error responses.
- Preserved transport and protocol categories instead of reporting every client
  construction failure as an authentication error.
- Preserved custom timeout settings when changing the global mode in the Web UI.
- Ensured mutation and authentication requests are never retried automatically.

### Compatibility notes

- Existing `0.3.1` configuration files remain compatible; new RPC settings use
  backward-compatible defaults when absent.
- No MCP tools were removed or renamed.
- Error responses now include structured error metadata in addition to readable
  MCP error content.

## [0.3.1] — 2026-09-01

This is the first tagged release after `v0.2.0`. The internal `0.3.0` version
was not published as a Git tag, so this entry also includes its unreleased
changes.

### Added

- Added a protected Web administration UI for managing Odoo instances,
  permissions, and prompts.
- Added CI checks for formatting, Clippy, tests, and debug/release builds.
- Added reusable multi-instance and mock Odoo JSON-RPC test infrastructure.
- Added contract tests for all existing MCP tools.
- Added an implementation roadmap covering production safety through optional
  agent capabilities.
- Declared Rust 1.85 as the minimum supported toolchain.

### Changed

- Split MCP tool declarations, arguments, execution, and results into focused
  modules.
- Replaced free-form tool dispatch with typed tool names.
- Added typed deserialization for read and write tool arguments.
- Consolidated successful tool-result serialization.
- Standardized repository formatting and line-ending rules.

### Fixed

- MCP initialization now reports the Cargo package version instead of a stale
  hard-coded version.
- Odoo domain schemas now describe nested filter clauses explicitly.
- Flat Odoo filters such as `["name", "=", "S00027"]` are rejected locally
  with a corrective example before reaching Odoo.
- Existing strict-Clippy violations in permission evaluation were resolved.

### Compatibility notes

- Existing `0.3.0` configuration files remain compatible with `0.3.1`.
- Tool argument validation is stricter: record IDs must be integers, write
  values must be JSON objects, and domain filters must use nested clauses.
- No MCP tools were removed or renamed.

[0.13.0]: https://github.com/dimastriann/odoo-erp-mcp/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/dimastriann/odoo-erp-mcp/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/dimastriann/odoo-erp-mcp/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/dimastriann/odoo-erp-mcp/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/dimastriann/odoo-erp-mcp/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/dimastriann/odoo-erp-mcp/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/dimastriann/odoo-erp-mcp/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/dimastriann/odoo-erp-mcp/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/dimastriann/odoo-erp-mcp/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/dimastriann/odoo-erp-mcp/compare/v0.3.1...v0.4.0
[0.3.1]: https://github.com/dimastriann/odoo-erp-mcp/compare/v0.2.0...v0.3.1
