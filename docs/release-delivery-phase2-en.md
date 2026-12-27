# SPEAR Release Delivery Phase 2

> Historical phase document. This phase has been completed. The document is retained for rollout context, boundaries, and acceptance evidence only, not as the current implementation or release-operations entry point.

This document describes Phase 2 of the SPEAR release workflow: continue from the existing `v0.2.2` release line and use the upcoming `v0.2.3` release as the current example while building the minimum GitHub Release delivery loop.

## Goal

Phase 2 only solves one problem: what a formal release can produce reliably. It intentionally does not introduce Docker registry publishing or Helm OCI distribution yet.

After this phase, pushing a version tag automatically:

- verifies that the tag matches the internal repository versions
- builds `sms` and `spearlet` release binaries
- runs `lint` on the Helm chart
- packages the `spear` Helm chart
- generates `SHA256SUMS` for the release assets
- creates a GitHub Release and uploads those assets

## Trigger

- GitHub Actions workflow: `.github/workflows/release.yaml`
- Trigger mode: push a `vX.Y.Z` tag

For example:

```bash
git tag v0.2.3
git push origin v0.2.3
```

## Workflow Separation

SPEAR now keeps the normal CI workflow and the formal release workflow separate on purpose:

- `.github/workflows/core-build.yaml`
  - runs on pull requests
  - runs on pushes to `main`
  - supports manual `workflow_dispatch`
- `.github/workflows/release.yaml`
  - runs only when a `vX.Y.Z` tag is pushed

This separation keeps the release tag from triggering the generic build-and-test workflow again, which reduces duplicate runs during formal release delivery.

## Version Alignment Rules

Before building the release, the workflow checks that the following version fields match the tag:

- `version` in `Cargo.toml`
- `version` in `deploy/helm/spear/Chart.yaml`
- `appVersion` in `deploy/helm/spear/Chart.yaml`

If the tag is `v0.2.3`, all of those fields must be `0.2.3`.

This avoids a common class of release mistakes:

- the GitHub Release shows one version
- the Helm chart carries a different version
- the binaries are built from a third version line

## Release Assets

The current Phase 2 GitHub Release uploads these files:

- `sms-linux-amd64`
- `spearlet-linux-amd64`
- `spear-<version>.tgz`
- `SHA256SUMS`

Where:

- `sms-linux-amd64`
  - Linux AMD64 release binary for `sms`
- `spearlet-linux-amd64`
  - Linux AMD64 release binary for `spearlet`
- `spear-<version>.tgz`
  - the chart package produced by `helm package deploy/helm/spear`, such as `spear-0.2.3.tgz`
- `SHA256SUMS`
  - SHA256 checksums for the assets in the release

## Current Scope

Phase 2 intentionally covers only the minimum release loop. It does not yet include:

- pushing Docker images to GHCR
- pushing the Helm chart to an OCI registry
- multi-arch binaries or multi-arch images
- signing, SBOMs, or provenance
- automatic generation of a complex changelog

Those concerns are deferred to later phases.

## How to Use It

### 1. Download binaries

Users can download these files directly from the GitHub Release page:

- `sms-linux-amd64`
- `spearlet-linux-amd64`

After download, they can be placed on a Linux host and marked executable:

```bash
chmod +x sms-linux-amd64 spearlet-linux-amd64
```

### 2. Download the Helm chart

Users can download:

- `spear-<version>.tgz`

Then install it directly:

```bash
helm upgrade --install spear ./spear-0.2.3.tgz \
  -n spear \
  --create-namespace \
  -f deploy/helm/spear/values-dev.yaml
```

If the command is run from a different directory, use the local file path to the downloaded chart package.

### 3. Verify assets

Use `SHA256SUMS` for integrity verification:

```bash
sha256sum -c SHA256SUMS
```

## Local Validation

Before pushing a release tag, it is recommended to run at least:

```bash
make build-release
helm lint deploy/helm/spear
helm package deploy/helm/spear --destination /tmp/spear-release
```

To validate version alignment in advance, confirm that:

- the version in `Cargo.toml`
- `Chart.yaml version`
- `Chart.yaml appVersion`

already match the next planned release tag.

## Relation to Later Phases

After Phase 2, the release system reaches a state that is downloadable and installable, but still does not publish formal registry artifacts.

Recommended next steps:

- Phase 3: publish `spear-sms` / `spear-spearlet` Docker images to GHCR
- Phase 4: publish the Helm chart to an OCI registry
