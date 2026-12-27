# Approvals

High-risk mutations do not execute immediately. The gateway returns an `approval_required` result instead, stores the request in `approvals.db`, and waits for a human decision in the approval inbox.

![Approval inbox with delete and workflow requests](../assets/screenshots/approvals.png)

## What triggers approval

Every mutation is scored before execution. The default risk is based on the operation type, raised by operation class and bulk thresholds, and can be overridden per instance with `risk_policy`:

| Operation | Default risk |
| --- | --- |
| `create`, `copy` | `low` |
| `update` | `medium` |
| `delete` | `high` |

Additionally:

- `workflow` operations require at least `high`.
- `financial` operations require at least `high`, or `critical` for deletes.
- `admin` operations are always `critical`.
- Bulk thresholds escalate risk by the number of affected records (defaults: `10` → `medium`, `100` → `high`, `1000` → `critical`).

Each instance has an approval policy:

```json
"approval_policy": { "mode": "required", "min_risk": "high" }
```

- `min_risk` (`low`, `medium`, `high`, `critical`, default `high`) is the threshold at which approval is required. With the default, deletes and workflows pause; low/medium creates and updates proceed unless escalated by risk policy or bulk thresholds.
- `mode: "disabled"` skips the approval gate for that instance. Every bypass is recorded as an `approval_bypassed` audit event; capability denials and query protection still apply.

`risk_policy` tunes scoring per instance:

```json
"risk_policy": {
  "models": { "account.move": "critical" },
  "fields": { "res.partner": { "vat": "high" } },
  "bulk": { "medium": 10, "high": 100, "critical": 1000 }
}
```

- `models` replaces the default risk for all mutations on that model (operation-class floors and bulk thresholds can still raise it).
- `fields` raises risk when a write touches a listed field.
- `bulk` changes the record-count thresholds.

## Approving and rejecting

### Admin workspace inbox

Open **Approvals** in the [admin workspace](web-ui.md). Pending cards show:

- Operation title and model, target instance.
- Target record count and IDs.
- Operation class (`write`, `workflow`, and so on).
- Redacted values or workflow arguments.
- Risk level and reason.
- Requester and requested/expiry times.

Click **Approve** or **Reject**. The decision is recorded with the authenticated administrator as the approver. A one-line preview of the newest pending request also appears on the overview.

### Chat approvals

When an instance capability policy (or remote RBAC role) grants the `approve` capability, assistants can use:

- `odoo-list-approvals` — list requests owned by the current actor, optionally filtered by state.
- `odoo-approve` — approve a pending request.
- `odoo-reject` — reject a pending request.

Rules:

- Requests are owned by the requesting actor. Approval tools only decide requests whose actor matches the authenticated caller.
- For remote MCP, ownership binds to the authenticated principal subject (`<iss>:<sub>`), not to `_meta.actor` claims.
- Legacy `crud` and `read_only` modes do not include `approve`; grant it explicitly in `permissions.allow` or an RBAC role.
- Anyone with the `approve` capability can approve their own request, so grant it only to accounts allowed to authorize high-risk mutations.

```json
"permissions": { "allow": ["read", "create", "update", "delete", "approve"] }
```

### Native elicitation prompts (stdio)

When a stdio client advertises the `elicitation` capability during `initialize`, a high-risk mutation triggers an `elicitation/create` prompt in the chat session:

- **Accept** approves the request and retries the mutation once in the same tool call.
- **Decline** rejects the request.
- **Cancel** leaves the request pending for the inbox.

Elicitation is not available over the HTTP transport, which always returns `approval_required` until the request is decided.

## Request lifetime and retries

- Requests expire after `global_settings.approval_ttl_secs` (default `900` seconds).
- Approvals are single-use and bound to the payload hash, actor, instance, model, and operation kind. Changing any of these invalidates the approval.
- An identical retry after human approval consumes the matching approved request once, even when the caller omits `approval_id`. Passing the `approval_id` from the `approval_required` result is supported and recommended.
- An approved request that is never consumed expires at its TTL.
- Concurrent consumers cannot both consume the same approval.
- Use `idempotency_key` on mutation calls to make client-side retries safe. A retried mutation with the same key returns the recorded outcome instead of executing twice.

## Storage and migration

Approval state is stored in a SQLite database, `approvals.db`, beside `config.json`. Identity, payload hash, summary, risk, requester, timestamps, state, and tenant are stored with each record.

- Existing `approvals.json` files are imported once on startup and renamed to `approvals.json.migrated`.
- Legacy approval records without summary or risk fields remain loadable.
- `approvals.db` is excluded from version control. Back it up together with `config.json` and `audit.log.jsonl`.

## Batch mutations

- The whole batch passes risk and approval checks before any item executes.
- `odoo-create-batch` is all-or-nothing per Odoo create call and verifies every returned ID.
- `odoo-update-batch` and `odoo-delete-batch` execute one item at a time and return per-item success or failure, so partial results are possible.
- Batch size is capped by `global_settings.max_batch_size` (default `100`).

## Preview and verification

- `odoo-preview` describes the records and values a create, update, or delete would affect without writing. Previews are **not transactional dry runs**: Odoo data can change between preview and execution, and computed/defaulted values are marked as estimates.
- After an approved mutation executes, the gateway verifies the result against Odoo and records `execution_*` and `verification_*` audit events. Verification failures return `VERIFICATION_FAILED` and may report partial coverage; do not blindly retry an executed-but-unverified mutation.
