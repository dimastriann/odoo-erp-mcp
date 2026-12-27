# Web admin workspace

The admin workspace is served by the gateway at `http://127.0.0.1:3333` by default. It edits `config.json` live, tests Odoo connections, manages approvals, and controls the administrator password. Connection secrets are never returned to the browser after they are saved.

!!! note "Screenshots use demo data"
    All images below come from the real frontend in `src/views`, captured by `tools/screenshots/capture.mjs` with fictional instances on `.example` domains.

## Sign in

Open `http://127.0.0.1:3333` and sign in with `ODOO_MCP_UI_USERNAME` (default `admin`) and `ODOO_MCP_UI_PASSWORD`. If the password variable is unset, a one-time password is printed to stderr at startup.

![Admin workspace login screen](../assets/screenshots/login.png)

The session is stored in an `HttpOnly`, `SameSite=Strict` cookie. Use the eye button to reveal the password field while typing.

## Workspace navigation

The sidebar groups views into **Workspace** (Overview, Instances, Folders), **Tooling** (Tool surface, AI prompts), **Safety** (Approvals), and **Account** (Profile). Counts on each item update live. The top bar shows the server version and a light/dark theme toggle.

- On desktop, the sidebar can be collapsed to icons with the panel button.
- On narrow screens, a mobile bar opens the navigation drawer and exposes the theme toggle.

![Mobile navigation drawer](../assets/screenshots/mobile-navigation.png)

## Overview

The overview summarizes the workspace on one screen:

- **Instances** count with active and inactive breakdown.
- **Tool surface** enabled count, disabled count, and a progress bar with per-capability totals.
- **Default access** mode (`Full access` or `Read only`) and a dropdown to change the global default.
- **Pending approvals** count.
- Instance cards with connection health, URL, database, username, folder, current access mode, RPC transport, per-instance tool overrides, and **Test connection**.
- **Safety posture** panel summarizing the approval gate, redaction, and audit trail.
- **Approval inbox** preview with Approve/Reject for the newest pending request.
- Shortcuts to folders, prompts, the full tool surface, and the approval inbox.

![Admin workspace overview in dark theme](../assets/screenshots/overview-dark.png)

The same workspace in light theme:

![Admin workspace overview in light theme](../assets/screenshots/overview-light.png)

## Instances view

The **Instances** view shows every configured connection with the same search, folder filter, and default access controls. Each card offers:

| Action | Purpose |
| --- | --- |
| **Test connection** | Tests the saved URL, database, username, credential, and transport against Odoo and reports the detected version and latency. |
| **Edit** (pencil) | Opens the instance form. |
| **Disable / Enable** | Toggles whether the instance is active and invalidates its cached client. |
| **Delete** (trash) | Deletes the instance after confirmation. |
| **Test all** | Runs the connection test for every instance in sequence. |

![Instances view with connection test results](../assets/screenshots/instances.png)

## Add or edit an instance

Click **Add instance** or the edit button on a card. The form is split into **Connection** and **Access & guardrails**.

![Edit instance connection section with verified connection](../assets/screenshots/instance-connection.png)

- **Credential source** is a segmented control: *Environment variable* (recommended; stores only the variable name) or *Inline secret* (legacy compatibility; warns about migration).
- **RPC transport** offers Auto (JSON-2 for Odoo 19+), JSON-RPC, or JSON-2.
- **Test connection** sends the unsaved form values to `/api/instances/test`, so you can verify URL, database, credentials, and transport before saving. Results appear in the modal header pill and a status banner.
- **Authorization system** switches between legacy mode (compatible) and capability policy (default deny).
- With capability policy enabled, **Instance capabilities** shows Allow and Deny chips for `read`, `create`, `update`, `delete`, `workflow`, `financial`, `admin`, and `approve`. The same capability cannot be allowed and denied at once.
- **Scoped policy** expands an advanced JSON editor for `models` and `operations` rules.
- **Instance tool overrides** expands a checklist of tools to disable for this instance, even when enabled globally.
- The **Default deny is active** warning explains that unmatched requests are rejected. An empty policy requires explicit confirmation before saving.
- Inline validation rejects malformed scoped JSON, non-object `models`/`operations`, conflicting capability chips, and accidentally empty policies.

![Instance access and guardrails with capability chips and scoped policy editor](../assets/screenshots/instance-policy.png)

See [Instances and folders](instances.md) for field-by-field guidance.

## Folders

Group instances by environment, project, or client. Each folder card shows its description, instance count, and edit/delete actions. Deleting a folder keeps its instances and clears their folder assignment.

![Folders view with three environment folders](../assets/screenshots/folders.png)

## Tool surface

The **Tool surface** view lists all 39 MCP tools with descriptions and capability badges. Use the search box and capability dropdown to find tools, and toggle each tool globally. Globally disabled tools are omitted from `tools/list` and rejected at call time; per-instance overrides add further restrictions.

![Tool surface view with search, capability filter, and toggles](../assets/screenshots/tools.png)

## AI prompts

The **AI prompts** view stores reusable instructions in `config.json` under `prompts`. You can add, edit, or delete prompts.

![AI prompts view with reusable instructions](../assets/screenshots/prompts.png)

!!! warning "Prompt exposure"
    The MCP endpoint currently advertises only the `tools` capability. Prompts saved here are persisted with the workspace configuration but are not yet served through `prompts/list` or `prompts/get`; reference them from your own client instructions if needed.

## Approvals

The **Approvals** view lists pending and historical approval requests newest first. Each card shows the operation, model, instance, target record count and IDs, operation class, redacted values or workflow arguments, risk level and reason, requester, request and expiry times, and Approve/Reject actions for pending requests.

![Approval inbox with pending and approved requests](../assets/screenshots/approvals.png)

See [Approvals](approvals.md) for approval policy, expiry, retries, and chat approvals.

## Profile

The **Profile** view shows the administrator identity, credential source, and session controls:

- **Change password** requires the current password, a new password of 12 to 256 characters, and confirmation. A strength meter gives feedback. On success, the stored password hash replaces `ODOO_MCP_UI_PASSWORD` for later starts, the current session is rotated, and all other sessions are signed out.
- **Session security** shows the cookie flags, UI bind address, active session count, and credential source.
- **Sign out all** revokes every local admin session, including the current one.
- **Workspace access** summarizes the primary instance's active capabilities and tool count.

![Administrator profile with password change and session security](../assets/screenshots/profile.png)

Passwords are stored as a salted hash in `ui_credentials.json` beside `config.json` and never returned by the API. Delete that file to fall back to `ODOO_MCP_UI_PASSWORD`.

## Live configuration behaviour

- Changes made in the workspace are saved to `config.json` immediately and emit `notifications/tools/list_changed` to connected MCP clients. Cached Odoo clients are invalidated for edited, deleted, or toggled instances.
- Direct edits to `config.json` still require a server restart.
- If the UI port is busy, startup retries briefly, then logs a warning and keeps the MCP transports running without the workspace.
- To expose the workspace beyond loopback, set `ODOO_MCP_UI_BIND` and place it behind HTTPS.
