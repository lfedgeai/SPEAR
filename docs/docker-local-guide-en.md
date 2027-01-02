# SPEAR Local Docker Compose Quick Guide

This document explains how to start a default local SPEAR stack with Docker Compose.

This path is best when you:

- are trying SPEAR for the first time
- want the fastest local startup path
- want to validate `sms`, `spearlet`, browser Console, and Web Admin first

The default topology starts:

- `rustfs`
- `sms`
- `spearlet`

If you add the HTTPS overlay, it also starts:

- `https-proxy`

## Prerequisites

Make sure the following tools are installed and working:

- `docker`
- `docker compose`

Optional sanity check:

```bash
docker version
docker compose version
```

## Start the default local stack

```bash
docker compose -f deploy/docker/compose.local.yaml up -d --build
```

This command builds and starts the default local HTTP stack.

If you want `spearlet` to use the Wasmi backend instead, set:

```bash
WASM_BACKEND=wasmi docker compose -f deploy/docker/compose.local.yaml up -d --build
```

If you also want the lighter `runtime` target for `spearlet`, add:

```bash
WASM_BACKEND=wasmi SPEARLET_BUILD_TARGET=runtime docker compose -f deploy/docker/compose.local.yaml up -d --build
```

If you prefer the `make` entry point, local code builds and the unified Docker image now share the same backend switch:

```bash
make build WASM_BACKEND=wasmi
make image-spear WASM_BACKEND=wasmi
```

Local Compose startup now also has matching `make` entry points:

```bash
make compose-up
make compose-up-wasmi
make compose-up-https-wasmi
```

In practice:

- `make compose-up` follows the current `WASM_BACKEND`, whose default is now `wasmi`
- `make compose-up-wasmi` also sets `WASM_BACKEND=wasmi` and defaults `SPEARLET_BUILD_TARGET` to the lighter `runtime`
- The `sms` and `spearlet` images inside the Compose stack now compile with the same `WASM_BACKEND`, so the shared crate never ends up with mismatched backend features during Docker builds
- If you want `wasmi` to build the fuller image with `node + llama-server`, override it explicitly, for example `make compose-up-wasmi SPEARLET_BUILD_TARGET=runtime_with_node_and_llama`

### Unified Image Storage

The [unified Dockerfile](../deploy/docker/spear/Dockerfile) contains both `sms` and `spearlet`. Both backend selections explicitly disable Cargo defaults and enable exactly the selected Wasm backend plus `rocksdb,sms-rustfs`; SMS therefore retains durable metadata and direct S3/RustFS upload support regardless of the crate's default features.

The runtime runs as `10001:10001` in `/var/lib/spear`, with writable data, local-model and log directories. Mount a dedicated persistent volume at `/var/lib/spear` for each service instance; do not share an SMS RocksDB directory between SMS processes. Existing data is not relocated or deleted.

```bash
make image-spear WASM_BACKEND=wasmi SPEAR_IMAGE_TARGET=runtime
bash scripts/cargo.sh test --locked --test docker_image_contracts
```

The contract tests execute each Dockerfile's actual shell selection for Wasmi, WasmEdge and an invalid backend. They verify exact Cargo arguments without downloading images. Passing them does not replace a Linux image build or live daemon acceptance.

### Corporate Cargo CA

When an approved enterprise gateway signs dependency-download TLS certificates, the host can trust its CA while the builder image does not. Supply the already trusted **public CA certificate**, not a private key or an unverified peer certificate, as an optional BuildKit secret:

```bash
docker build --platform linux/arm64 --target runtime \
  --build-arg WASM_BACKEND=wasmi --build-arg USE_CARGO_MIRROR=0 \
  --secret id=cargo_ca,src="$CARGO_CA_PEM" \
  -f deploy/docker/spear/Dockerfile -t spear:local .
```

The Cargo step combines the image's normal CA bundle with this secret in a temporary filesystem and sets `CARGO_HTTP_CAINFO` only for that step. Verification stays enabled; no certificate is committed, copied into an image layer, or installed into the runtime. Omitting the secret preserves normal trust behavior. This option covers Cargo downloads, not unrelated Node/CMake downloads or runtime HTTPS trust.

The builder defaults to two Cargo jobs to bound memory use on local Docker VMs; `--build-arg CARGO_BUILD_JOBS=N` can adjust concurrency for larger builders.

## Scale local workers

```bash
make compose-up SPEARLET_REPLICAS=3
make compose-up SPEARLET_REPLICAS=2
curl -fsS http://127.0.0.1:18080/api/v1/nodes
bash scripts/compose-replicas-smoke.sh 2  # After registration; requires jq
```

All `compose-up` variants accept the desired count (default `1`; `0` runs without workers). Repeat the same target with a new count. With one worker the original node name, published ports and named `spearlet-data` volume are retained. Other counts automatically load [the replica overlay](../deploy/docker/compose.replicas.yaml), which requires Docker Compose 2.24.4 or later.

In multi-worker mode each worker registers its container hostname and IP and publishes no host ports. Check individual nodes through SMS; the host-side SPEARlet health URL below is single-worker only. Worker files live in the container's writable layer and are lost when that container is removed or recreated. A recreated worker can have a new identity; an old node may still appear online until its heartbeat expires. Returning to one worker reattaches the original named volume. SMS and RustFS keep their existing data.

## Default URLs

