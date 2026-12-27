# SPEAR Next

SPEAR Next is the Rust/async implementation of SPEAR’s core platform.
It provides a control plane, node runtime, browser console, and admin UI for running and operating task/execution workloads.

Chinese README: [README.zh.md](./README.zh.md)

## What SPEAR Is

SPEAR is designed for scenarios where you need to:

- register and manage tasks centrally
- run workloads on node-side runtimes
- expose browser-facing endpoints and live sessions
- operate files, executions, and AI backends from a web UI

In this repository, the two core runtime services are:

- **SMS**: control plane, metadata service, HTTP/gRPC gateway, Console host, Web Admin host
- **SPEARlet**: node agent and execution runtime that connects to SMS and runs workloads

## Why SPEAR

- Keeps the control plane, node runtime, Console, and Web Admin in one system for easier local validation and unified operations
- Exposes browser entrypoints, HTTP/gRPC APIs, and node-side execution flows in the same platform for task and execution workloads
- Supports a fast local path with Docker Compose and a local Kubernetes validation path with `kind + Helm`
- Ships with substantial architecture, API, implementation, and troubleshooting documentation for future extension and maintenance

## 30-Second Quickstart

For most first-time users, Docker Compose is the recommended starting path:

```bash
docker compose -f deploy/docker/compose.local.yaml up -d --build
```

Then verify the main path:

```bash
curl -fsS http://127.0.0.1:18080/health
curl -I -fsS http://127.0.0.1:18080/console
curl -I -fsS http://127.0.0.1:18082/
```

If the stack is healthy, open:

- Console: `http://127.0.0.1:18080/console`
- Web Admin: `http://127.0.0.1:18082/`

For the full walkthrough, see: [docs/docker-local-guide-en.md](./docs/docker-local-guide-en.md)

## Architecture

![SPEAR architecture](docs/diagrams/spear-architecture.png)

Typical request path:

1. A user connects through Console, API, or endpoint gateway.
2. SMS resolves metadata, tasks, routing, and session state.
3. SPEARlet executes the workload on a node.
4. Results, streams, logs, and status flow back through SMS.

## First-Time Setup

### Prerequisites

- Docker
- Docker Compose v2 via `docker compose`

### Local Deployment Paths

- `Docker Compose`
  - Best for first-time setup and the fastest local validation loop
  - Detailed guide: [docs/docker-local-guide-en.md](./docs/docker-local-guide-en.md)
- `kind + Helm`
  - Best for validating the Helm deployment path on local Kubernetes
  - Detailed guide: [docs/kind-local-helm-guide-en.md](./docs/kind-local-helm-guide-en.md)

### Formal Release Paths

- `Docker images on GHCR`
  - Best for pulling released `sms` and `spearlet` container images directly
  - Multi-arch release details: [docs/release-multiarch-phase7-en.md](./docs/release-multiarch-phase7-en.md)
- `Helm chart on GHCR OCI`
  - Best for installing a released chart with formal default values
  - Detailed guide: [docs/release-installation-phase5-en.md](./docs/release-installation-phase5-en.md)
  - Release validation guide: [docs/release-validation-phase6-en.md](./docs/release-validation-phase6-en.md)

Current recommended boundary:

- `Docker Compose` is the default path for local development and validation
- `kind + Helm` is for validating the local Kubernetes deployment path
- Production deployment boundaries are still evolving; the repository currently prioritizes local development and local Kubernetes validation

## WASM Runtime Backend

The repository now supports two compile-time Wasm runtime backends:

- `wasmi` is now the default backend for local builds, images, and Compose flows
- `wasmedge` is still supported and can be selected explicitly for local builds, tests, and Docker image creation

Common entrypoints:

```bash
make build-wasmi
make test
make test WASM_BACKEND=wasmi FEATURES=rocksdb
make image-spear WASM_BACKEND=wasmi
make compose-up-wasmi
WASM_BACKEND=wasmi docker compose -f deploy/docker/compose.local.yaml up -d --build
WASM_BACKEND=wasmi SPEARLET_BUILD_TARGET=runtime docker compose -f deploy/docker/compose.local.yaml up -d --build
```

Notes:

- `make test` now reuses both `test-wasmedge` and `test-wasmi` by default for Rust tests, then runs one shared frontend test pass
- When `FEATURES=...` is explicitly provided, `make test` follows the selected `WASM_BACKEND` instead of forcing both backends
- The lighter `SPEARLET_BUILD_TARGET=runtime` form is usually the right companion when building local `wasmi` Compose images
- Detailed runtime usage notes: [docs/wasm-runtime-usage-en.md](./docs/wasm-runtime-usage-en.md)

