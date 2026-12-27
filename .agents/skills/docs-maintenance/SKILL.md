---
name: docs-maintenance
description: Use when changing configuration, tools, authorization, approvals, remote transport, admin UI, deployment, or any documented behavior, or when updating the Zensical documentation site, README, or admin screenshots. Covers Zensical build, screenshot regeneration, and GitHub Pages deployment.
---

# Documentation Maintenance

`AGENTS.md` is the canonical rule set. The documentation site in `docs/` is
built with Zensical and deployed to GitHub Pages. Keep the site, the README,
and the screenshot set in sync with the code in the same change.

## 1. Source of truth

Check these files before editing documentation:

- `src/config.rs` for configuration structures, defaults, and validation.
- `config.example.json` and `.env.example` for examples.
- `src/tools/catalog.rs` for tool names, descriptions, schemas, and capabilities.
- `src/policy.rs`, `src/risk.rs`, `src/lifecycle/` for policy, risk, approvals,
  idempotency, preview, and verification behavior.
- `src/mcp/http.rs`, `src/secret.rs`, `src/ui_auth.rs` for remote identity,
  redaction, and admin credentials.
- `src/views/` for admin workspace behavior and screenshots.
- `deploy/`, `Dockerfile`, `docker-compose.yml`, `.github/workflows/` for
  deployment and CI/CD.

Never document a behavior that contradicts these sources. If a documented
feature is not implemented (for example, `prompts` are stored but not served
over MCP), state the limitation clearly instead of repeating older claims.

## 2. Where each change belongs

| Change | Update |
| --- | --- |
| Config key, default, validation, runtime file | `docs/technical/configuration.md` and examples in guide pages. |
| Tool added/renamed/removed or capability changed | `docs/technical/tool-catalog.md`, `docs/technical/authorization.md`, and `tools/screenshots/fixtures.json` (tool names must exist in `src/tools/catalog.rs`). |
| Policy, query limits, risk, approvals, mutation lifecycle | `docs/technical/authorization.md`, `docs/technical/mutation-lifecycle.md`, `docs/guide/permissions.md`, `docs/guide/approvals.md`. |
| Odoo transport, retries, error codes | `docs/technical/odoo-compatibility.md`, `docs/technical/tool-catalog.md` error table, `docs/guide/troubleshooting.md`. |
| Remote HTTP transport, API keys, JWT/OAuth, RBAC, tenants | `docs/technical/remote-mcp.md`, `docs/guide/remote.md`, `docs/technical/configuration.md`. |
| Admin UI views, controls, modals, flows | `docs/guide/web-ui.md`, `docs/guide/instances.md`, regenerate screenshots. |
| Secrets, admin password, sessions | `docs/technical/secrets.md`, `docs/guide/web-ui.md`, `docs/guide/troubleshooting.md`. |
| Audit, metrics, logs, endpoints | `docs/technical/audit-observability.md`, `docs/guide/troubleshooting.md`. |
| Docker, Kubernetes, release workflow | `docs/technical/deployment.md` and README quickstart links. |
| Docs tooling, screenshot harness, CI | `docs/technical/development.md` and this skill. |
| New page | Add it to `nav` in `zensical.toml` and link it from a relevant index page. |

The `README.md` stays a concise overview, quickstart, screenshot preview, and
link hub. Do not duplicate long reference content there; link to the docs site.

## 3. Writing rules

- Use relative links between docs pages and `../assets/...` for images from
  nested pages; `assets/...` is only correct from `docs/index.md`.
- Keep headings stable: anchors are validated in strict mode. Check anchor
  links whenever a heading changes.
- Prefer task-oriented steps in `docs/guide/` and contract/precedence details
  in `docs/technical/`.
- Include cross-platform commands where relevant (PowerShell and Bash tabs).
- Do not include real hostnames, credentials, tokens, or internal URLs in
  examples. Use reserved `.example` domains and placeholders.
- Note security consequences for default-deny policy, approvals, redaction,
  and remote exposure.

## 4. Build and validate

```powershell
uvx --with-requirements requirements-docs.txt zensical build --clean --strict
```

- Strict mode fails on invalid links, invalid anchors, and missing images.
- Preview locally with:

```powershell
uvx --with-requirements requirements-docs.txt zensical serve
```

- The toolchain version is pinned in `requirements-docs.txt` and used by
  `.github/workflows/docs.yml`.
- GitHub Pages must be configured once with **Settings → Pages → Source:
  GitHub Actions**. The site URL is `https://dimastriann.github.io/odoo-erp-mcp/`.

## 5. Regenerating admin screenshots

Screenshots are captured from the real frontend in `src/views` using
`tools/screenshots/capture.mjs`:

```powershell
npm --prefix tools/screenshots install
npm --prefix tools/screenshots exec playwright install chromium
node tools/screenshots/capture.mjs
```

- The script serves `src/views` assets with mocked `/api/*` endpoints and
  fictional fixtures from `tools/screenshots/fixtures.json`; it never needs a
  live Odoo server or real credentials.
- The run signs in through the real login form, opens views and the instance
  modal, runs **Test connection**, and writes PNGs to
  `docs/assets/screenshots/`.
- The run fails on page errors, console errors (ignoring the expected initial
  `401` session probe), failed requests, or fixture tools missing from
  `src/tools/catalog.rs`.
- If the bundled Chromium is unavailable the script falls back to installed
  Google Chrome; capturing needs network access to the Vue CDN loaded by
  `src/views/index.html`.
- Update `capture.mjs` when UI interactions, selectors, or views change, and
  update `fixtures.json` when demo data should show new fields.
- Inspect every regenerated image before committing. Keep fictional `.example`
  domains and redacted/placeholder values.

## 6. Verification and commits

- Run the Zensical strict build after any docs or config change.
- Regenerate screenshots when UI changed and review them visually.
- Run the full quality gate from `AGENTS.md` plus
  `node --test src/views/pagination.test.js` before committing.
- Update docs in the same commit as the code behavior they describe when
  practical; keep large standalone docs/site work atomic per `atomic-commit`.
- Never stage `site/`, `.venv/`, `tools/screenshots/node_modules/`, `.env`,
  `config.json`, `approvals.db`, `audit.log.jsonl`, or `ui_credentials.json`.
