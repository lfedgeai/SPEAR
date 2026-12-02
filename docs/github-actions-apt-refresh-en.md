# GitHub Actions Apt Refresh Fix

## Summary

The `SPEAR Build and Test` GitHub Actions workflow now refreshes apt package
indices before installing Ubuntu system dependencies.

## Why

The previous workflow used `apt install` directly on `ubuntu-latest`. When the
runner image cached stale package metadata while upstream mirrors had already
rotated package files, dependency installation could fail with `404 Not Found`
errors such as `libasound2-dev`.

## Change

- replace script-oriented `apt` usage with `apt-get`
- run `sudo apt-get update` before dependency installation
- install packages with `-y --no-install-recommends` to keep CI behavior stable

## Affected Workflow

- `.github/workflows/core-build.yaml`

## Operational Impact

- makes the CI dependency step resilient to mirror/index skew on GitHub-hosted
  Ubuntu runners
- does not change the runtime behavior of SMS, Spearlet, Web Admin, or samples
