# Configuration reference

The gateway reads a single JSON configuration file. Location rules:

1. `ODOO_MCP_CONFIG_PATH` when set.
2. Debug builds (`cargo run`): `config.json` in the repository root.
3. Release builds: `config.json` beside the executable.

A missing file is replaced with a default empty configuration. A `.env` file in the configuration directory is loaded before the file is parsed. Secret values referenced by `password_env` are resolved from the environment at load time; a missing variable aborts startup. Configuration is validated after secret resolution and before any listener starts. Saving validates again and writes `password` as an empty string for environment-backed instances.

Runtime state files live beside `config.json`:

| File | Purpose |
| --- | --- |
| `approvals.db` (+ `-wal`, `-shm`) | SQLite approval requests and decisions. |
| `approvals.json.migrated` | Renamed legacy approval file after one-time import. |
| `audit.log.jsonl` | Hash-chained audit events. |
| `ui_credentials.json` (+ `ui_credentials.tmp`) | Salted admin password hash after a password change. |

## Top-level structure

```json
{
  "global_settings": { },
  "tenants": [],
  "folders": [],
  "instances": [],
  "prompts": []
}
```

`instances` and `prompts` are required keys (use `[]` when empty); everything else has defaults.

## `global_settings`

| Key | Type | Default | Validation / notes |
| --- | --- | --- | --- |
| `default_mode` | string | `"crud"` | `crud` or `read_only`; used when an instance mode is `inherit` or absent and no capability policy exists. |
| `rpc_connection_timeout_secs` | integer | `10` | Must be greater than zero. |
| `rpc_request_timeout_secs` | integer | `30` | Must be greater than zero. |
| `rpc_max_response_bytes` | integer | `10485760` | Must be greater than zero. |
| `max_query_limit` | integer | `1000` | Must be greater than zero and ≤ `max_response_records`. |
| `max_requested_fields` | integer | `100` | Must be greater than zero. |
| `max_read_ids` | integer | `100` | Must be greater than zero. |
| `max_domain_depth` | integer | `8` | Must be greater than zero. |
| `max_domain_terms` | integer | `100` | Must be greater than zero. |
| `max_response_records` | integer | `1000` | Must be greater than zero. |
| `max_domain_in_values` | integer | `1000` | Must be greater than zero. |
| `approval_ttl_secs` | integer | `900` | Must be greater than zero. |
| `max_context_keys` | integer | `32` | Must be greater than zero. |
| `max_context_bytes` | integer | `8192` | Must be greater than zero. |
| `max_batch_size` | integer | `100` | Must be greater than zero. |
| `max_report_bytes` | integer | `10485760` | Must be greater than zero. |
| `audit_retention_events` | integer | `10000` | Must be greater than zero. |
| `metadata_cache_ttl_secs` | integer | `300` | Must be greater than zero. |
| `max_metadata_fields` | integer | `500` | Must be greater than zero. |
| `disabled_tools` | string array | `[]` | Every name must be a known tool; duplicates (case-insensitive) are rejected. |
| `remote_mcp` | object | see below | Validated even when disabled for bind address; stricter checks when enabled. |

### `remote_mcp`

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | boolean | `false` | Starts the HTTP transport when `true`. |
| `bind_address` | string | `"127.0.0.1:3334"` | Must parse as a socket address. Non-loopback addresses require HTTPS or `X-Forwarded-Proto: https`. |
| `api_key_env` | string or null | `null` | Legacy scalar API-key environment variable. |
| `api_key_envs` | string array | `[]` | API-key environment variables; names must be non-empty, unique, and not duplicated across both fields. |
| `rate_limit_per_minute` | integer | `120` | Must be greater than zero when enabled. |
| `max_request_bytes` | integer | `1048576` | Must be greater than zero when enabled. |
| `max_sessions` | integer | `256` | Must be greater than zero when enabled. |
| `session_ttl_secs` | integer | `3600` | Must be greater than zero when enabled. |
| `jwt_hs256_secret_env` | string or null | `null` | Environment variable holding an HS256 secret. |
| `oauth` | object or null | `null` | `issuer`, `audience`, `jwks_url`; issuer and JWKS URL must use `https://`. |
| `rbac` | object or null | `null` | Roles, principals, API-key subjects, tenant and instance scopes. |

When `enabled` is `true`, at least one API-key environment variable, JWT secret variable, or OAuth block is required.

#### `rbac`

| Key | Type | Notes |
| --- | --- | --- |
| `default_role` | string or null | Must reference a defined role. Unmatched principals use it; if absent, they are denied. |
| `roles` | object | Map role name → `{ "allow": [capability], "deny": [capability] }`. Role names must be non-empty. |
| `principals` | object | Map principal subject (`<iss>:<sub>` or an API-key subject string) → non-empty list of defined role names. |
| `api_key_subjects` | object | Map API-key environment variable name → subject string. Environment name must be listed in `api_key_envs`/`api_key_env`; subject must be non-empty. |
| `principal_tenants` | object | Map subject → tenant id; tenant must exist. |
| `principal_instances` | object | Map subject → non-empty list of instance IDs or names; each must exist. |

