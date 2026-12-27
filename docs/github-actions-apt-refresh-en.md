# GitHub Actions Apt Refresh Fix

## Summary

The `SPEAR Build and Test` GitHub Actions workflow now refreshes apt package
indices before installing Ubuntu system dependencies, pins the Linux runner to
`ubuntu-24.04`, and keeps the default GNU linker toolchain for Rust builds.

## Why

The previous workflow used `apt install` directly on `ubuntu-latest`. When the
runner image cached stale package metadata while upstream mirrors had already
rotated package files, dependency installation could fail with `404 Not Found`
errors such as `libasound2-dev`.

## Change

- replace script-oriented `apt` usage with `apt-get`
- run `sudo apt-get update` before dependency installation
- install packages with `-y --no-install-recommends` to keep CI behavior stable
- pin the workflow runner to `ubuntu-24.04` so the build environment does not
  drift with `ubuntu-latest`
- remove the temporary Linux `clang + lld` override after GitHub-hosted test
  links started crashing inside LLVM `ld.lld`
- disable Cargo debug information for the dev and test profiles and incremental
  compilation **only in this CI job**. The runner reported 39 MB free after
  WasmEdge tests, then ran out of space linking Wasmi test binaries. Both
  suites and debug assertions remain enabled; CI backtraces have less detail.

## Affected Workflow

- `.github/workflows/core-build.yaml`

## Operational Impact

- makes the CI dependency step resilient to mirror/index skew on GitHub-hosted
  Ubuntu runners
- keeps Rust and vendored RocksDB builds on the more stable default GNU linker
  path for the pinned LTS runner
- does not change the runtime behavior of SMS, Spearlet, Web Admin, or samples
