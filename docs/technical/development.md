# Development and docs

## Prerequisites

- Rust 1.88 or newer with `rustfmt` and `clippy`.
- Node.js for the pagination helper test and the documentation screenshot harness.
- Python 3 with `uv`/`uvx` (or pip) for building the Zensical documentation site.

## Quality gate

Run before every commit (see `AGENTS.md`):

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo check --all-targets --all-features
cargo build --all-targets --all-features
node --test src/views/pagination.test.js
```

- Before release or version-tag commits, also run `cargo build --release --all-targets --all-features`.
- Fix failures instead of adding unapproved `#[allow(...)]` attributes.
- Tests use `src/test_support.rs` and mocked Odoo servers; no live Odoo instance is required.
- UI contract tests in `src/views/web_ui.rs` assert required controls and behaviors, secret redaction, and that native `<select>` elements are not used.
- The pagination helper has its own JavaScript tests in `src/views/pagination.test.js`.

## Source layout

```text
src/
├── mcp/          # Stdio loop, HTTP transport, MCP core, runtime, elicitation
├── odoo/         # JSON-RPC and JSON-2 clients, client manager, retry policy
├── tools/        # Catalog, typed arguments, executor, protection, results
├── lifecycle/    # Operation, preview, approval, idempotency, verification
├── views/        # Admin workspace HTML, Vue app, CSS, pagination helper, Axum routes
├── analytics.rs  # Protected aggregation and business reports
├── audit.rs      # Hash-chained audit log
├── config.rs     # Configuration, validation, persistence
├── context.rs    # Typed request context and identity
├── domain.rs     # Odoo domain parsing and validation
├── error.rs      # Typed errors and stable wire codes
├── intent.rs     # Typed natural-language query intent
├── main.rs       # Bootstrap
├── metadata.rs   # TTL metadata cache
├── observability.rs # Metrics, logs, spans
├── planner.rs    # Read-only query planning
├── policy.rs     # Capabilities and policy evaluation
├── risk.rs       # Risk assessment
├── secret.rs     # Redacted secrets and environment provider
├── ui_auth.rs    # Admin password hashing and validation
├── workflows.rs  # Curated workflow registry
└── views/        # Admin workspace assets
```

Additional repository paths:

| Path | Purpose |
| --- | --- |
| `config.example.json` | Complete configuration template. |
| `deploy/k8s/` | Kubernetes manifests. |
| `Dockerfile`, `docker-compose.yml` | Container build and local production-like compose. |
| `tools/screenshots/` | Deterministic Playwright screenshot harness and demo fixtures. |
| `docs/` | Zensical documentation sources. |
| `zensical.toml` | Zensical site and navigation configuration. |
| `requirements-docs.txt` | Pinned documentation toolchain (`zensical==0.1.8`). |
| `.github/workflows/` | CI, release, and documentation deployment workflows. |

## Building the documentation

The site is generated with [Zensical](https://zensical.org/) from `docs/` and configured in `zensical.toml`.

```powershell
uvx --with-requirements requirements-docs.txt zensical build --clean --strict
uvx --with-requirements requirements-docs.txt zensical serve
```

- `serve` starts a live preview at `http://localhost:8000` and rebuilds on change.
- `--strict` turns link and anchor warnings into build failures; CI uses it.
- The built site is written to `site/` (ignored by git).

### Publishing to GitHub Pages

`.github/workflows/docs.yml`:

- Runs on pushes and pull requests touching `docs/**`, `zensical.toml`, `requirements-docs.txt`, or the workflow itself, plus manual dispatch.
- Builds with the pinned Zensical version (`pip install -r requirements-docs.txt`, `zensical build --clean --strict`).
- Deploys the `site` artifact on pushes to `main` using `actions/configure-pages`, `actions/upload-pages-artifact`, and `actions/deploy-pages`, with `pages: write` and `id-token: write` permissions and a `github-pages` environment.

Repository prerequisite: in **Settings → Pages**, set **Build and deployment → Source** to **GitHub Actions** once. The configured `site_url` is `https://dimastriann.github.io/odoo-erp-mcp/`.

## Regenerating admin screenshots

Screenshots in `docs/assets/screenshots/` are produced from the real frontend assets in `src/views` by `tools/screenshots/capture.mjs`:

1. The script starts a local Node HTTP server serving `index.html`, `app.js`, `pagination.js`, and `styles.css`, and mocking `/api/version`, `/api/login`, `/api/config`, `/api/tools`, `/api/approvals`, `/api/profile`, and `/api/instances/test`.
2. Demo data comes from `tools/screenshots/fixtures.json`: fictional instances on `.example` domains, folders, prompts, tools, and approvals. The script validates that every fixture tool exists in `src/tools/catalog.rs`.
3. Playwright drives the real interface — signing in through the login form, clicking views, opening the instance modal, running **Test connection** — and writes PNGs to `docs/assets/screenshots/`.
4. The run fails if the browser reports console errors (other than the expected initial `401` session probe), page errors, or failed requests.

Setup and run:

```powershell
npm --prefix tools/screenshots install
npm --prefix tools/screenshots exec playwright install chromium
node tools/screenshots/capture.mjs
```

- The script uses Playwright's bundled Chromium; if it is not installed, it falls back to an installed Google Chrome via `channel: 'chrome'`.
- The page loads Vue from `https://cdn.jsdelivr.net/npm/vue@3.2.31/...` exactly like the production page, so capturing requires network access to jsDelivr.
- Never put real Odoo URLs, internal hostnames, or credentials in fixtures. Use reserved `.example` domains and clearly fake values.
- After changing the admin UI, review every regenerated image before committing. Keep screenshots in sync with the UI they document.

## Documentation maintenance

When behavior changes, update the docs in the same change:

| Change | Update |
| --- | --- |
| New or changed `config.json` key, default, or validation rule | `docs/technical/configuration.md`, plus guide pages with examples. |
| New, renamed, or removed tool, or capability mapping change | `docs/technical/tool-catalog.md`, `docs/technical/authorization.md`, and the `tools` fixture in `tools/screenshots/fixtures.json` (keep names in sync with `src/tools/catalog.rs`). |
| Policy, query-limit, risk, or approval behavior | `docs/technical/authorization.md`, `docs/technical/mutation-lifecycle.md`, and the matching guide pages. |
| Admin UI views, controls, or flows | `docs/guide/web-ui.md`, regenerate screenshots, and update `tools/screenshots/capture.mjs` if interaction changes. |
| Remote transport, auth, RBAC, or tenant behavior | `docs/technical/remote-mcp.md`, `docs/guide/remote.md`, and `docs/technical/configuration.md`. |
| Odoo transport, retry, or error-code changes | `docs/technical/odoo-compatibility.md` and error tables in the guide. |
| Deployment, Docker, Kubernetes, or workflow changes | `docs/technical/deployment.md` (and `README.md` quickstart links). |
| New documentation page | Add it to `nav` in `zensical.toml` and link it from a relevant index page. |

Before committing docs changes:

1. Run `uvx --with-requirements requirements-docs.txt zensical build --clean --strict` and fix all warnings.
2. Regenerate screenshots when the UI changed and inspect the output.
3. Run the full quality gate.
4. Update `README.md` if the top-level quickstart, screenshots, or links changed.

See `.agents/skills/docs-maintenance/SKILL.md` for the reusable procedure.
