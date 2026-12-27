# Permissions and tools

Authorization has two layers:

1. **Tool availability** — whether a tool is enabled globally, for an instance, and present in `tools/list`.
2. **Capability policy** — whether the caller is allowed to perform the requested operation on the target model, fields, and method.

Query protection limits form a third boundary: they reject malformed or oversized requests before any Odoo RPC is made.

## Capabilities

| Capability | Purpose |
| --- | --- |
| `read` | Search, read, count, aggregate, metadata, reports, semantic discovery, query planning, instance listing. |
| `create` | `odoo-create`, `odoo-copy`, `odoo-create-batch`. |
| `update` | `odoo-update`, `odoo-update-batch`. |
| `delete` | `odoo-delete`, `odoo-delete-batch`. |
| `workflow` | `odoo-workflow` curated business actions. |
| `financial` | Reserved for financially sensitive operations and policy rules. |
| `admin` | Reserved for administrative operations and policy rules. |
| `approve` | `odoo-list-approvals`, `odoo-approve`, `odoo-reject`; denied by legacy modes. |

The full tool-to-capability mapping is in the [tool catalog](../technical/tool-catalog.md).

## Legacy modes

Configurations without `permissions` keep using the legacy fields:

| Configuration | Effective decision |
| --- | --- |
| `mode: "read_only"` | Allows `read` only. |
| `mode: "crud"` | Allows `read`, `create`, `update`, `delete`. |
| `mode: "inherit"` or omitted | Uses `global_settings.default_mode`. |
| Non-empty `allowed_tools` | Overrides the legacy mode when `permissions` is absent; only listed tools are allowed. |

Legacy modes always deny `approve`, `workflow`, `financial`, and `admin`. Grant `approve` explicitly with a capability policy or an RBAC role.

## Capability policy

Add a `permissions` object to an instance. Once it is present, `mode` and `allowed_tools` are ignored and unmatched requests are denied.

```json
"permissions": {
  "allow": ["read", "create", "update", "workflow", "approve"],
  "deny": ["delete"],
  "models": {
    "account.move": {
      "allow": ["read", "update"],
      "deny": ["delete"],
      "fields": {
        "allow": ["name", "state", "amount_total", "move_type"],
        "deny": ["payment_state"]
      },
      "methods": {
        "action_cancel": "deny"
      }
    },
    "res.partner": {
      "allow": ["read", "create", "update"],
      "fields": {
        "deny": ["vat"]
      }
    }
  },
  "operations": {
    "sale_order_confirm": "allow"
  }
}
```

### Evaluation order

Rules are checked from most specific to least specific. The first match decides:

1. **Field denial** — the requested fields contain a denied field, or `fields.allow` is non-empty and the request asks for a field outside it.
2. **Method** — the model rule's `methods` map contains the invoked Odoo method.
3. **Operation** — the instance `operations` map contains the named operation.
4. **Model capability** — the model rule's `allow` or `deny` lists contain the capability.
5. **Instance capability** — the instance `allow` or `deny` lists contain the capability.

Within a single scope, deny wins over allow. If nothing matches, the request is denied with an explanation of which rule scope applied. Authorization errors tell the caller which rule caused the denial.

### Empty policy

An empty `permissions` object (`allow: []`, no deny list, no scoped rules) denies every request. The workspace warns about this and requires explicit confirmation before saving.

## Tool enablement

- **Global tool surface:** disabling a tool in the workspace adds it to `global_settings.disabled_tools`. Globally disabled tools are omitted from `tools/list` and return `TOOL_DISABLED` if called.
- **Per-instance overrides:** `disabled_tools` on an instance disables tools for that instance even when enabled globally. Calls targeting that instance return `TOOL_DISABLED`.
- **Live updates:** changes made in the workspace emit `notifications/tools/list_changed` and expose `_meta.configRevision` on tool listings and calls.
- Disabling a tool is not a substitute for capability policy: capability rules also guard against direct method paths, field access, and future tools.

## Query protection

Global defaults can be overridden per instance under `query_limits`:

| Setting | Default | Applies to |
| --- | --- | --- |
| `max_query_limit` | `1000` | Maximum `limit` accepted by search, search-read, and similar tools. |
| `max_requested_fields` | `100` | Maximum fields requested in one call. |
| `max_read_ids` | `100` | Maximum record IDs in a read or mutation call. |
| `max_domain_depth` | `8` | Maximum nesting depth of an Odoo domain. |
| `max_domain_terms` | `100` | Maximum terms/clauses in a domain. |
| `max_response_records` | `1000` | Maximum records returned in one response. |
| `max_domain_in_values` | `1000` | Maximum operands in an `in` / `not in` comparator. |

- Every limit must be greater than zero.
- `max_query_limit` cannot exceed `max_response_records`.
- Malformed domains, unsupported operators, oversized queries, and flat clauses such as `["name", "=", "X"]` are rejected before reaching Odoo. Use nested clauses: `[["name", "=", "X"]]`.

## Migrating safely from legacy modes

1. Add `permissions` to one instance at a time.
2. Translate the current mode: `read_only` becomes `allow: ["read"]`; `crud` becomes `allow: ["read", "create", "update", "delete"]`.
3. Add narrower model, operation, field, or method rules as needed.
4. Save or restart, then test one allowed call and one expected denial.
5. Remove `mode` and `allowed_tools` in a later cleanup; they are ignored while `permissions` is present.

## Remote callers

For remote HTTP sessions, RBAC roles apply before tool execution and can deny capabilities or restrict tenants and instances. Capability policy and query protection still apply to the target instance. See [Remote (HTTP) setup](remote.md#3-restrict-callers-with-rbac-and-tenants) and [Authorization](../technical/authorization.md).
