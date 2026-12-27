# SPEAR Release Foundation Phase 1

> Historical phase document. This phase has been completed. The document is retained for rollout context, boundaries, and acceptance evidence only, not as the current implementation or release-operations entry point.

This document defines Phase 1 of the SPEAR release workflow: align the version baseline, artifact naming, and release boundaries first, then implement GitHub Release, Docker image publishing, and Helm OCI distribution in later phases.

## Goals

- Align the version baseline across the repository so `Cargo.toml`, the Helm chart, and GitHub Releases do not drift apart
- Define the external release artifact boundary for SPEAR
- Separate local development image naming from formal release naming
- Provide a stable base for Phase 2 through Phase 4 instead of overbuilding the release system at once

## Current Baseline

- Existing GitHub release version: `v0.2.2`
- Current planned next release: `v0.2.3`
- Before any new formal release is created, the internal repository version fields are aligned to `0.2.3`

The internal version fields aligned in this phase are:

- `Cargo.toml` -> `0.2.3`
- `deploy/helm/spear/Chart.yaml` `version` -> `0.2.3`
- `deploy/helm/spear/Chart.yaml` `appVersion` -> `0.2.3`

## Artifact Boundary

Phase 1 defines the external SPEAR release boundary first. It does not try to complete all publishing automation yet.

### 1. Binary artifacts

- `sms`
- `spearlet`

These remain the binary assets attached to GitHub Releases.

### 2. Docker images

- `spear-sms`
- `spear-spearlet`

These are the formal container artifacts to publish in Phase 3.

### 3. Helm chart

- chart name: `spear`

This chart is the Helm release artifact for Phase 2 and Phase 4.

### 4. Third-party dependency components

- `rustfs` remains an upstream dependency and is not included in SPEAR-owned release artifacts

This keeps the release boundary clean and avoids mixing development convenience dependencies with formal release outputs.

## Version Rules

### Git tags

- Formal external versions use `vX.Y.Z`
- The current target version being prepared is `v0.2.3`
- Future releases must increment from this version instead of restarting from `0.1.x`

### Cargo version

- The package version in `Cargo.toml` should stay aligned with the current release baseline
- Unless there is a strong reason not to, the Rust package version follows the GitHub Release version line

### Helm chart version

- `Chart.yaml version` is the chart version
- `Chart.yaml appVersion` is the default SPEAR application version the chart points to
- In the current phase, both are aligned to `0.2.3`

If the chart and application need to evolve independently later, that decision can be made separately.

## Boundary Between Local Development Images and Formal Release Images

The current Helm dev and kind guides still use local development image names:

- `spear-sms:latest`
- `spear-spearlet:latest`

That path remains valid for:

- local Docker builds
- local kind validation
- development loops that do not depend on an external registry

Phase 1 intentionally does not do the following:

- change the Helm default image repository to `ghcr.io/...`
- switch default tags to a formal release value that is not published yet
- make the local development flow depend on an external registry

Those changes are deferred to later phases:

- Phase 2: minimum GitHub Release loop
- Phase 3: Docker image publishing to GHCR
- Phase 4: formal Helm chart distribution, preferably OCI

## Current Conventions

After Phase 1, the repository should follow these conventions:

1. The release line continues from `v0.2.2` toward `v0.2.3`
2. SPEAR-owned formal artifacts are limited to three groups:
   - `sms` / `spearlet` binaries
   - `spear-sms` / `spear-spearlet` container images
   - `spear` Helm chart
3. `rustfs` is not part of SPEAR-owned release artifacts
4. The local development path may continue using local image names and `latest`
5. Formal registry changes, image publishing, and Helm OCI publishing are deferred to later phases

## Phase 1 Completion Criteria

Phase 1 is complete when all of the following are true:

- the internal repository version baseline is aligned to `0.2.3`
- release artifact names and boundaries are documented
- the boundary between the local development path and the formal release path is documented
- the follow-up phase order is clear

## Next Step

The recommended next step is Phase 2, limited to the minimum release loop:

- tag-triggered GitHub Release
- build `sms` / `spearlet`
- package the `spear` Helm chart
- upload the binaries and chart `.tgz` as release assets
