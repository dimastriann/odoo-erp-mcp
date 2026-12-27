# Mutation lifecycle

Every create, copy, update, and delete passes through a lifecycle that makes mutations reviewable and recoverable: typed operation, risk assessment, approval gating, idempotency, execution, and post-action verification.

```mermaid
stateDiagram-v2
    [*] --> Validated: typed arguments
    Validated --> Assessed: risk assessment
    Assessed --> ApprovalRequired: risk >= min_risk
    Assessed --> Executing: approval not required
    ApprovalRequired --> Pending: store approvals.db
    Pending --> Approved: inbox / chat / elicitation
    Pending --> Rejected: inbox / chat / elicitation
    Pending --> Expired: TTL elapsed
    Approved --> Executing: matching retry
    Executing --> Verified: read-back verification
    Executing --> VerificationFailed: mismatch / partial
    Executing --> Failed: Odoo error
    Verified --> [*]
```

## Operation model

An `Operation` captures:

- `kind`: `create`, `copy`, `update`, or `delete`.
- `class`: `read`, `write`, `workflow`, `financial`, or `admin` (class floors enforce minimum risk).
- `model`: Odoo model name.
- Canonical payload with recursive key normalization and a SHA-256 payload hash.
- Stable operation ID used to bind approvals, idempotency records, verification, and audit events.

## Risk assessment

`src/risk.rs` computes a risk level from low to critical:

1. **Operation type default:** create/copy → `low`, update → `medium`, delete → `high`.
2. **Model override:** `risk_policy.models[model]` replaces the current level.
3. **Field override:** `risk_policy.fields[model][field]` sets the highest matching configured field level.
4. **Class floor:** `workflow` ≥ `high`; `financial` ≥ `high` (`critical` for deletes); `admin` = `critical`.
5. **Bulk threshold:** affected record count ≥ `bulk.medium`/`high`/`critical` raises the level if higher.

The assessment returns a level, source, and human-readable reason. The reason appears in approval cards (for example, "Deleting posted journal entries is irreversible" when configured as a model/operation risk) and in `risk_reason` audit fields.

### Approval policy

```json
"approval_policy": { "mode": "required", "min_risk": "high" }
```

- Defaults: `mode = required`, `min_risk = high`.
- If `mode = disabled`, the approval gate is skipped; an `approval_bypassed` audit event is recorded for every mutation and capability denials still apply.
- Otherwise, if assessed risk ≥ `min_risk`, the mutation returns `approval_required`.

## Approval requests

`ApprovalRequest` (stored in SQLite `approvals.db`) records:

- `id` (UUID), `operation_id`, `operation_kind`, `operation_class`, `model`, `payload_hash`
- `actor_subject` (local actor or authenticated remote principal subject), `instance`, `tenant`
- `summary`: `record_count`, up to a bounded list of `record_ids`, redacted `values`, `kwargs`, and `workflow`/`method` for workflows
- `risk_level`, `risk_reason`
- `requested_at`, `expires_at` (epoch seconds; `approval_ttl_secs`, default 900), `state`

States: `pending`, `approved`, `rejected`, `expired`, `consumed`.

- Requests are single-use and bound to payload hash, actor, instance, model, and operation kind.
- Pending requests expire at `expires_at`; approved requests that are never consumed also expire at the TTL.
- `approve_approval` / `reject_approval` validate the ID and transition state once.
- Requests created from identical targets are deduplicated to the stable operation target.
- Legacy `approvals.json` records are imported once and the file is renamed `approvals.json.migrated`; records missing summary/risk fields load with defaults.

### Deciding requests

- **Admin workspace:** `/api/approvals` lists requests; `/api/approvals/{id}/approve` and `/reject` decide them with the local administrator session.
- **Chat tools:** `odoo-list-approvals`, `odoo-approve`, `odoo-reject` require the `approve` capability and actor ownership.
- **Elicitation (stdio only):** if the client advertised `elicitation` during initialize, the mutation call emits `elicitation/create`. `accept` approves and retries once in the same call; `decline` rejects; `cancel` leaves the request pending. The HTTP transport does not support elicitation and always returns `approval_required`.

### Retry matching

- Passing `approval_id` from the `approval_required` result is recommended and supported.
- An identical retry (same payload/target/actor/instance) consumes a matching approved request once even when `approval_id` is omitted.
- Changes to payload, actor, instance, model, or kind invalidate the match.
- A request with a changed payload, actor, instance, model, or kind does not consume the earlier approval and requires its own approval decision.

## Idempotency

Mutation tools accept an optional `idempotency_key`:

- Keys are scoped to actor, instance, and operation; empty or overlong keys are rejected.
- Records track state and terminal outcomes; replaying the same key returns the recorded result rather than executing again.
- Concurrency guards ensure one in-flight execution per key.
- Post-send timeouts are recorded as `unknown` rather than retried blindly.
- Cleanup removes only expired records.

## Execution and verification

After approval (or when not required), the executor performs the Odoo call and verifies the result:

- **Create:** verifies the returned record ID and reads it back; computed/defaulted values are checked where possible.
- **Copy:** verifies the copied record.
- **Update:** compares requested fields semantically (many2one `[id, name]` shapes, dates, floats, empty values, x2many commands); unsupported command comparisons are reported as partial coverage.
- **Delete:** confirms the records are absent using `search_read` (avoids false positives from stubbed reads on older Odoo versions).

Outcomes separate execution from verification. A mutation that executed but could not be verified returns `VERIFICATION_FAILED` and must not be retried blindly; inspect the record in Odoo first.

## Previews

`odoo-preview` supports create, update, and delete previews without writing:

- Uses read-only metadata and record reads.
- Marks computed and defaulted fields as estimates.
- Summarizes found and missing records for bulk operations.
- Is **not** a transactional dry run: Odoo data or business rules can change between preview and execution.

## Batch semantics

- Risk and approval checks run for the whole batch before any item executes.
- `odoo-create-batch` is all-or-nothing per Odoo create call and verifies every returned ID.
- `odoo-update-batch` and `odoo-delete-batch` execute one item at a time and return per-item results; partial success is possible.
- `idempotency_key` is scoped per item when provided.
- `global_settings.max_batch_size` defaults to `100`.

## Audit events

Lifecycle actions record audit events: `policy_decision`, `tool_disabled`, `preview_generated`, `approval_requested`, `approval_decided`, `approval_bypassed`, `execution_started`, `execution_succeeded`, `execution_failed`, `verification_succeeded`, `verification_failed`, `tool_call_completed`, and `config_changed`. See [Audit and observability](audit-observability.md).