## Run With Docker Compose

### HTTP Deployment

Shortest command:

```bash
docker compose -f deploy/docker/compose.local.yaml up -d --build
```

Default URLs:

- Console: `http://127.0.0.1:18080/console`
- SMS API / health: `http://127.0.0.1:18080/health`
- SMS Swagger: `http://127.0.0.1:18080/swagger-ui/`
- Web Admin: `http://127.0.0.1:18082/`
- SPEARlet health: `http://127.0.0.1:18081/health`

Stop the stack:

```bash
docker compose -f deploy/docker/compose.local.yaml down
```

Remove local data:

```bash
docker compose -f deploy/docker/compose.local.yaml down -v
```

Full local Docker guide:

- [docs/docker-local-guide-en.md](./docs/docker-local-guide-en.md)

### HTTPS Deployment

SPEAR supports a local HTTPS overlay for browser-facing pages.
The current Compose setup keeps internal service traffic on HTTP and terminates TLS at Caddy, which is the recommended local deployment pattern in this repository.

Start HTTP + HTTPS together:

```bash
docker compose \
  -f deploy/docker/compose.local.yaml \
  -f deploy/docker/compose.https.yaml \
  up -d --build
```

Default HTTPS URLs:

- Web Admin: `https://127.0.0.1:18443/admin`
- Console: `https://127.0.0.1:18444/console`

Detailed HTTPS notes:

- [deploy/docker/README-https.md](./deploy/docker/README-https.md)

### What The Compose Stack Starts

- `sms`: control plane and browser-facing gateway
- `spearlet`: node runtime connected to SMS
- `https-proxy`: optional Caddy-based TLS entrypoint when `compose.https.yaml` is included

## How To Confirm It Works

Minimal validation loop:

```bash
curl -fsS http://127.0.0.1:18080/health
curl -fsS http://127.0.0.1:18081/health
```

If both return `healthy`, and the following pages open, the local stack is usually in good shape:

- Console: `http://127.0.0.1:18080/console`
- Web Admin: `http://127.0.0.1:18082/`

## Where To Start In The UI

After the stack is up:

- Open **Console** to verify browser access and endpoint sessions
- Open **Web Admin** to inspect nodes, tasks, files, executions, and AI backends

If you are using SPEAR for the first time, the usual flow is:

1. Start the Compose stack
2. Open Web Admin
3. Upload files or register tasks
4. Open Console and connect to an endpoint or execution

## Repository Map

These paths matter most for first-time exploration:

- `src/apps/sms`: SMS binary entrypoint
- `src/apps/spearlet`: SPEARlet binary entrypoint
- `web-admin/`: admin frontend source
- `web-console/`: console frontend source
- `deploy/docker/`: local Docker Compose deployment files
- `docs/`: architecture, usage, and design documentation
- `examples/*.rs`: native Rust examples run with `cargo run --example <name>`
- `examples/guests/`: guest programs run by Spearlet; build with `make guest-examples` or upload a `.wasm` from `prebuilt/`

## Docs And Entry Points

- Current module owners, extension points and architecture tests: [module owners](./docs/module-owners-en.md)
- Docs index: [docs/INDEX.md](./docs/INDEX.md)
- Local Docker quick guide: [docs/docker-local-guide-en.md](./docs/docker-local-guide-en.md)
- Local Kind + Helm quick guide: [docs/kind-local-helm-guide-en.md](./docs/kind-local-helm-guide-en.md)
- Formal release installation: [docs/release-installation-phase5-en.md](./docs/release-installation-phase5-en.md)
- Web Admin overview: [docs/web-admin-overview-en.md](./docs/web-admin-overview-en.md)
- Web Admin guide: [docs/web-admin-ui-guide-en.md](./docs/web-admin-ui-guide-en.md)
- Console overview: [docs/spear-console-overview-en.md](./docs/spear-console-overview-en.md)
- Samples guide: [docs/samples-build-guide-en.md](./docs/samples-build-guide-en.md)
- HTTPS deployment: [deploy/docker/README-https.md](./deploy/docker/README-https.md)

## Development And Contribution

If you plan to extend the codebase or contribute changes, start with:

- Docs index: [docs/INDEX.md](./docs/INDEX.md)
- Deployment and validation scripts: [scripts/README.en.md](./scripts/README.en.md)
- Samples and examples: [examples/guests/README-en.md](./examples/guests/README-en.md)

In this repository, the usual local validation order is:

1. Docker Compose
2. `kind + Helm`
3. Module-level tests and documentation updates

## License

Apache-2.0. See [LICENSE](./LICENSE).
