# Tool catalog

The gateway exposes 39 MCP tools. `odoo-list-instances` reports the current tool availability; `tools/list` omits tools disabled in `global_settings.disabled_tools`. Each tool has a typed JSON schema in `src/tools/catalog.rs`, and tool names are validated against a typed enum.

## Common arguments and conventions

- **`instance`** (optional on Odoo-backed tools): instance ID or case-insensitive name. Omitted selects the active instance.
- **`model`**: Odoo model technical name, for example `res.partner`.
- **Domain**: an array of nested clauses such as `[["is_company", "=", true]]`. Flat clauses are rejected. Supported operators: `=`, `!=`, `>`, `>=`, `<`, `<=`, `=?`, `=like`, `like`, `not like`, `=ilike`, `ilike`, `not ilike`, `in`, `not in`, `child_of`, `parent_of`, `any`, `not any`, `any!`, plus prefix logical operators `&`, `|`, `!` with strict arity.
- **Pagination**: search tools accept `offset`, `limit`, `order`, and `include_total`. Responses use an envelope with `items`, `offset`, `limit`, `has_more`, and optional `total`. Omitting `limit` applies a safe default bounded by configured limits.
- **Mutations** accept optional `idempotency_key` (1–256 characters) and `approval_id` (from a prior `approval_required` result).
- **Context** (optional): allowlisted keys only — `lang`, `tz` (strings), `active_test` (boolean), `company_id` (integer), `allowed_company_ids` (integer array), and `default_*` keys. Maps are bounded by `max_context_keys` and `max_context_bytes`; unsupported keys are rejected.
- **Result envelope**: successful calls return JSON in MCP `content`; failures set `isError` and include `{ "success": false, "error": { "code", "message", "retryable" } }`. Results carry `_meta.configRevision`.
- **Capability** determines policy evaluation, not tool visibility (see [Authorization](authorization.md)).

## Query and CRUD

| Tool | Capability | Description |
| --- | --- | --- |
| `odoo-search-read` | `read` | Search and retrieve records from Odoo. |
| `odoo-search-count` | `read` | Get the count of records matching a domain. |
| `odoo-read-group` | `read` | Get aggregated data from Odoo. |
| `odoo-search` | `read` | Search for records and return only their IDs. |
| `odoo-read` | `read` | Read specific records by their IDs. |
| `odoo-get-metadata` | `read` | Get field definitions and metadata for a model. |
| `odoo-get-server-info` | `read` | Return the Odoo server version and selected RPC transport. |
| `odoo-list-models` | `read` | List Odoo models with pagination. |
| `odoo-check-access` | `read` | Check model and record access for the current Odoo user. |
| `odoo-onchange` | `read` | Evaluate Odoo onchange logic without writing records. |
| `odoo-name-search` | `read` | Search record display names for relation pickers. |
| `odoo-get-views` | `read` | Read model view definitions. |
| `odoo-list-reports` | `read` | List available Odoo reports. |
| `odoo-render-report` | `read` | Render an Odoo report as HTML or base64 PDF (bounded by `max_report_bytes`). |

## Mutations and batches

| Tool | Capability | Description |
| --- | --- | --- |
| `odoo-create` | `create` | Create a new record. |
| `odoo-copy` | `create` | Duplicate an existing record. |
| `odoo-update` | `update` | Update an existing record. |
| `odoo-delete` | `delete` | Delete records. |
| `odoo-create-batch` | `create` | Create multiple records; all-or-nothing per Odoo create call with per-item verification. |
| `odoo-update-batch` | `update` | Update multiple records with per-record results (partial results possible). |
| `odoo-delete-batch` | `delete` | Delete multiple records with per-id results (partial results possible). |
| `odoo-preview` | `read` | Preview a create, update, or delete operation without writing to Odoo. |

All mutations pass risk and approval checks before execution. See [Mutation lifecycle](mutation-lifecycle.md).

## Semantics and metadata

