# Authorization

Authorization combines tool enablement, typed capability policy, query protection, and — for remote callers — RBAC scopes. This page documents the decision model.

## Capability model

| Capability | Tools |
| --- | --- |
| `read` | All query/CRUD read tools, metadata/semantics tools, reports, aggregation, plan-query, `odoo-list-workflows`, `odoo-list-business-reports`, `odoo-list-instances`, `odoo-preview`, `odoo-refresh-metadata` |
| `create` | `odoo-create`, `odoo-copy`, `odoo-create-batch` |
| `update` | `odoo-update`, `odoo-update-batch` |
| `delete` | `odoo-delete`, `odoo-delete-batch` |
| `workflow` | `odoo-workflow` |
| `approve` | `odoo-list-approvals`, `odoo-approve`, `odoo-reject` |
| `financial` | Reserved for financial policy rules |
| `admin` | Reserved for administrative policy rules |

Tool name, capability, and whether a tool requires an Odoo client or model are defined in `src/tools/catalog.rs`.

## Decision sources

For an Odoo-backed tool call, the following happen in order:

1. **Global tool enablement** — if the tool is in `global_settings.disabled_tools`, return `TOOL_DISABLED`.
2. **Instance resolution** — resolve `instance` by ID or case-insensitive name, or use the active instance. Missing instances return an input error; inactive or unconfigured targets are rejected.
3. **Per-instance tool disablement** — if the tool is in the instance `disabled_tools`, return `TOOL_DISABLED`.
4. **Authorization** — if the instance has `permissions`, evaluate the capability policy; otherwise evaluate legacy `allowed_tools` or `mode`.
5. **Query protection** — validate domain shape, nesting depth, term count, field count, record ID count, requested limits, order clauses, and `in` operand counts against the effective limits.
6. **Risk and approval** — for mutations, assess risk and gate the operation.
7. **Remote RBAC** — for HTTP sessions, RBAC roles and tenant/instance scopes are enforced before tool execution and filter `odoo-list-instances`.

Remote RBAC and instance capability policy are additive: a remote caller must pass both the RBAC role/scope check and the instance policy check.

## Capability policy evaluation

`permissions` is a `CapabilityPermissions` object:

```json
{
  "allow": ["read", "update"],
  "deny": ["delete"],
  "models": {
    "account.move": {
      "allow": ["read"],
      "deny": ["delete"],
      "fields": { "allow": ["name", "state"], "deny": ["payment_state"] },
      "methods": { "action_cancel": "deny" }
    }
  },
  "operations": { "sale_order_confirm": "deny" }
}
```

Evaluation is most-specific-first and stops at the first match:

1. **Field denial.** For the target model, if any requested field is in `fields.deny`, deny. If `fields.allow` is non-empty and any requested field is not listed, deny.
2. **Method.** If the model's `methods` map contains the invoked Odoo method, use that decision.
3. **Operation.** If `operations` contains the operation name, use that decision.
4. **Model capability.** If the model rule's `allow` or `deny` contains the capability, use it (`deny` checked before `allow`).
5. **Instance capability.** If the instance-level `allow` or `deny` contains the capability, use it (`deny` checked before `allow`).

If no rule matches, the request is denied with the explanation `no matching rule; new policies default to deny`. Evaluations return both the decision and the matched rule explanation, which is surfaced in authorization errors and audit events.

## Legacy compatibility

When `permissions` is absent:

| Configuration | Decision |
| --- | --- |
| Non-empty `allowed_tools` | Allow only if the tool name is in the list. |
| `mode: "read_only"` | Allow capabilities equal to `read`. |
| `mode: "crud"` | Allow `read`, `create`, `update`, `delete`. |
| `mode: "inherit"` or `null` | Use `global_settings.default_mode`. |
| Unknown mode | Deny. |

When `permissions` is present, `mode` and `allowed_tools` are ignored completely. Legacy modes never allow `workflow`, `financial`, `admin`, or `approve`.

## Query protection

Configured by `global_settings` and optionally overridden per instance in `query_limits`:

| Limit | Global default | Enforcement |
| --- | --- | --- |
| `max_query_limit` | `1000` | Maximum `limit`; defaults to at most this value. |
| `max_requested_fields` | `100` | Maximum field names in a request. |
| `max_read_ids` | `100` | Maximum record IDs in read and mutation inputs. |
| `max_domain_depth` | `8` | Maximum nesting depth of domain terms. |
| `max_domain_terms` | `100` | Maximum domain clauses and logical operators. |
| `max_response_records` | `1000` | Maximum records accepted from or returned to Odoo. |
| `max_domain_in_values` | `1000` | Maximum values in `in` / `not in` clauses. |

Additional validation:

- Domains must be arrays of nested clauses; flat `[field, op, value]` arrays are rejected.
- Logical operators enforce arity while scanning from the right: `!` needs one following operand, `&` and `|` need two.
- Only allowlisted comparison operators are accepted.
- `order` clauses allow field names, `asc`/`desc`, and comma separation; injection-like tokens are rejected.
- Effective limits must be positive and `max_query_limit ≤ max_response_records`.

## Tool enablement vs capability denial

Disabling a tool hides it from `tools/list` and blocks calls with `TOOL_DISABLED`. Capability policy and RBAC return `PERMISSION_DENIED` with the matched rule explanation and still apply when the tool is enabled. Use capability policy as the security boundary and tool toggles as a surface-control convenience.

## Remote RBAC

`remote_mcp.rbac` maps authenticated principals to roles:

- A principal may hold multiple roles; capabilities are combined.
- Deny in any assigned role wins over allow.
- Unmatched principals receive `default_role`; without one they are denied.
- `principal_tenants` and `principal_instances` restrict visible and callable instances; `odoo-list-instances` is filtered accordingly.
- API keys get a principal subject through `api_key_subjects`; JWT/OAuth principals use `<iss>:<sub>`.

See [Remote MCP and identity](remote-mcp.md) for the full configuration and validation rules.
