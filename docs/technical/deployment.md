# Deployment

The gateway ships as a single self-contained executable with Docker and Kubernetes examples. Whatever the target, keep `config.json`, `.env`, and runtime state files (`approvals.db`, `audit.log.jsonl`, `ui_credentials.json`) writable by the service account and out of version control.

## Release binaries

`.github/workflows/release.yml` runs on `v*` tags and manual dispatch, building:

| Platform | Target | Artifact |
| --- | --- | --- |
| Linux | `x86_64-unknown-linux-gnu` | `odoo-erp-mcp-linux-<version>` |
| Windows | `x86_64-pc-windows-msvc` | `odoo-erp-mcp-windows-<version>.exe` |
| macOS (Apple Silicon) | `aarch64-apple-darwin` | `odoo-erp-mcp-macos-<version>` |

Artifacts are attached to a GitHub Release. To build locally: `cargo build --release`; the binary is written to `target/release/` (or `target\release\` on Windows).

### Manual deployment folder

```text
odoo-mcp/
├── .env
├── config.json
└── odoo-erp-mcp(.exe)
```

![Example release folder with .env, config.json, and the executable](../assets/screenshots/release-folder-layout.png)

1. Copy the executable into a dedicated folder.
2. Put `.env` beside it so UI credentials and `password_env` values are found regardless of the client's working directory.
3. Copy `config.example.json` to `config.json` and edit it, or complete configuration through the admin workspace on first run.
4. Point MCP clients at the executable's absolute path.

## Environment variables

| Variable | Default | Notes |
| --- | --- | --- |
| `ODOO_MCP_CONFIG_PATH` | debug: repo root; release: executable directory | Use `/data/config.json` in containers. Runtime state is stored beside it. |
| `ODOO_MCP_UI_USERNAME` | `admin` | Admin workspace username. |
| `ODOO_MCP_UI_PASSWORD` | generated one-time UUID printed to stderr | Overridden by `ui_credentials.json` once the password is changed. |
| `ODOO_MCP_UI_BIND` | `127.0.0.1:3333` | Use `0.0.0.0:3333` in containers. |
| `ODOO_MCP_REMOTE_API_KEY*` | — | Example names referenced by `remote_mcp.api_key_envs`; set the actual values. |
| `ODOO_MCP_REMOTE_JWT_SECRET` | — | Example name referenced by `remote_mcp.jwt_hs256_secret_env`. |
| `<instance password env>` | required | One per `password_env` in `instances`. |

## Docker

The `Dockerfile` is a two-stage build:

- Builder: `rust:1.88-bookworm`, `cargo build --release --locked`.
- Runtime: `debian:bookworm-slim` with `ca-certificates` and `libssl3`, a system user (`uid 10001`, home `/data`), binary at `/usr/local/bin/odoo-erp-mcp`.
- `ODOO_MCP_CONFIG_PATH=/data/config.json`, `VOLUME ["/data"]`, `EXPOSE 3333 3334`.

`docker-compose.yml` runs the image with:

- `stdin_open: true` (the stdio loop owns the process lifetime; use `docker run -i` without Compose).
- `env_file: .env`, `ODOO_MCP_CONFIG_PATH=/data/config.json`, `ODOO_MCP_UI_BIND=0.0.0.0:3333`.
- Published ports bound to loopback: `127.0.0.1:3333:3333` and `127.0.0.1:3334:3334`.
- `./data:/data` volume, `read_only: true`, `no-new-privileges:true`, `tmpfs: /tmp`.

### Steps

1. Create the data directory and configuration:

    ```bash
    mkdir -p data
    cp config.example.json data/config.json
    ```

2. For containers, configure the remote listener inside `data/config.json`:

    ```json
    "remote_mcp": {
      "enabled": true,
      "bind_address": "0.0.0.0:3334"
    }
    ```

    Ensure at least one credential source is configured and set its environment variable, for example in `.env`:

    ```dotenv
    ODOO_MCP_UI_USERNAME=admin
    ODOO_MCP_UI_PASSWORD=replace-with-a-strong-password
    ODOO_MCP_REMOTE_API_KEY=replace-with-a-long-random-key
    ```

3. Start:

    ```bash
    docker compose up --build -d
    ```

4. Put a TLS-terminating reverse proxy in front of `127.0.0.1:3334` for `/mcp`. Do not expose the published ports directly.

The container runs with a read-only root filesystem; only `/data` (and `/tmp`) is writable. Keep `config.json`, `.env`, and runtime state under `/data`.

## Kubernetes

Manifests live in `deploy/k8s`:

| File | Contents |
| --- | --- |
| `namespace.yaml` | `odoo-erp-mcp` namespace. |
| `pvc.yaml` | Persistent volume claim for `/data`. |
| `configmap.yaml` | `config.json` embedded with remote MCP enabled on `0.0.0.0:3334`. |
| `secret.example.yaml` | Example Secret with UI and remote credentials. |
| `deployment.yaml` | Single replica, non-root uid/gid `10001`, `seccompProfile: RuntimeDefault`, read-only root filesystem, dropped capabilities, no privilege escalation. |
| `service.yaml` | ClusterIP service exposing `ui` (3333) and `mcp` (3334). |
| `ingress.yaml` | nginx Ingress for host `mcp.example.com`, path `/mcp`, TLS secret, 1 MiB body-size annotation. |

Deployment details:

- Image: `odoo-erp-mcp:0.12.0` in the example manifest is a placeholder; replace it with the release you deploy.
- Env: `ODOO_MCP_CONFIG_PATH=/data/config.json`, `ODOO_MCP_UI_BIND=0.0.0.0:3333`, plus `envFrom` the `odoo-erp-mcp-secrets` Secret.
- Mounts: PVC at `/data`, ConfigMap `config.json` at `/data/config.json` via `subPath`, emptyDir at `/tmp`.
- Probes: readiness `GET /ready` on port `ui`; liveness `GET /health` on port `ui`.
- Resources: requests `100m` CPU / `128Mi` memory; limits `1` CPU / `512Mi` memory.

### Apply and configure

1. Edit `deploy/k8s/configmap.yaml` with your instances and tenants.
2. Create the Secret (copy `secret.example.yaml`, replace placeholder values):

    ```bash
    kubectl apply -f deploy/k8s/namespace.yaml
    kubectl apply -f deploy/k8s/secret.example.yaml
    kubectl apply -k deploy/k8s
    ```

3. Replace the placeholder image tag and host/TLS secret before production use.

!!! note "ConfigMap is read-only"
    The ConfigMap subPath mount is read-only, so workspace edits to `config.json` will not persist across pod restarts. Manage configuration in the ConfigMap and re-apply, or mount `config.json` from the writable PVC if you want live workspace edits to survive restarts. Runtime state (`approvals.db`, `audit.log.jsonl`, `ui_credentials.json`) lives on the PVC.

### Backups and recovery

- Back up the PVC (`/data`) and the `odoo-erp-mcp-config` ConfigMap before upgrades. The PVC contains approvals, audit data, and stored UI credentials; the ConfigMap holds `config.json`.
- To recover, restore both and re-apply the manifests.
- Rotate API/JWT secrets and update the Kubernetes Secret after any suspected exposure; rotate Odoo credentials and the admin password as well.

## Reverse proxy and TLS

Forward `/mcp` to `http://127.0.0.1:3334` and overwrite `X-Forwarded-Proto: https`. Never pass a client-supplied header through unchanged.

```caddyfile title="Caddyfile"
mcp.example.com {
    reverse_proxy 127.0.0.1:3334
}
```

```nginx title="nginx"
location = /mcp {
    proxy_pass http://127.0.0.1:3334;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-Proto https;
}
```

- Keep both upstream ports bound to localhost.
- If the admin workspace is exposed, use a separate hostname and TLS listener.
- Keep proxy body limits aligned with `remote_mcp.max_request_bytes` (the Kubernetes Ingress uses 1 MiB).

## Release process

1. Update `Cargo.toml` version, `Cargo.lock`, and `CHANGELOG.md`.
2. Run the full quality gate including `cargo build --release --all-targets --all-features`.
3. Build the docs strictly: `uvx --with-requirements requirements-docs.txt zensical build --clean --strict`.
4. Commit the release, tag `vX.Y.Z`, and push `main --tags` so the release workflow creates the GitHub Release with binaries.