## `instances[]`

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `id` | string | required | Unique identifier; the workspace generates one when omitted. |
| `name` | string | required | Display name used by the `instance` tool argument. |
| `url` | string | required | Odoo base URL. |
| `db` | string | required | Odoo database. |
| `username` | string | required | Odoo username. |
| `password` | string | `""` | Legacy inline password or API key. Emits a migration warning when used without `password_env`. |
| `password_env` | string or null | `null` | Environment variable name resolved at load; wins over `password`; never written back as plaintext. |
| `active` | boolean | required | Makes the instance the default target when `instance` is omitted. |
| `rpc_transport` | string | `"auto"` | `auto`, `jsonrpc` (alias `json_rpc`), or `json2` (alias `json_2`). |
| `disabled_tools` | string array or null | `null` | Known tool names, no case-insensitive duplicates. |
| `folder_id` | string or null | `null` | Must reference an existing folder. |
| `mode` | string or null | `null` | `inherit`, `crud`, or `read_only`; ignored when `permissions` is present. |
| `allowed_tools` | string array or null | `null` | Legacy allowlist; non-empty list overrides legacy mode when `permissions` is absent. |
| `permissions` | object or null | `null` | Capability policy; presence switches the instance to default-deny evaluation. |
| `query_limits` | object or null | `null` | Partial overrides of the global query limits. |
| `approval_policy` | object | `{mode: "required", min_risk: "high"}` | See below. |
| `risk_policy` | object | empty overrides + default bulk thresholds | See below. |
| `tenant_id` | string or null | `null` | Required for every instance when `tenants` is non-empty; must reference a defined tenant. |

### `permissions`

```json
{
  "allow": ["read", "create", "update", "workflow", "approve"],
  "deny": ["delete"],
  "models": {
    "account.move": {
      "allow": ["read"],
      "deny": ["delete"],
      "fields": { "allow": ["name", "state"], "deny": ["payment_state"] },
      "methods": { "action_cancel": "deny" }
    }
  },
  "operations": { "sale_order_confirm": "allow" }
}
```

- Capabilities: `read`, `create`, `update`, `delete`, `workflow`, `financial`, `admin`, `approve`.
- Rule decisions: `"allow"` or `"deny"`.
- Evaluation precedence: field denial → method → operation → model capability → instance capability; deny wins within a scope; no match means deny. See [Authorization](authorization.md).

### `query_limits`

Any subset of: `max_query_limit`, `max_requested_fields`, `max_read_ids`, `max_domain_depth`, `max_domain_terms`, `max_response_records`, `max_domain_in_values`. Omitted values inherit from `global_settings`. The effective values must satisfy the same positive/consistency rules as global settings (`max_query_limit ≤ max_response_records`).

### `approval_policy`

| Key | Values | Default |
| --- | --- | --- |
| `mode` | `required`, `disabled` | `required` |
| `min_risk` | `low`, `medium`, `high`, `critical` | `high` |

### `risk_policy`

| Key | Type | Default |
| --- | --- | --- |
| `models` | map model → risk level | `{}` |
| `fields` | map model → map field → risk level | `{}` |
| `bulk.medium` | integer | `10` |
| `bulk.high` | integer | `100` |
| `bulk.critical` | integer | `1000` |

See [Mutation lifecycle](mutation-lifecycle.md) for how risk is assessed.

## `folders[]`

```json
{ "id": "f-production", "name": "Production", "description": "Live ERP" }
```

`id` and `name` are required, non-empty, and unique (case-insensitive). `description` defaults to an empty string. Folders are single-level.

## `prompts[]`

```json
{ "id": "prompt-month-end", "name": "Month-end close checklist", "content": "..." }
```

Stored and edited by the admin workspace. The MCP endpoint currently advertises only the `tools` capability; prompts are not yet served via MCP.

## `tenants[]`

```json
{ "id": "tenant-a", "name": "Tenant A", "secret_envs": ["TENANT_A_ODOO_PASSWORD"] }
```

- `id` and `name` are required, non-empty, and unique by id (case-insensitive).
- `secret_envs` names must be non-empty.
- When `tenants` is non-empty, every instance must declare `tenant_id`.
- If a tenant lists `secret_envs`, every instance of that tenant must use a `password_env` from that list.

## Full example

A complete, valid template (with capability policy, query limits, approval and risk policy, remote settings) is maintained in [`config.example.json`](https://github.com/dimastriann/odoo-erp-mcp/blob/main/config.example.json).
