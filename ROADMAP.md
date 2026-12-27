# Odoo ERP MCP — Implementation Roadmap

This document is the canonical plan for evolving `odoo-erp-mcp` from an MCP
CRUD server into a secure, reliable, semantics-aware Odoo gateway for AI agents.
It is organized by technical dependency, risk reduction, and atomic delivery.

## Status and usage

- `[ ]` Not started
- `[~]` In progress
- `[x]` Completed and verified
- `[-]` Deferred or no longer required

When an item is completed:

1. Meet its acceptance criteria.
2. Run all relevant quality gates.
3. Create an atomic commit.
4. Mark it `[x]` and optionally record the commit SHA.
5. Record important architectural decisions in the Decision Log.

## Delivery principles

Every commit must have one clear purpose, be independently reviewable, include
tests for new behavior, and leave the project buildable. Do not combine unrelated
refactoring, features, UI work, or documentation. Preserve backward compatibility
or provide an explicit migration path.

The target of at least five commits per active day is a delivery cadence, not a
reason to create empty, WIP, incomplete, or artificially fragmented commits.

### Quality gate

Run before every commit:

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo check --all-targets --all-features
```

Add integration, migration, security-regression, UI, and dependency checks when
relevant to the change.

## Priority order

| Priority | Focus |
|---|---|
| P0-A | Baseline engineering and testability |
| P0-B | Structured errors, RPC reliability, and safe read-only operation |
| P0-C | Identity, secret safety, and authorization policy |
| P0-D | Safe mutation lifecycle, audit, and observability |
| P0-E | Odoo 19/20 compatibility and tool catalog expansion |
| P0-F | Live administration, tool surface control, and workspace organization |
| P1-A | Odoo semantics, metadata, and workflows |
| P1-B | Business tools and analytics |
| P1-C | Remote MCP and enterprise readiness |
| P2 | Natural-language queries, agents, and automation |
| P3 | Optional optimization and platform expansion |

---

# Stage 0 — Baseline Engineering and Testability

Goal: Establish a modular, testable foundation before adding production features.

## 0.1 Repository baseline

- [x] S0-01 — Align the Cargo, MCP `serverInfo`, UI, and documentation versions.
- [x] S0-02 — Use `CARGO_PKG_VERSION` as the single runtime version source.
- [x] S0-03 — Document the minimum supported Rust version.
- [x] S0-04 — Add `.editorconfig` if it is not already present.
- [x] S0-05 — Add CI formatting checks.
- [x] S0-06 — Add CI Clippy checks with warnings treated as errors.
- [x] S0-07 — Add CI unit and integration test execution.
- [x] S0-08 — Add debug and release build verification.

## 0.2 Test infrastructure

- [x] S0-09 — Create a reusable multi-instance configuration fixture.
- [x] S0-10 — Create a mock Odoo JSON-RPC server.
- [x] S0-11 — Add an RPC request recorder for integration tests.
- [x] S0-12 — Add successful Odoo response fixtures.
- [x] S0-13 — Add Odoo validation and access-error fixtures.
- [x] S0-14 — Add timeout and connection-failure fixtures.
- [x] S0-15 — Add contract tests for all existing MCP tools.

## 0.3 MCP modularization

- [x] S0-16 — Separate tool declarations from the MCP request dispatcher.
- [x] S0-17 — Create a typed `ToolName`.
- [x] S0-18 — Create typed argument structures for read tools.
- [x] S0-19 — Create typed argument structures for write tools.
- [x] S0-20 — Create a typed tool-execution result.
- [x] S0-21 — Separate the tool registry from the tool executor.
- [x] S0-22 — Remove duplicate result-serialization logic.
- [x] S0-23 — Add registry and argument-validation tests.

## Stage 0 Definition of Done

- [x] Versions are consistent across the application.
- [x] All existing tools have contract tests.
- [x] The dispatcher no longer contains all business logic.
- [x] CI verifies formatting, linting, tests, and builds.

---

# Stage 1 — Structured Errors and RPC Reliability

Goal: Make MCP-to-Odoo communication understandable, classifiable, reliable, and testable.

## 1.1 Typed error model

- [x] S1-01 — Create the main internal error enum.
- [x] S1-02 — Add an input-validation error category.
- [x] S1-03 — Add a configuration-error category.
- [x] S1-04 — Add authentication and authorization error categories.
- [x] S1-05 — Add Odoo validation and access-error categories.
- [x] S1-06 — Add transport, timeout, and protocol-error categories.
- [x] S1-07 — Add stable machine-readable error codes.
- [x] S1-08 — Add retryability classification.
- [x] S1-09 — Create a structured MCP error response.
- [x] S1-10 — Migrate one read tool as the reference implementation.
- [x] S1-11 — Migrate all remaining read tools.
- [x] S1-12 — Migrate all write tools.
- [x] S1-13 — Sanitize errors to prevent credential and secret disclosure.
- [x] S1-14 — Add regression tests for every error category.

## 1.2 RPC client hardening

- [x] S1-15 — Use a unique JSON-RPC request ID.
- [x] S1-16 — Validate HTTP status before parsing the response.
- [x] S1-17 — Validate the JSON-RPC result/error envelope.
- [x] S1-18 — Classify malformed JSON-RPC responses.
- [x] S1-19 — Add a configurable connection timeout.
- [x] S1-20 — Add a configurable request timeout.
- [x] S1-21 — Add response-body size protection.
- [x] S1-22 — Add a typed authentication failure.
- [x] S1-23 — Add timeout, malformed-response, and HTTP-failure tests.

## 1.3 Safe retry foundation

- [x] S1-24 — Create retry classifications by operation class.
- [x] S1-25 — Add exponential backoff with jitter.
- [x] S1-26 — Retry only proven-safe read-only operations.
- [x] S1-27 — Ensure write operations are never retried automatically.
- [x] S1-28 — Add retry event and metrics hooks.
- [x] S1-29 — Add retry-exhaustion and eventual-success tests.

## Stage 1 Definition of Done

- [x] RPC and tool errors use a structured schema.
- [x] Connection and request timeouts are configurable.
- [x] Automatic retries apply only to operations proven safe.
- [x] Secrets never appear in error responses.

---

# Stage 2 — Query Protection and Safe Read-Only Core

Goal: Provide a production-appropriate read-only deployment mode.

## 2.1 Pagination

- [x] S2-01 — Add `offset` and `limit` to `odoo-search`.
- [x] S2-02 — Add `offset` and `limit` to `odoo-search-read`.
- [x] S2-03 — Add a default query limit.
- [x] S2-04 — Add a configurable maximum query limit.
- [x] S2-05 — Reject negative offsets and invalid limits.
- [x] S2-06 — Add pagination metadata.
- [x] S2-07 — Add `has_more` without always running an expensive count.
- [x] S2-08 — Add an optional total count.
- [x] S2-09 — Add pagination contract tests.

## 2.2 Field, record, and payload protection

- [x] S2-10 — Add a maximum requested-field count.
- [x] S2-11 — Reject duplicate and invalid field names.
- [x] S2-12 — Define behavior when the field list is empty.
- [x] S2-13 — Add a maximum ID count for `odoo-read`.
- [x] S2-14 — Add a maximum domain depth.
- [x] S2-15 — Add a maximum domain-term count.
- [x] S2-16 — Add a maximum response-record count.
- [x] S2-17 — Add query-protection configuration validation.
- [x] S2-18 — Document defaults and per-instance overrides.

## 2.3 Domain validation

- [x] S2-19 — Create a typed Odoo domain validator.
- [x] S2-20 — Validate allowed domain operators.
- [x] S2-21 — Validate logical operators and arity.
- [x] S2-22 — Limit values supplied to `in` and `not in`.
- [x] S2-23 — Reject malformed domains before calling Odoo.
- [x] S2-24 — Add domain security-regression tests.

## Stage 2 Definition of Done

- [x] No search operation is unlimited.
- [x] Excessive queries are rejected before reaching Odoo.
- [x] Pagination responses are consistent.
- [x] Read-only mode has production-safe limits.

---

# Stage 3 — Identity, Secrets, and Authorization

Goal: Identify every actor and agent, protect credentials, and enforce granular policies.

## 3.1 Request identity

- [x] S3-01 — Create a typed `RequestContext`.
- [x] S3-02 — Add a correlation/request ID.
- [x] S3-03 — Add client and agent identity.
- [x] S3-04 — Separate actor identity from agent identity.
- [x] S3-05 — Define trusted and untrusted identity sources.
- [x] S3-06 — Propagate request context through every executor.
- [x] S3-07 — Add identity-propagation tests.

## 3.2 Secret handling

- [x] S3-08 — Define a `SecretProvider` abstraction.
- [x] S3-09 — Use a redacted secret type for Odoo credentials.
- [x] S3-10 — Prevent debug output and serialization from disclosing secrets.
- [x] S3-11 — Add an environment-backed secret provider.
- [x] S3-12 — Retain legacy inline secrets with a migration warning.
- [x] S3-13 — Add a local configuration file-permission warning.
- [x] S3-14 — Document secret configuration and migration.
- [x] S3-15 — Add secret-redaction regression tests.

## 3.3 Capability policy

- [x] S3-16 — Create typed read/create/update/delete capabilities.
- [x] S3-17 — Add workflow, financial, and admin capabilities.
- [x] S3-18 — Create explicit `allow` and `deny` policy decisions.
- [x] S3-19 — Retain compatibility with `crud` and `read_only` modes.
- [x] S3-20 — Add per-instance permissions.
- [x] S3-21 — Add per-model permissions.
- [x] S3-22 — Add per-operation permissions.
- [x] S3-23 — Add field-level allow and deny rules.
- [x] S3-24 — Add method and workflow permissions.
- [x] S3-25 — Define policy precedence.
- [x] S3-26 — Apply default-deny behavior to the new policy system.
- [x] S3-27 — Explain denied policy decisions in responses.
- [x] S3-28 — Add compatibility and policy-matrix tests.
- [x] S3-29 — Document configuration migration.

## 3.4 Policy and secret configuration UI

- [x] S3-30 — Add credential-source controls for inline and environment secrets.
- [x] S3-31 — Add instance capability controls.
- [x] S3-32 — Add scoped model, operation, field, and method policy editing.
- [x] S3-33 — Add default-deny guidance and client-side policy validation.
- [x] S3-34 — Add UI configuration regression tests and documentation.

## Stage 3 Definition of Done

- [x] Every operation carries actor, agent, request, and instance identity.
- [x] Secrets never appear in responses, logs, or debug output.
- [x] Authorization no longer depends only on tool names.
- [x] Legacy configuration has a documented migration path.

---

# Stage 4 — Safe Mutation Lifecycle

Goal: Route writes through authorization, risk assessment, preview, approval, idempotency, execution, verification, and audit.

## 4.1 Operation envelope and executor

- [x] S4-01 — Define a typed `Operation`.
- [x] S4-02 — Add a unique operation ID.
- [x] S4-03 — Add read, write, workflow, financial, and admin operation classes.
- [x] S4-04 — Add a normalized operation payload.
- [x] S4-05 — Add an immutable payload hash.
- [x] S4-06 — Create a central `OperationExecutor`.
- [x] S4-07 — Migrate create operations to the executor.
- [x] S4-08 — Migrate update operations to the executor.
- [x] S4-09 — Migrate delete operations to the executor.
- [x] S4-10 — Migrate copy operations to the executor.
- [x] S4-11 — Add operation-lifecycle tests.

## 4.2 Risk assessment

- [x] S4-12 — Define low, medium, high, and critical risk levels.
- [x] S4-13 — Classify risk by operation type.
- [x] S4-14 — Add model-specific risk overrides.
- [x] S4-15 — Add field-specific risk overrides.
- [x] S4-16 — Add bulk-operation thresholds.
- [x] S4-17 — Classify financial workflows as high or critical risk.
- [x] S4-18 — Return the reason for each risk classification.
- [x] S4-19 — Add risk-matrix tests.

## 4.3 Preview and validation

- [x] S4-20 — Define the preview-response schema.
- [x] S4-21 — Add create preview without writing to Odoo.
- [x] S4-22 — Add update preview with current and proposed values.
- [x] S4-23 — Add delete preview with affected records.
- [x] S4-24 — Add bulk-operation summary preview.
- [x] S4-25 — Validate write payloads against model metadata.
- [x] S4-26 — Mark computed and default values as estimates.
- [x] S4-27 — Document that preview is not a transactional dry run.
- [x] S4-28 — Add preview and validation tests.

## 4.4 Durable approval protocol

- [x] S4-29 — Define the approval-request schema.
- [x] S4-30 — Create an approval-storage abstraction.
- [x] S4-31 — Add an initial durable local implementation.
- [x] S4-32 — Bind approval to the operation payload hash.
- [x] S4-33 — Bind approval to the actor and instance.
- [x] S4-34 — Add approval expiration.
- [x] S4-35 — Add approved and rejected states.
- [x] S4-36 — Enforce single-use execution.
- [x] S4-37 — Reject payload modifications after approval.
- [x] S4-38 — Add approval-timeout handling.
- [x] S4-39 — Add concurrency and replay tests.
- [x] S4-40 — Integrate an approval inbox into the admin UI.

## 4.5 Idempotency

- [x] S4-41 — Define the idempotency-record schema.
- [x] S4-42 — Create an idempotency-storage abstraction.
- [x] S4-43 — Accept a client-supplied idempotency key.
- [x] S4-44 — Scope keys by actor and instance.
- [x] S4-45 — Bind keys to payload hashes.
- [x] S4-46 — Add pending, succeeded, failed, and unknown states.
- [x] S4-47 — Return stored results for completed requests.
- [x] S4-48 — Reject key reuse with a different payload.
- [x] S4-49 — Add configurable TTL.
- [x] S4-50 — Add expired-record cleanup.
- [x] S4-51 — Treat post-send timeouts as an unknown state.
- [x] S4-52 — Add crash, replay, and concurrency tests.

## 4.6 Post-action verification

- [x] S4-53 — Define the verification-result schema.
- [x] S4-54 — Verify created records.
- [x] S4-55 — Verify updated fields.
- [x] S4-56 — Verify deleted-record absence.
- [x] S4-57 — Detect partial verification.
- [x] S4-58 — Distinguish execution success from verification success.
- [x] S4-59 — Add mismatch and unknown-state tests.

## Stage 4 Definition of Done

- [x] High-risk mutations cannot run without valid human approval.
- [x] Approved payloads cannot be modified before execution.
- [x] Duplicate requests do not create duplicate transactions.
- [x] Write results are verified and expose an explicit final state.
- [x] All lifecycle paths have automated tests.

---

# Stage 4B — Odoo 19/20 Compatibility and Tool Catalog Expansion

Goal: Make the gateway version-aware, add the missing read, report, and batch
tools, and support the Odoo 19/20 JSON-2 API before audit work begins.

Dependency: complete the remaining Stage 4 approval-gating integration before
enabling high-risk batch tools.

## 4B.1 Version and transport abstraction

- [x] S4B-01 — Detect Odoo server version and capabilities at connect time.
- [x] S4B-02 — Define a typed RPC transport abstraction: `auto`, `jsonrpc`, `json2`.
- [x] S4B-03 — Add per-instance `rpc_transport` and document API-key credentials.
- [x] S4B-04 — Implement JSON-2 bearer requests with `X-Odoo-Database`, named arguments, `ids`, and `context`.
- [x] S4B-05 — Map JSON-2 HTTP and Odoo error bodies to existing structured errors.
- [x] S4B-06 — Keep JSON-RPC fallback and warn when it is used against Odoo 19+.
- [x] S4B-07 — Add transport contract tests for v17–v20 response shapes.
- [x] S4B-08 — Document API-key scopes and the JSON-RPC deprecation path.

## 4B.2 Version-aware operations

- [x] S4B-09 — Implement `odoo-get-server-info`.
- [x] S4B-10 — Use `has_access` on Odoo 18+ with legacy access fallbacks.
- [x] S4B-11 — Use `formatted_read_group` on Odoo 18.4+ with `read_group` fallback.
- [x] S4B-12 — Add optional allowlisted `context` to all tool calls.
- [x] S4B-13 — Add `order` to search tools and `limit`/`offset`/`orderby` to `odoo-read-group`.

## 4B.3 Read and report tools

- [x] S4B-14 — Implement `odoo-list-models`.
- [x] S4B-15 — Implement `odoo-check-access`.
- [x] S4B-16 — Implement `odoo-onchange`.
- [x] S4B-17 — Implement `odoo-name-search`.
- [x] S4B-18 — Implement `odoo-get-views`.
- [x] S4B-19 — Implement `odoo-list-reports`.
- [x] S4B-20 — Implement `odoo-render-report` for HTML and PDF.
- [x] S4B-21 — Add report size, record, and timeout limits.

## 4B.4 Batch mutations

- [x] S4B-22 — Implement `odoo-create-batch` with `vals_list` and verification.
- [x] S4B-23 — Implement `odoo-update-batch` with per-record results.
- [x] S4B-24 — Implement `odoo-delete-batch` with per-id results.
- [x] S4B-25 — Define the aggregate batch result schema.
- [x] S4B-26 — Route batch operations through risk, approval, idempotency, and verification.
- [x] S4B-27 — Add partial-failure, retry, and idempotency tests.
- [x] S4B-28 — Default-disable high-risk batch delete/update until approval gating is complete.
- [x] S4B-29 — Document batch limits and transaction semantics.

## Stage 4B Definition of Done

- [ ] Both JSON-RPC and JSON-2 work against supported versions.
- [ ] Odoo 19/20 deprecations are handled or reported explicitly.
- [ ] New read, report, and batch tools pass contract and security tests.
- [ ] Every new tool has query, risk, policy, and output limits.

---

# Stage 4C — Live Administration and Workspace Organization

Goal: Make configuration changes immediately visible to humans and AI without
reconnecting or restarting MCP.

## 4C.1 Admin list pagination

- [x] S4C-01 — Add a reusable client-side pagination helper.
- [x] S4C-02 — Default 20 rows with 20/50/100/1000 page sizes.
- [x] S4C-03 — Apply pagination to instances, prompts, tools, and approvals.
- [x] S4C-04 — Reset or clamp pages on search, filter, and list changes.
- [x] S4C-05 — Show range and total and persist the page size.
- [x] S4C-06 — Add pagination unit and UI contract tests.

## 4C.2 Tool enablement

- [x] S4C-07 — Add global `disabled_tools` and per-instance `disabled_tools`.
- [x] S4C-08 — Add `GET /api/tools` with catalog, capability, and effective enablement.
- [x] S4C-09 — Add `POST /api/tools` and per-instance tool overrides.
- [x] S4C-10 — Filter `tools/list` by global enablement.
- [x] S4C-11 — Reject disabled tools with a distinct `TOOL_DISABLED` error.
- [x] S4C-12 — Add a Tools section with search, switches, and capability badges.
- [x] S4C-13 — Add per-instance tool override controls to the instance modal.
- [x] S4C-14 — Validate tool names and add precedence tests.

## 4C.3 Live state synchronization

- [x] S4C-15 — Advertise `tools.listChanged` in `initialize`.
- [x] S4C-16 — Serialize MCP responses and notifications through one output channel.
- [x] S4C-17 — Send `notifications/tools/list_changed` after configuration changes.
- [x] S4C-18 — Add `configRevision` to `tools/list` and tool-call `_meta`.
- [x] S4C-19 — Add `odoo-list-instances` with active state, folders, tools, and revision.
- [x] S4C-20 — Invalidate cached Odoo clients on instance edit, delete, and active changes.
- [x] S4C-21 — Add notification, revision, and cache-invalidation tests.
- [x] S4C-22 — Document no-restart behavior and client expectations.

## 4C.4 Instance folders and projects

- [x] S4C-23 — Add a `Folder` config type and `folder_id` on instances.
- [x] S4C-24 — Validate folder IDs, names, and references.
- [x] S4C-25 — Add `/api/folders` CRUD and folder assignment.
- [x] S4C-26 — Add a folder form, folder filter, and grouped instance list.
- [x] S4C-27 — Define folder deletion semantics.
- [x] S4C-28 — Include folder metadata in `odoo-list-instances`.
- [x] S4C-29 — Add config, API, and UI tests.
- [x] S4C-30 — Document the folder schema and migration behavior.

## Stage 4C Definition of Done

- [ ] Admin lists paginate consistently with the required page sizes.
- [ ] Tools can be enabled or disabled globally and per instance and are enforced at call time.
- [ ] Tool and instance changes are visible to AI without reconnect or restart.
- [ ] Instances can be organized into folders persisted in `config.json`.

---

# Stage 5 � Audit and Observability

Goal: Make operations traceable without exposing secrets or unrestricted sensitive data.

## 5.1 Audit trail

- [x] S5-01 — Define a versioned audit-event schema.
- [x] S5-02 — Record authorization decisions.
- [x] S5-03 — Record preview generation.
- [x] S5-04 — Record approvals and rejections.
- [x] S5-05 — Record execution attempts.
- [x] S5-06 — Record verification results.
- [x] S5-07 — Record failed, denied, and unknown operations.
- [x] S5-08 — Add a field-redaction policy.
- [x] S5-09 — Add an audit-payload size limit.
- [x] S5-10 — Create an append-only audit-storage abstraction.
- [x] S5-11 — Add a durable local audit backend.
- [x] S5-12 — Add retention configuration.
- [x] S5-13 — Add tamper-evident hash chaining.
- [x] S5-14 — Add authorized audit query and export.
- [x] S5-15 — Add sensitive-data regression tests.

## 5.2 Runtime observability

- [x] S5-16 — Add structured logging.
- [x] S5-17 — Include correlation IDs in all operation logs.
- [x] S5-18 — Record operation duration.
- [x] S5-19 — Record Odoo RPC latency.
- [x] S5-20 — Add request and error counters.
- [x] S5-21 — Add retry counters.
- [x] S5-22 — Add tracing spans.
- [x] S5-23 — Add log and trace redaction.
- [x] S5-24 — Add a health endpoint.
- [x] S5-25 — Add a readiness endpoint.
- [x] S5-26 — Add a metrics endpoint for the remote runtime.

## Stage 5 Definition of Done

- [x] All write-lifecycle events are traceable.
- [x] Audit storage excludes secrets and unrestricted sensitive values.
- [x] Requests can be traced from MCP through Odoo RPC.
- [x] Health, readiness, and runtime metrics are available where applicable.

---

# Stage 6 — Odoo Semantic and Workflow Layer

Goal: Let agents discover Odoo semantics and invoke curated business workflows safely.

## 6.1 Semantic metadata

- [x] S6-01 — Create a typed model schema.
- [x] S6-02 — Add required, read-only, and computed-field metadata.
- [x] S6-03 — Add selection and enum metadata.
- [x] S6-04 — Add relation metadata.
- [x] S6-05 — Add model-access metadata.
- [x] S6-06 — Implement `odoo-get-model-schema`.
- [x] S6-07 — Implement `odoo-get-relations`.
- [x] S6-08 — Implement `odoo-get-enum-values`.
- [x] S6-09 — Implement `odoo-get-required-fields`.
- [x] S6-10 — Add metadata output-size protection.

## 6.2 Metadata cache

- [x] S6-11 — Create a metadata-cache abstraction.
- [x] S6-12 — Scope cache entries per instance.
- [x] S6-13 — Add configurable TTL.
- [x] S6-14 — Deduplicate concurrent cache misses.
- [x] S6-15 — Add a manual refresh operation.
- [x] S6-16 — Invalidate cache entries when instance configuration changes.
- [x] S6-17 — Add cache metrics.
- [x] S6-18 — Add cache-correctness tests.

## 6.3 Relationship graph

- [x] S6-19 — Build an in-memory adjacency graph from metadata.
- [x] S6-20 — Add Many2one traversal.
- [x] S6-21 — Add One2many traversal.
- [x] S6-22 — Add Many2many traversal.
- [x] S6-23 — Add relationship-path search with a depth limit.
- [x] S6-24 — Add a relationship-explanation tool.
- [x] S6-25 — Add cycle and large-graph protection.

## 6.4 Curated workflow methods

- [x] S6-26 — Define a workflow-method registry.
- [x] S6-27 — Apply a strict method allowlist.
- [x] S6-28 — Add method-specific argument schemas.
- [x] S6-29 — Integrate workflows with capability policy.
- [x] S6-30 — Integrate workflows with risk assessment and approval.
- [x] S6-31 — Implement an internal generic method caller.
- [x] S6-32 — Expose only curated methods.
- [x] S6-33 — Add sales-order confirmation.
- [x] S6-34 — Add invoice posting.
- [x] S6-35 — Add stock-picking validation.
- [x] S6-36 — Add explicit cancellation workflows.
- [x] S6-37 — Add supported-Odoo-version compatibility tests.

## Stage 6 Definition of Done

- [x] Agents can discover schemas and relationships without guessing.
- [x] Metadata queries use a per-instance cache.
- [x] No arbitrary public method execution is exposed.
- [x] Workflows pass through policy, approval, verification, and audit.

---

# Stage 7 — Business Tools and Analytics

Goal: Expose stable, protected tools expressed in business language.

## 7.1 Aggregation foundation

- [x] S7-01 — Create typed metrics.
- [x] S7-02 — Create typed group-by expressions.
- [x] S7-03 — Add date-interval validation.
- [x] S7-04 — Add ranking and maximum-group protection.
- [x] S7-05 — Add currency and company context.
- [x] S7-06 — Create a generic aggregation response.
- [x] S7-07 — Add aggregation query protection.

## 7.2 Sales tools

- [x] S7-08 — Implement sales summary.
- [x] S7-09 — Implement sales revenue.
- [x] S7-10 — Implement pending sales orders.
- [x] S7-11 — Implement top customers.
- [x] S7-12 — Implement inactive customers.

## 7.3 Inventory tools

- [x] S7-13 — Implement current stock.
- [x] S7-14 — Implement a low-stock report.
- [x] S7-15 — Implement a reserved-stock report.
- [x] S7-16 — Implement a pending-delivery report.
- [x] S7-17 — Implement an inventory summary.

## 7.4 CRM tools

- [x] S7-18 — Implement CRM pipeline reporting.
- [x] S7-19 — Implement lead queries.
- [x] S7-20 — Implement conversion-rate analysis.
- [x] S7-21 — Implement customer-activity summaries.

## 7.5 Accounting tools

- [x] S7-22 — Implement a receivable report.
- [x] S7-23 — Implement a payable report.
- [x] S7-24 — Implement an overdue-invoice report.
- [x] S7-25 — Implement a cash-flow summary.

## 7.6 Purchase tools

- [x] S7-26 — Implement pending purchase orders.
- [x] S7-27 — Implement a supplier summary.
- [x] S7-28 — Implement supplier price-change analysis.

## Stage 7 Definition of Done

- [ ] Business tools use Odoo business semantics rather than guessed fields.
- [ ] Every tool has query protection and permission checks.
- [ ] Currency, company, date range, and timezone are explicit.
- [ ] Every tool has contract and compatibility tests.

---

# Stage 8 — Remote MCP and Enterprise Readiness

Goal: Support authenticated remote access, organizational isolation, and production deployment.

## 8.1 Remote transport and authentication

- [x] S8-01 — Separate the transport-independent MCP core.
- [x] S8-02 — Implement the selected remote MCP transport.
- [x] S8-03 — Enforce HTTPS.
- [x] S8-04 — Add API-key authentication as the baseline.
- [x] S8-05 — Add token hashing and rotation.
- [x] S8-06 — Add JWT validation.
- [x] S8-07 — Add OAuth 2.1 for the selected deployment model.
- [x] S8-08 — Add per-principal rate limiting.
- [x] S8-09 — Add request-body limits.
- [x] S8-10 — Add session and connection management.

## 8.2 RBAC and tenant isolation

- [x] S8-11 — Add role management.
- [x] S8-12 — Add user-to-role mapping.
- [x] S8-13 — Add organization and tenant identity.
- [x] S8-14 — Add user-to-instance mapping.
- [x] S8-15 — Scope persistent storage per tenant.
- [x] S8-16 — Scope secrets per tenant.
- [x] S8-17 — Add cross-tenant isolation tests.

## 8.3 Production deployment

- [x] S8-18 — Add a production Dockerfile.
- [x] S8-19 — Add a Docker Compose deployment.
- [x] S8-20 — Add an environment-configuration reference.
- [x] S8-21 — Document reverse-proxy and TLS setup.
- [x] S8-22 — Add Kubernetes manifests when required.

## Stage 8 Definition of Done

- [x] Remote access requires a trusted identity.
- [x] Rate, request, and connection limits are enforced.
- [x] Tenants cannot access another tenant's configuration, secrets, or data.
- [x] Production deployment and recovery procedures are documented.

---

# Stage 9 — Strategic and Optional Capabilities

Goal: Add higher-level intelligence only after the safety, semantic, and enterprise foundations are stable.

## 9.1 Natural-language query

- [x] S9-01 — Define a typed intent schema.
- [x] S9-02 — Implement a model resolver.
- [x] S9-03 — Implement a field resolver.
- [x] S9-04 — Implement a relationship resolver.
- [x] S9-05 — Implement a constrained domain generator.
- [x] S9-06 — Add domain explanations.
- [x] S9-07 — Add query-cost assessment.
- [x] S9-08 — Add a human-readable execution plan.
- [x] S9-09 — Restrict initial execution to read-only operations.
- [x] S9-10 — Create an evaluation dataset and accuracy tests.

## 9.2 Domain agents

- [ ] S9-11 — Implement a Sales Agent using curated business tools.
- [ ] S9-12 — Implement an Inventory Agent.
- [ ] S9-13 — Implement a Finance Agent.
- [ ] S9-14 — Implement a CRM Agent.
- [ ] S9-15 — Implement a Purchase Agent.

## 9.3 Scheduling and autonomous workflows

- [ ] S9-16 — Create a durable scheduler abstraction.
- [ ] S9-17 — Add recurring task definitions.
- [ ] S9-18 — Add an event-trigger abstraction.
- [ ] S9-19 — Add a notification-channel abstraction.
- [ ] S9-20 — Add approval timeout and escalation.
- [ ] S9-21 — Add workflow checkpointing.
- [ ] S9-22 — Add recovery and compensation handling.
- [ ] S9-23 — Implement a low-stock recommendation workflow.
- [ ] S9-24 — Implement an overdue-invoice reminder workflow.
- [ ] S9-25 — Complete a dedicated security review before autonomous writes.

## 9.4 Optional platform expansion

- [ ] S9-26 — Evaluate a graph database based on profiling evidence.
- [ ] S9-27 — Add external audit backends.
- [ ] S9-28 — Add external secret managers.
- [ ] S9-29 — Add advanced operational dashboards.
- [ ] S9-30 — Evaluate a Kubernetes operator.
- [ ] S9-31 — Add AI-generated report layouts.
- [ ] S9-32 — Evaluate predictive analytics.
- [ ] S9-33 — Add multi-level approvals.
- [ ] S9-34 — Add external approval connectors.
- [ ] S9-35 — Evaluate a plugin ecosystem.

## Stage 9 Definition of Done

- [ ] Natural-language execution remains constrained and explainable.
- [ ] Domain agents use policy-aware curated tools rather than arbitrary RPC.
- [ ] Autonomous workflows are durable, recoverable, and approval-aware.
- [ ] Optional infrastructure is added only when evidence justifies it.

---

# Suggested Daily Commit Cadence

A healthy active-day sequence may contain:

1. A type, interface, or schema foundation.
2. Validation or internal behavior.
3. Integration into one code path.
4. Edge-case or security hardening.
5. Related configuration, migration, or substantive documentation.

Tests required for a behavior belong in the same commit as that behavior. Never
use empty commits, WIP commits, broken builds, test-later commits, or formatting-
only commits created solely to meet the daily target.

# Initial Execution Order

1. Complete Stage 0 repository baseline and CI.
2. Establish the RPC test infrastructure.
3. Modularize MCP tool declarations and execution.
4. Introduce the structured error contract.
5. Harden the RPC client and add safe read-only retry.
6. Complete query protection and the production read-only core.
7. Add identity, secret handling, and policy foundations.
8. Build the safe mutation lifecycle.
9. Complete Stage 4B Odoo 19/20 compatibility and tool catalog expansion.
10. Complete Stage 4C live administration and workspace organization.
11. Continue with audit, semantics, business tools, and enterprise capabilities.

Safe write work must not bypass the typed-error, test, identity, and policy
foundations.

# Open Decisions

- [ ] D-01 — Select the minimum supported Odoo version.
- [x] D-02 — Define backward compatibility for version `0.3.0` configuration.
- [x] D-03 — Select the first durable local store; SQLite is the leading candidate.
- [ ] D-04 — Decide whether the approval UI is P0 or follows protocol stabilization.
- [ ] D-05 — Select the first remote MCP transport and deployment model.
- [ ] D-06 — Define audit retention and sensitive-data policy.
- [ ] D-07 — Select the first supported remote authentication method.
- [ ] D-08 — Confirm that the five-commit target applies to active workdays.
- [ ] D-09 — Confirm global plus per-instance tool enablement precedence.
- [ ] D-10 — Confirm dedicated batch tools instead of a generic batch operation.
- [ ] D-11 — Confirm single-level folders and unassign-on-delete behavior.
- [ ] D-12 — Confirm JSON-2 transport scope for Odoo 19 and 20.
- [ ] D-13 — Confirm pagination scope across instances, prompts, tools, and approvals.

# Decision Log

Use this format for approved decisions:

```text
YYYY-MM-DD — D-XX — Decision title

