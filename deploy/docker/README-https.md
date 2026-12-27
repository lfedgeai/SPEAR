# Docker Compose HTTPS Overlay

This setup follows the "base compose + HTTPS overlay" pattern:

- `compose.local.yaml`: core services only
- `compose.https.yaml`: external TLS termination with Caddy

The base local compose stack now includes a dedicated `rustfs` service, and SMS is configured to use `RustFsBlobStore` through `object_storage.rustfs.*`.

## Exposed HTTPS endpoints

- `https://<host-or-ip>:18443/admin` -> SMS Web Admin
- `https://<host-or-ip>:18444/console` -> SMS Console

`<host-or-ip>` can be an IP address when no domain is available yet.

## Notes

- Application containers still serve plain HTTP internally.
- Caddy terminates TLS externally with `tls internal`.
- The local SMS setup now stores objects in RustFS instead of the old local filesystem compatibility backend.
- This overlay only exposes HTTPS for:
  - SMS Web Admin
  - SMS Console
- Existing direct HTTP ports remain available for debugging unless you remove them from the base compose file:
  - `18080` -> SMS HTTP
  - `18082` -> SMS Web Admin
  - `18081` -> Spearlet HTTP
  - `19000` -> RustFS S3-compatible API
  - `19001` -> RustFS Console

## RustFS defaults

The local compose setup provisions a standalone RustFS container:

- image: `rustfs/rustfs:latest`
- API endpoint: `http://127.0.0.1:19000`
- Console endpoint: `http://127.0.0.1:19001`
- default access key: `rustfsadmin`
- default secret key: `rustfsadmin`
- default bucket: `sms-objects`
- default object root: `local`
- default local credential master key: `local-dev-master-key`
- local compose builds `sms` and `spearlet` with the Cargo `dev` profile by default to keep RustFS-enabled startup practical on developer machines
- local compose builds `spearlet` with `WASM_BACKEND=wasmi` by default; export `WASM_BACKEND=wasmedge` before startup if you want the WasmEdge image instead

SMS connects to RustFS through these environment variables:

- `SMS_OBJECT_STORAGE_BACKEND=rustfs`
- `SMS_OBJECT_STORAGE_RUSTFS_ENDPOINT=http://rustfs:9000`
- `SMS_OBJECT_STORAGE_RUSTFS_BUCKET`
- `SMS_OBJECT_STORAGE_RUSTFS_ROOT`
- `SMS_OBJECT_STORAGE_RUSTFS_REGION`
- `SMS_OBJECT_STORAGE_RUSTFS_ACCESS_KEY`
- `SMS_OBJECT_STORAGE_RUSTFS_SECRET_KEY`
- `SMS_OBJECT_STORAGE_RUSTFS_PATH_STYLE=true`

Optional overrides:

- `RUSTFS_API_PORT`
- `RUSTFS_CONSOLE_PORT`
- `RUSTFS_ACCESS_KEY`
- `RUSTFS_SECRET_KEY`
- `SMS_OBJECT_STORAGE_RUSTFS_BUCKET`
- `SMS_OBJECT_STORAGE_RUSTFS_ROOT`
- `SMS_OBJECT_STORAGE_RUSTFS_REGION`

## Start without HTTPS

```bash
docker compose -f deploy/docker/compose.local.yaml up -d --build
```

To build the Wasmi variant of `spearlet` instead:

```bash
WASM_BACKEND=wasmi docker compose -f deploy/docker/compose.local.yaml up -d --build
```

If you also want the lighter Wasmi runtime target, add:

```bash
WASM_BACKEND=wasmi SPEARLET_BUILD_TARGET=runtime docker compose -f deploy/docker/compose.local.yaml up -d --build
```

After startup, you can verify that SMS is really using RustFS:

```bash
curl http://127.0.0.1:18082/admin/api/object-storage/status
```

Or run the repo-level smoke script:

```bash
make compose-rustfs-smoke
```

To also validate credential management with `SMS_CREDENTIAL_MASTER_KEY`, run:

```bash
make e2e-compose
```

## Start with HTTPS overlay

```bash
docker compose \
  -f deploy/docker/compose.local.yaml \
  -f deploy/docker/compose.https.yaml \
  up -d --build
```

To start the Wasmi variant with the HTTPS overlay:

```bash
WASM_BACKEND=wasmi docker compose \
  -f deploy/docker/compose.local.yaml \
  -f deploy/docker/compose.https.yaml \
  up -d --build
```

## Host / IP certificate subject

By default, Caddy issues a local certificate for `127.0.0.1`.

If you want to access from another IP, set `SPEAR_HTTPS_HOST` to the host IP before startup:

```bash
export SPEAR_HTTPS_HOST=192.168.1.10
docker compose \
  -f deploy/docker/compose.local.yaml \
  -f deploy/docker/compose.https.yaml \
  up -d --build
```

Then access:

- `https://192.168.1.10:18443/admin`
- `https://192.168.1.10:18444/console`

## Optional port overrides

- `SMS_WEB_ADMIN_HTTPS_PORT`
- `SMS_CONSOLE_HTTPS_PORT`

If these environment variables are set, the actual host ports may differ from the defaults above. Check the live mapping with:

```bash
docker compose \
  -f deploy/docker/compose.local.yaml \
  -f deploy/docker/compose.https.yaml \
  ps https-proxy
```

## Troubleshooting

### Console HTTPS needs API passthrough

The console page is served from `/console`, but the frontend also calls same-origin APIs such as `/api/v1/tasks`.

That means the HTTPS console proxy must forward both:

- `/console*`
- `/api/*`

In the current setup, the `18444` HTTPS entry proxies all non-root requests to `sms:8080`, while `/` is redirected to `/console`.

### Reloading Caddy changes

After updating `deploy/docker/caddy/Caddyfile`, force-recreate the HTTPS proxy to ensure the new config is loaded:

```bash
docker compose \
  -f deploy/docker/compose.local.yaml \
  -f deploy/docker/compose.https.yaml \
  up -d --force-recreate https-proxy
```