| Tool | Capability | Description |
| --- | --- | --- |
| `odoo-get-model-schema` | `read` | Typed field metadata, required fields, relations, enums, and access for a model. |
| `odoo-get-relations` | `read` | Outgoing and optional incoming relational fields for a model. |
| `odoo-get-enum-values` | `read` | Selection values for one field or all enum fields on a model. |
| `odoo-get-required-fields` | `read` | Required fields for a model. |
| `odoo-refresh-metadata` | `read` | Invalidate cached metadata for one model or all models. |
| `odoo-find-relation-path` | `read` | Find a relationship path between two models using the metadata graph. |
| `odoo-explain-relation` | `read` | Explain a relationship path between two models in human-readable form. |

Metadata results are cached per instance and model for `metadata_cache_ttl_secs`; `odoo-refresh-metadata` forces a refresh.

## Workflows

| Tool | Capability | Description |
| --- | --- | --- |
| `odoo-list-workflows` | `read` | List curated workflow names, target models, methods, and arguments. Does not contact Odoo. |
| `odoo-workflow` | `workflow` | Execute a curated business action. High risk; requires approval under the default policy. |

Curated workflows: `sale_order_confirm`, `sale_order_cancel`, `invoice_post`, `account_move_cancel`, `stock_picking_validate`, `purchase_order_confirm`, `purchase_order_cancel`, and `post_sale_order_message` (requires `body`, optional `subtype_xmlid`). The tool validates the target model, method, IDs, and arguments against the workflow definition before execution.

## Analytics, reports, and query planning

| Tool | Capability | Description |
| --- | --- | --- |
| `odoo-aggregate` | `read` | Protected `read_group` aggregation with typed group-by fields, metrics, and optional company context. |
| `odoo-list-business-reports` | `read` | List curated business reports and their target models. |
| `odoo-business-report` | `read` | Run a curated business report with optional parameters, date range, and company context. |
| `odoo-plan-query` | `read` | Compile a typed, read-only natural-language query intent into a validated plan with resolved models, fields, relationship paths, domain, explanation, and cost estimate. |

Business reports cover sales, inventory, CRM, accounting, and purchasing: `sales_summary`, `sales_revenue`, `pending_sales_orders`, `top_customers`, `crm_pipeline`, `inventory_summary`, `account_receivable`, `account_payable`, `inactive_customers`, `current_stock`, `low_stock`, `reserved_stock`, `pending_deliveries`, `crm_leads`, `crm_conversion`, `customer_activity`, `overdue_invoices`, `cash_flow`, `supplier_summary`, `supplier_prices`, and `purchase_pending`. Reports accept `company_id`, resolve its currency, and return the effective date range and timezone.

## Instances and approvals

| Tool | Capability | Local only | Description |
| --- | --- | --- | --- |
| `odoo-list-instances` | `read` | Yes | List configured instances, folders, active state, transport, and tool availability without contacting Odoo. Remote callers see only RBAC-permitted instances. |
| `odoo-list-approvals` | `approve` | Yes | List approval requests owned by the current actor, optionally filtered by state. |
| `odoo-approve` | `approve` | Yes | Approve a pending request owned by the current actor. |
| `odoo-reject` | `approve` | Yes | Reject a pending request owned by the current actor. |

Local-only tools do not require an Odoo client. The approval tools require the `approve` capability; legacy `crud` and `read_only` modes do not grant it.

## Error codes

| Code | Meaning |
| --- | --- |
| `INVALID_ARGUMENTS` | Malformed tool arguments, domain, fields, order clause, or limits. |
| `PERMISSION_DENIED` | Capability policy, legacy mode, or RBAC denied the request. |
| `TOOL_DISABLED` | Tool disabled globally or for the target instance. |
| `AUTHENTICATION_FAILED` | Odoo rejected the credentials. |
| `ODOO_ACCESS_ERROR` / `ODOO_VALIDATION_ERROR` | Odoo access or business validation error. |
| `TRANSPORT_ERROR` / `TIMEOUT` / `PROTOCOL_ERROR` | Communication failure, timeout, or invalid response envelope. Retryable when safe read-only. |
| `VERIFICATION_FAILED` | Mutation executed but post-action verification failed. |
| `CONFIGURATION_ERROR` / `INTERNAL_ERROR` | Server-side configuration or internal failure. |

Approval-gated calls are normal tool results containing an `approval_required` payload, not transport errors. See [Odoo compatibility](odoo-compatibility.md#error-contract) for retryability details.
