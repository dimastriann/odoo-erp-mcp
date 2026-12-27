# Secrets and credentials

Credentials are handled at four boundaries: Odoo instance credentials, remote transport credentials, the admin password, and the admin session cookie. None are logged, serialized, or returned to browsers.

## Odoo instance credentials

### Environment-backed (recommended)

1. `config.json` stores only `password_env: "VARIABLE_NAME"`.
2. At startup, `.env` from the configuration directory is loaded, then every `password_env` is resolved from the process environment.
3. Missing variables abort startup with an error naming the variable and instance.
4. The resolved value is held in a `SecretString` in memory only. `Config::save` writes `password: ""` for environment-backed instances.
5. Test-connection requests resolve credentials with the same rules; an existing saved secret can be reused without re-entering it.

### Inline (legacy)

`password` is still accepted for compatibility and emits a startup warning. Inline secrets are written to `config.json` as provided and should be migrated to environment variables. In the admin workspace, switching an instance from environment-backed to inline requires entering a new secret; leaving a blank inline field while editing preserves the existing value.

### Redaction guarantees

- `SecretString` `Debug` and `Serialize` output is redacted.
- `GET /api/config` returns `password: ""` and `has_password: true` for every instance.
- Admin workspace responses are built through `redacted_config_value`.
- Authorization and connection errors never include secret values.
- Audit details redact keys containing `password`, `secret`, `token`, `api_key`, `apikey`, `authorization`, or `cookie`, and truncate long strings to 512 characters. Approval summaries redact the same sensitive keys and keep at most 50 record IDs.

### File permissions

Restrict `.env` and `config.json` to the service account. On Unix use `0600`; on Windows restrict ACLs to the service account and administrators. Startup warns when configuration permissions are broader than expected. Kubernetes deployments load secrets from a Secret via `envFrom` rather than a config file.

### Rotation

- Odoo password/API key: update the environment variable or `.env`, then restart the process.
- Remote API keys: see the two-key rotation in [Remote MCP and identity](remote-mcp.md#api-keys).
- Admin password: change it in the Profile view; no restart is required.

## Remote transport credentials

- API keys are read from environment variables listed in `api_key_envs` (or `api_key_env`). Only SHA-256 hashes are retained in memory and compared in constant time.
- HS256 JWT secrets and OAuth configuration are read from environment variables; tokens are validated in memory and never logged.
- If an API-key or JWT environment variable is missing or empty, the remote transport is disabled with a stderr message; if OAuth JWKS cannot be fetched at startup, it fails closed.
- Sessions are bound to the authenticated credential hash. Other credentials cannot use or delete those sessions.

## Admin password and sessions

- The initial password comes from `ODOO_MCP_UI_PASSWORD`; if unset, a one-time UUID password is generated and printed to stderr.
- Changing the password in **Profile** validates: current password matches, new password is 12 to 256 characters, not all whitespace, and different from the current password.
- The stored credential format (`ui_credentials.json`, version 1) contains a random salt and an iterated SHA-256 hash (210,000 rounds in release builds; 500 in tests). The plaintext password is never returned or written.
- Writes use a temporary file (`ui_credentials.tmp`) and the stored hash overrides `ODOO_MCP_UI_PASSWORD` on later starts. Delete `ui_credentials.json` to revert to the environment password.
- On change, the current session is rotated and every other admin session is cleared. **Sign out all** revokes all sessions including the current one.
- Sessions are in-memory; a process restart signs everyone out.
- The session cookie (`odoo_mcp_session`) is `HttpOnly`, `SameSite=Strict`, and has no `Secure` flag because the default UI is local HTTP. Expose the UI beyond loopback only behind HTTPS.

## Workspace responses

- `/api/profile` returns username, credential source (`environment` or `stored`), active session count, UI bind address, and version — never a password or hash.
- `/api/profile/password` errors use the structured `{ ok: false, error: { code, message } }` shape.
- `audit.log.jsonl`, `approvals.db`, `ui_credentials.json`, and `.env` are excluded from version control.