- Console: <http://127.0.0.1:18080/console>
- SMS Health: <http://127.0.0.1:18080/health>
- Swagger UI: <http://127.0.0.1:18080/swagger-ui/>
- Web Admin: <http://127.0.0.1:18082/>
- SPEARlet Health: <http://127.0.0.1:18081/health>

## Quick verification

### SMS Storage And Permissions

SMS runs as UID/GID `10001:10001`, with `/var/lib/sms` as its working directory and the `sms-data` volume mounted there. The SMS image sets this working directory, and Compose declares it explicitly so existing images also use it.

Objects and ProjectFS now default to the same RustFS service with **separate buckets**: `sms-objects` and `sms-project-fs`. ProjectFS keys use `projects/<project_id>/content/<content_id>`. The one-shot `rustfs-init` service uses the RustFS image's curl with AWS SigV4 to create missing buckets, preserves existing buckets, and blocks SMS startup on failure or equal bucket names. ProjectFS does not create a local content directory in this configuration; metadata and execution logs remain in `sms-data`.

Rebuild SMS when upgrading to the environment-configurable ProjectFS backend:

```bash
docker compose -f deploy/docker/compose.local.yaml up -d --build sms
```

For HTTPS, include the same `-f deploy/docker/compose.https.yaml` overlay used at startup. Do not use `--no-deps` on the first start: bucket initialization must complete. No volumes need to be deleted.

ProjectFS selection uses `SMS_PROJECT_FS_STORAGE_BACKEND=s3`, `SMS_PROJECT_FS_S3_BUCKET` (required), and optional `SMS_PROJECT_FS_S3_PREFIX` (default `projects`), `SMS_PROJECT_FS_S3_REGION` (default `us-east-1`), `SMS_PROJECT_FS_S3_ENDPOINT`, `SMS_PROJECT_FS_S3_ALLOW_HTTP` (default `false`). Compose explicitly allows its internal HTTP endpoint. Credentials use `AWS_ACCESS_KEY_ID` / `AWS_SECRET_ACCESS_KEY`, populated from the same RustFS credentials by Compose, never copied from the Objects configuration in application code. Equal bucket names are rejected by deployment initialization; separate buckets using the same credentials are namespace isolation, not credential-level access isolation.

To explicitly use local storage in Compose, set `SMS_PROJECT_FS_STORAGE_BACKEND=local`; its root is `/var/lib/sms/project-fs`. Outside Compose, also set `SMS_PROJECT_FS_LOCAL_ROOT`. Bare SMS without storage configuration retains local development defaults. Explicit TOML files override environment configuration according to the existing SMS precedence; include `[project_fs.storage]` in a mounted config and use absolute container paths for the config file.

**Existing local content is not automatically migrated.** Before switching a nonempty deployment, stop writes and migrate/verify its immutable content keys while preserving KV metadata, or retain the old backend. The former Compose default lived at `/var/lib/sms/data/sms/project-fs`; select `local` and set `SMS_PROJECT_FS_LOCAL_ROOT` to that exact path to continue reading it. Never delete volumes or metadata as a migration shortcut.

The Helm chart also defaults to managed RustFS with persistence, distinct buckets, ProjectFS prefix `projects`, and a ProjectFS bucket init container. Configure `sms.config.projectFs` to override this. For an external S3 service, set its endpoint and supply AWS credentials through `sms.extraEnv` (prefer Secret references); provision its bucket separately. For an all-local Helm deployment, set `rustfs.enabled=false`, `sms.config.objectStorage.backend=local_fs`, and `sms.config.projectFs.backend=local`. Namespace changes require the same migration precautions.

### Endpoint Checks

You can run:

```bash
curl -fsS http://127.0.0.1:18080/health
curl -I -fsS http://127.0.0.1:18080/console
curl -I -fsS http://127.0.0.1:18082/
curl -fsS http://127.0.0.1:18081/health
```

If the main path is healthy, you will usually see:

- `sms /health` returns `healthy`
- `spearlet /health` returns `healthy`
- Console and Web Admin return `200 OK`

## Inspect services

```bash
docker compose -f deploy/docker/compose.local.yaml ps
```

To inspect logs:

```bash
docker compose -f deploy/docker/compose.local.yaml logs -f
```

## Stop and clean up

Stop:

```bash
docker compose -f deploy/docker/compose.local.yaml down
# or
make compose-down
```

Remove local data:

```bash
docker compose -f deploy/docker/compose.local.yaml down -v
# or
make compose-down-v
```

## Local HTTPS access

If you want browser-facing pages over HTTPS, add the local HTTPS overlay:

```bash
docker compose \
  -f deploy/docker/compose.local.yaml \
  -f deploy/docker/compose.https.yaml \
  up -d --build
```

The Wasmi-backed HTTPS variant is:

```bash
WASM_BACKEND=wasmi docker compose \
  -f deploy/docker/compose.local.yaml \
  -f deploy/docker/compose.https.yaml \
  up -d --build
```

Default HTTPS URLs:

- Web Admin: <https://127.0.0.1:18443/admin>
- Console: <https://127.0.0.1:18444/console>

For full HTTPS details, see:

- [deploy/docker/README-https.md](../deploy/docker/README-https.md)

## When to use Docker vs Kind

- `Docker Compose`
  - Best for first-time setup and the fastest local validation loop
- `kind + Helm`
  - Best for validating the Kubernetes deployment path

If you want to validate Helm on local Kubernetes, see:

- [Local Kind + Helm Quick Guide](./kind-local-helm-guide-en.md)