Decision:
The selected option.

Reason:
The primary reasoning and trade-offs.

Impact:
Affected stages, configuration, or compatibility.
```

```text
2026-09-01 — D-02 — Preserve 0.3.0 configuration compatibility

Decision:
Version 0.3.1 continues to accept existing 0.3.0 configuration files without a
migration step.

Reason:
The release changes runtime validation and internal architecture but does not
change the serialized configuration schema.

Impact:
Existing deployments can replace the binary in place. Tool calls with malformed
IDs, write values, or flat domains may now be rejected earlier.
```

```text
2026-12-27 — D-03 — Use SQLite for durable local approval storage

Decision:
Approval requests and decisions are persisted in `approvals.db` through a
SQLite-backed `ApprovalStorage`; legacy `approvals.json` records are imported
once and renamed to `approvals.json.migrated`.

Reason:
Single-file SQLite gives transactional updates, multi-process read visibility,
and bounded query ordering without maintaining an ad-hoc JSON rewrite path.

Impact:
Deployments gain a new data file beside `config.json`; no manual migration is
required and existing approval records remain intact.
```

# Progress Summary

| Stage | Status | Completed | Notes |
|---|---|---:|---|
| Stage 0 — Baseline Engineering and Testability | Completed | 23/23 | All quality gates pass. |
| Stage 1 — Structured Errors and RPC Reliability | Complete | 29/29 | Structured errors, hardened RPC, and safe read-only retries complete. |
| Stage 2 — Query Protection and Safe Read-Only Core | Complete | 24/24 | Pagination, payload limits, and typed domain security complete. |
| Stage 3 — Identity, Secrets, and Authorization | Complete | 34/34 | Identity, secret handling, capability policy, and configuration UI complete. |
| Stage 4 — Safe Mutation Lifecycle | Complete | 59/59 | Verification, idempotency, and single-use approval gating are wired into mutation execution. |
| Stage 4B — Odoo 19/20 Compatibility and Tool Catalog Expansion | Complete | 29/29 | JSON-2, context, ordered queries, report limits, read/report/batch tools, and deprecation warning complete. |
| Stage 4C — Live Administration and Workspace Organization | Complete | 30/30 | Pagination, tool enablement, live notifications, cache invalidation, folders, and documentation complete. |
| Stage 5 - Audit and Observability | Complete | 26/26 | Audit trail, preview/verification events, structured logs, spans, metrics, health, and readiness complete. |
| Stage 6 - Odoo Semantic and Workflow Layer | Complete | 37/37 | Typed schema/relations/enums/required fields, deduplicated TTL cache with metrics, relation explanation, and curated approval-gated workflows with method schemas complete. |
| Stage 7 - Business Tools and Analytics | In progress | 28/28 | Aggregation protection, typed metrics/group-bys, company and currency context, generic reports, sales, inventory, CRM, accounting, and purchasing reports added; live Odoo validation remains. |
| Stage 8 - Remote MCP and Enterprise Readiness | Complete | 22/22 | Remote MCP hardening, OAuth 2.1, RBAC, tenant and instance isolation, tenant-scoped secrets/storage metadata, Docker, and Kubernetes deployment are complete. |
| Stage 9 - Strategic and Optional Capabilities | In progress | 10/35 | Typed intent schema, resolvers, domain generation, explanations, cost assessment, read-only planning, `odoo-plan-query`, and evaluation cases added; domain agents and later workflows remain. |
