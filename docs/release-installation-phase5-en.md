# SPEAR Formal Installation Phase 5

> Historical phase document. This phase has been completed. The document is retained for rollout context, boundaries, and acceptance evidence only, not as the current implementation or release-operations entry point.

This document describes Phase 5 of the SPEAR release workflow: on top of GitHub Releases, GHCR images, and Helm OCI charts, close the formal installation experience into a default path that can be used directly.

## Goal

Phase 5 does not add new distribution channels. Its purpose is to make the formal release installation path clear and directly usable.

In the current repository state:

- `values.yaml` points to formal release images by default
- `values-dev.yaml` explicitly overrides back to local development images
- formal Helm installation no longer requires extra `--set image.repository/tag`
- local development and `kind` validation flows remain unchanged

## Current Defaults

The current Helm default image values are:

- `sms.image.repository = ghcr.io/lfedgeai/spear-sms`
- `sms.image.tag = v0.2.3`
- `spearlet.image.repository = ghcr.io/lfedgeai/spear-spearlet`
- `spearlet.image.tag = v0.2.3`

This means the formal chart defaults are already aligned with the formal distribution artifacts from Phase 3/4.

## How the Local Development Path Stays Intact

`values-dev.yaml` currently overrides:

- `sms.image.repository = spear-sms`
- `sms.image.tag = latest`
- `spearlet.image.repository = spear-spearlet`
- `spearlet.image.tag = latest`

So:

- formal installation uses GHCR release images by default
- local development and `kind` validation continue using the images you build or load locally

These two paths are now decoupled and no longer interfere with each other.

## Formal Installation Paths

### 1. Pull Docker images directly

```bash
docker pull ghcr.io/lfedgeai/spear-sms:v0.2.3
docker pull ghcr.io/lfedgeai/spear-spearlet:v0.2.3
```

If you want to follow the latest stable release instead:

```bash
docker pull ghcr.io/lfedgeai/spear-sms:latest
docker pull ghcr.io/lfedgeai/spear-spearlet:latest
```

### 2. Install the Helm OCI chart directly

```bash
helm install spear oci://ghcr.io/lfedgeai/charts/spear \
  --version 0.2.3 \
  -n spear \
  --create-namespace
```

If you only want to inspect it first:

```bash
helm pull oci://ghcr.io/lfedgeai/charts/spear --version 0.2.3
helm show values oci://ghcr.io/lfedgeai/charts/spear --version 0.2.3
```

### 3. Install the dev path

If your goal is not formal installation but local development or local `kind` validation, continue using the dev overlay from the source repository:

```bash
helm upgrade --install spear deploy/helm/spear \
  -n spear \
  --create-namespace \
  -f deploy/helm/spear/values-dev.yaml
```

That path continues to use local development images instead of GHCR release images.

## Version Rules

The current version rules stay consistent:

- Git tag: `vX.Y.Z`
- Docker image tag: `vX.Y.Z`
- Helm chart version: `X.Y.Z`
- default image tag in `values.yaml`: `vX.Y.Z`

For example:

- Git tag: `v0.2.3`
- Docker image: `ghcr.io/lfedgeai/spear-sms:v0.2.3`
- OCI chart: `oci://ghcr.io/lfedgeai/charts/spear --version 0.2.3`

## Release Workflow Guards

The current release workflow additionally verifies:

- the version in `Cargo.toml`
- `Chart.yaml version`
- `Chart.yaml appVersion`
- the default image repositories in `values.yaml`
- the default image tags in `values.yaml`

All of them must match the current release Git tag.

This prevents a class of release errors such as:

- the Release page uses one version
- the OCI chart uses another version
- the Helm defaults point to a third image tag

## Current State

After Phase 5, the repository installation paths are now split into two clear tracks:

### Formal installation

- GHCR images
- Helm OCI chart
- `values.yaml` defaults work directly

### Local development

- Docker Compose
- `kind + Helm`
- `values-dev.yaml` explicitly restores local development images

## Next Step

From this point, the next worthwhile work is enhancement rather than changing the default installation logic again.

The next two enhancements are now covered by later release documents:

- Phase 6: [release-validation-phase6-en.md](./release-validation-phase6-en.md)
- Phase 7: [release-multiarch-phase7-en.md](./release-multiarch-phase7-en.md)

Remaining later enhancements still include:

- image/chart signing
- SBOM / provenance
