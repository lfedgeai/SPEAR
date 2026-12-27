# SPEAR Release Validation Phase 6

> Historical phase document. This phase has been completed. The document is retained for rollout context, boundaries, and acceptance evidence only, not as the current implementation or release-operations entry point.

This document describes Phase 6 of the SPEAR release workflow: add post-release validation so a tagged release is not considered complete until the published artifacts can be downloaded, verified, and rendered again.

## Goal

Phase 6 closes the gap between "the publish job succeeded" and "the released artifacts are consumable".

After this phase, every formal release also runs a smoke validation job that:

- downloads the release assets back from the GitHub Release page
- verifies `SHA256SUMS` for the published binaries and chart package
- validates that the published container image tags exist in GHCR
- validates that the Helm OCI chart can be pulled and rendered again

## Workflow Scope

- GitHub Actions workflow: `.github/workflows/release.yaml`
- Validation job: `release-smoke`
- Trigger mode: push a `vX.Y.Z` tag

The smoke validation runs after the publish job has already:

- created the GitHub Release
- uploaded the binary assets
- pushed the container images
- pushed the Helm OCI chart

## What Gets Verified

### 1. GitHub Release assets

The smoke job downloads these assets from the released tag:

- `sms-linux-amd64-gnu`
- `sms-linux-arm64-gnu`
- `spearlet-linux-amd64-gnu`
- `spearlet-linux-arm64-gnu`
- `spear-<version>.tgz`
- `SHA256SUMS`

It then runs:

```bash
sha256sum -c SHA256SUMS
```

This verifies that the uploaded release files are present and unchanged.

### 2. GHCR image availability

The smoke job inspects:

- `ghcr.io/<owner>/spear-sms:vX.Y.Z`
- `ghcr.io/<owner>/spear-spearlet:vX.Y.Z`

It checks that both image tags expose a multi-arch manifest including:

- `linux/amd64`
- `linux/arm64`

### 3. Helm OCI chart availability

The smoke job pulls:

```bash
helm pull oci://ghcr.io/<owner>/charts/spear --version X.Y.Z
```

It then renders the downloaded chart package again with:

```bash
helm template spear ./spear-<version>.tgz
```

This verifies that the pushed OCI chart is available and still resolves to the expected released image tags.

## Public Visibility Note

Phase 6 validates that the published artifacts are readable with the workflow token and that the release registry objects exist.

If you also want anonymous external users to run the same pull commands without logging in, the corresponding GHCR packages must be configured as `Public` in GitHub package settings.

That visibility is an organization/package setting, not something the workflow can change by itself.

## Manual Verification

After a successful release, maintainers can still run these manual checks:

```bash
helm pull oci://ghcr.io/lfedgeai/charts/spear --version 0.2.3
docker buildx imagetools inspect ghcr.io/lfedgeai/spear-sms:v0.2.3
docker buildx imagetools inspect ghcr.io/lfedgeai/spear-spearlet:v0.2.3
```

If the packages are public, anonymous users should also be able to run:

```bash
docker pull ghcr.io/lfedgeai/spear-sms:v0.2.3
docker pull ghcr.io/lfedgeai/spear-spearlet:v0.2.3
helm pull oci://ghcr.io/lfedgeai/charts/spear --version 0.2.3
```

## Failure Interpretation

- asset download failure usually means the GitHub Release was not created correctly
- checksum failure means the uploaded asset set is incomplete or corrupted
- image manifest failure means the GHCR publish step did not finish correctly
- Helm OCI pull or render failure means the chart push succeeded incompletely or the released defaults no longer render cleanly

## Relation to Other Phases

- Phase 5 makes the formal installation path directly consumable
- Phase 6 proves that the published release can be consumed again
- Phase 7 expands those released artifacts to multiple Linux architectures

Remaining later enhancements include:

- image/chart signing
- SBOM / provenance
- broader runtime smoke environments such as full `kind` install validation
