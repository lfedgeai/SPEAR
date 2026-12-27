# SPEAR Release Distribution Phase 3 and Phase 4

> Historical phase document. These phases have been completed. The document is retained for rollout context, boundaries, and acceptance evidence only, not as the current implementation or release-operations entry point.

This document describes Phase 3 and Phase 4 of the SPEAR release workflow:

- Phase 3: publish `sms` and `spearlet` Docker images to GHCR
- Phase 4: publish the `spear` Helm chart to an OCI registry

These phases establish the formal distribution channels; in the current repository state, the later Phase 5 has already used them to close the default installation experience further.

## Goal

On top of the Phase 2 GitHub Release assets, these phases add two standard distribution paths:

- container users can directly pull `spear-sms` / `spear-spearlet` from GHCR
- Helm users can directly pull the `spear` chart from an OCI registry

## Current Implementation

Current workflow: `.github/workflows/release.yaml`

When a `vX.Y.Z` tag is pushed, in addition to the existing Phase 2 binary and chart asset upload, the workflow now also:

- builds and pushes the `sms` image to GHCR
- builds and pushes the `spearlet` image to GHCR
- logs in to the GHCR Helm OCI registry
- pushes `spear-<version>.tgz` to `oci://ghcr.io/<owner>/charts`

Here `<owner>` is the lowercased GitHub repository owner.

## Docker Image Artifacts

Each formal release publishes:

- `ghcr.io/<owner>/spear-sms:vX.Y.Z`
- `ghcr.io/<owner>/spear-sms:latest`
- `ghcr.io/<owner>/spear-spearlet:vX.Y.Z`
- `ghcr.io/<owner>/spear-spearlet:latest`

The current phase uses a single architecture:

- `linux/amd64`

Multi-arch support is a later enhancement and is not completed in this phase.

## Helm OCI Chart Artifact

Each formal release publishes:

- `oci://ghcr.io/<owner>/charts/spear --version X.Y.Z`

The versioning rule here is:

- Git tags use: `vX.Y.Z`
- Helm chart versions use: `X.Y.Z`

For example:

- Git tag: `v0.2.3`
- OCI chart: `oci://ghcr.io/<owner>/charts/spear --version 0.2.3`

## How to Use It

### 1. Pull Docker images

```bash
docker pull ghcr.io/<owner>/spear-sms:v0.2.3
docker pull ghcr.io/<owner>/spear-spearlet:v0.2.3
```

If you want to follow the latest stable release, you can also use:

```bash
docker pull ghcr.io/<owner>/spear-sms:latest
docker pull ghcr.io/<owner>/spear-spearlet:latest
```

### 2. Pull the Helm chart

```bash
helm pull oci://ghcr.io/<owner>/charts/spear --version 0.2.3
```

You can also install it directly:

```bash
helm install spear oci://ghcr.io/<owner>/charts/spear \
  --version 0.2.3 \
  -n spear \
  --create-namespace
```

## Relation to Phase 5

Phase 3/4 builds the formal distribution channels:

- GHCR images
- Helm OCI chart

Phase 5 then closes the default installation experience on top of them:

- `values.yaml` points to formal GHCR release images by default
- `values-dev.yaml` explicitly overrides back to local development image names

So in the current repository state:

- formal installation can use the default chart values directly
- local development and `kind` validation still use local images through `values-dev.yaml`

## Out of Scope

Phase 3/4 does not yet do the following:

- publish multi-arch images
- sign images or charts
- generate SBOMs or provenance

Those concerns are deferred to later enhancement phases.

## Completion Criteria

After a successful release, all of the following should hold:

1. The GitHub Release page still contains:
   - `sms-linux-amd64`
   - `spearlet-linux-amd64`
   - `spear-<version>.tgz`
   - `SHA256SUMS`
2. GHCR contains:
   - `ghcr.io/<owner>/spear-sms:vX.Y.Z`
   - `ghcr.io/<owner>/spear-spearlet:vX.Y.Z`
3. The OCI registry contains:
   - `oci://ghcr.io/<owner>/charts/spear --version X.Y.Z`
4. Users can:
   - `docker pull` the images
   - `helm pull` the chart

## Next Step

After Phase 3/4, the next focus should be enhancement work such as:

- multi-arch image and chart validation
- image and chart signing
- SBOM and provenance
