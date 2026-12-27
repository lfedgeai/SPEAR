# SPEAR Multi-Arch Release Phase 7

> Historical phase document. This phase has been completed. The document is retained for rollout context, boundaries, and acceptance evidence only, not as the current implementation or release-operations entry point.

This document describes Phase 7 of the SPEAR release workflow: expand formal release artifacts from a single Linux architecture to a broader Linux multi-arch distribution baseline.

## Goal

Phase 7 makes the formal release outputs usable on both the mainstream Linux x86_64 and ARM64 environments without changing the chart installation path.

After this phase, a tagged release publishes:

- multi-arch GHCR images for `sms`
- multi-arch GHCR images for `spearlet`
- Linux GNU release binaries for both `amd64` and `arm64`

## What Changes in the Workflow

GitHub Actions workflow: `.github/workflows/release.yaml`

Phase 7 adds two release expansions:

### 1. Multi-arch container images

The release workflow now publishes these image tags as manifest lists with:

- `linux/amd64`
- `linux/arm64`

Published tags:

- `ghcr.io/<owner>/spear-sms:vX.Y.Z`
- `ghcr.io/<owner>/spear-sms:latest`
- `ghcr.io/<owner>/spear-spearlet:vX.Y.Z`
- `ghcr.io/<owner>/spear-spearlet:latest`

### 2. Multi-arch Linux release binaries

The release workflow now builds and uploads:

- `sms-linux-amd64-gnu`
- `sms-linux-arm64-gnu`
- `spearlet-linux-amd64-gnu`
- `spearlet-linux-arm64-gnu`

These binaries are produced from:

- `x86_64-unknown-linux-gnu`
- `aarch64-unknown-linux-gnu`

The cross-target configuration lives in `Cross.toml`.

## Why GNU Binaries First

Phase 7 intentionally starts with GNU Linux binaries instead of moving directly to musl/static binaries.

That choice keeps the first multi-arch expansion closer to the existing runtime assumptions around:

- `rocksdb`
- `WasmEdge`
- other native dependencies in the build chain

This keeps the release extension smaller and safer.

## What Does Not Change

Phase 7 does not change:

- the formal Helm chart installation path
- the default release image names in `values.yaml`
- the local development overrides in `values-dev.yaml`
- the release version alignment rules

The chart still installs by tag and image name exactly as before; Phase 7 only expands what the image tag and binary asset set contain.

## Consumption Examples

### Pull multi-arch images

```bash
docker pull ghcr.io/lfedgeai/spear-sms:v0.2.3
docker pull ghcr.io/lfedgeai/spear-spearlet:v0.2.3
```

The correct architecture image is selected automatically by the container runtime when the package visibility permits pulling.

### Download Linux binaries

Pick the release asset that matches the target host:

- `sms-linux-amd64-gnu` for Linux x86_64
- `sms-linux-arm64-gnu` for Linux ARM64
- `spearlet-linux-amd64-gnu` for Linux x86_64
- `spearlet-linux-arm64-gnu` for Linux ARM64

After download:

```bash
chmod +x sms-linux-amd64-gnu spearlet-linux-amd64-gnu
```

### Install via Helm OCI

Phase 7 does not change the chart pull or install command:

```bash
helm pull oci://ghcr.io/lfedgeai/charts/spear --version 0.2.3
helm upgrade --install spear ./spear-0.2.3.tgz -n spear --create-namespace
```

## Current Boundary

Phase 7 intentionally stops at this multi-arch baseline:

- Linux only
- GNU release binaries only
- container image architectures: `amd64` and `arm64`

This phase does not yet include:

- macOS binaries
- Windows binaries
- musl/static release binaries
- signed artifacts
- SBOM / provenance

## Relation to Other Phases

- Phase 6 validates that the release can be consumed again
- Phase 7 broadens which Linux environments can consume the same release
- later phases can continue with signing, SBOMs, provenance, and broader runtime validation
