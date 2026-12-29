# SPEAR 0.3.0 installation and upgrade

## Fresh installation

Once `v0.3.0` is published, install in a new namespace with a default StorageClass that can provision PVCs. Review storage sizes, credentials and network exposure before using the chart outside a test environment.

```bash
helm install spear oci://ghcr.io/lfedgeai/charts/spear --version 0.3.0 \
  --namespace spear --create-namespace --wait --timeout 10m
kubectl -n spear get pods,pvc
```

The SMS and Spearlet images are tagged `v0.3.0` for Linux amd64 and arm64. The GitHub Release also ships GNU Linux binaries for both architectures and a `SHA256SUMS` manifest. The binaries use the Cargo default Wasmi backend; the release images use the Dockerfiles' WasmEdge backend.

To reproduce the ARM64 binary build, build the web assets first (`make web-admin-build web-console-build`), then run `DOCKER_DEFAULT_PLATFORM=linux/amd64 cross build --release --locked --target aarch64-unknown-linux-gnu --bin sms --bin spearlet`. The pinned [cross image](../Cross.toml) installs host libclang 18 for bindgen; release users do not need to install clang.

## Image build verification

The updated [release workflow](../.github/workflows/release.yaml) builds SMS and Spearlet in parallel on native amd64 and arm64 runners. Release preparation PRs build and invoke each image without publishing. A release tag writes per-image, per-architecture registry caches and publishes images by digest; only after the binary and image builds succeed and versions are checked does it assemble the version and `latest` tags. Retrying an older tag uses that tag's workflow, not the updated one.

## Upgrading from 0.2.3

The Helm defaults change from sled to RocksDB for SMS metadata and from local files to persistent RustFS for Objects. ProjectFS uses a separate S3 bucket (`sms-project-fs`, distinct from `sms-objects`). Changing Helm values does not convert databases or move existing content.

1. Export the current Helm values and manifest, identify the actual backends, volumes, buckets and prefixes, and stop writes. Back up metadata, objects, project files and the credentials needed to read them. Test restoring a copy before changing the running installation.
2. Rehearse in an isolated namespace using copies, never by mounting the live volumes. Do not point RocksDB at a sled database. If you cannot demonstrate a supported metadata migration and verify existing records, **keep the existing installation on 0.2.3**; use a separate fresh installation to evaluate 0.3.0.
3. If changing object storage, copy and verify content under its original keys and preserve the corresponding metadata. For ProjectFS storage options see the [storage guide](./docker-local-guide-en.md). Check an existing project's files, an existing object and a new write/read after restart; healthy pods alone do not validate migration.
4. Cut over only after validating the restored copy. Keep the old installation and backups until acceptance. A Helm rollback alone does not roll back storage changes; do not delete PVCs as an upgrade step.
