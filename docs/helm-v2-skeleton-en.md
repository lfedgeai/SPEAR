# SPEAR Helm V2 Skeleton

This document describes the newly rebuilt Helm skeleton in the repository. Its goal is not to cover every production feature immediately, but to establish a clean, stable, and extensible deployment foundation first.

## Goals

- Make `deploy/helm/spear` the single Helm entry point again
- Keep a clear split between `Compose` and `Helm`: Compose for local development, Helm for Kubernetes deployments
- Keep value names close to the real runtime configuration model, so the chart layer does not drift away from the application layer
- Start with a maintainable skeleton, then add Ingress, PDB, NetworkPolicy, HPA, monitoring, and other capabilities incrementally

## Current Layout

- `deploy/helm/spear/Chart.yaml`
  - Chart metadata
- `deploy/helm/spear/values.yaml`
  - Common defaults; currently pointing to the formal release images on GHCR
- `deploy/helm/spear/values-dev.yaml`
  - Lightweight overrides for local or validation clusters; enables embedded `rustfs` by default and explicitly restores local development image names
- `deploy/helm/spear/values-dev-https.yaml`
  - Dev HTTPS overlay; exposes `/console` and `/admin` through Ingress by default
- `deploy/helm/spear/templates/_helpers.tpl`
  - Shared naming and labeling helpers
- `deploy/helm/spear/templates/ingress.yaml`
  - Optional HTTPS / entry-layer template
- `deploy/helm/spear/templates/rustfs-*`
  - Embedded object storage component enabled by default for dev
- `deploy/helm/spear/templates/sms-*`
  - SMS ConfigMap, Service, and StatefulSet
- `deploy/helm/spear/templates/spearlet-*`
  - SPEARlet ConfigMap, Service, and workload
- `deploy/helm/spear/templates/NOTES.txt`
  - Basic post-install access hints

## Design Choices

### SMS uses StatefulSet

- SMS still carries local state directory semantics today, such as database, object storage, and execution log paths
- Because of that, the skeleton starts with `StatefulSet + PVC/emptyDir` instead of pretending the control plane is already horizontally scalable
- `sms.replicaCount` is exposed, but the default should still be treated as single-replica until the state model is revisited

### SPEARlet supports both Deployment and DaemonSet

- `DaemonSet` fits node-agent or per-node cache scenarios better
- `Deployment` fits development, lightweight validation, or controlled worker replica scenarios better
- The skeleton switches between them via `spearlet.workload.kind`

### ConfigMap holds stable config, env keeps only currently needed dynamic values

- `config.toml` is generated from ConfigMap for stable structured configuration
- Runtime-bound values such as `SPEARLET_NODE_NAME` and `SPEARLET_ADVERTISE_IP` are injected through Downward API env
- Embedded `rustfs` in dev uses convenience default credentials only for local ergonomics
- Real secrets, such as OpenAI keys or production object storage credentials, should still be wired through Secret / External Secret flows once there is a concrete need

### Dev enables embedded RustFS by default

- `values-dev.yaml` enables embedded `rustfs` by default
- That makes the Helm dev topology much closer to the current `docker compose` topology: `rustfs + sms + spearlet`
- The goal of this path is to keep local validation ergonomics aligned, not to define the long-term production storage choice yet
- To avoid breaking the formal installation defaults, `values-dev.yaml` also overrides the image repository and tag back to the local development images `spear-sms:latest` and `spear-spearlet:latest`

### Default values point to formal release images

- `values.yaml` currently defaults to `ghcr.io/lfedgeai/spear-sms:v0.2.3`
- `values.yaml` currently defaults to `ghcr.io/lfedgeai/spear-spearlet:v0.2.3`
- This allows formal Helm installation to use the default values directly without extra `--set` overrides for image repository and tag

### HTTPS is provided through Ingress

- In Compose, HTTPS is added through a separate Caddy overlay
- In Helm, we do not embed another proxy container and instead use the more standard `Ingress + TLS termination` approach
- To keep the workflow similar, the repository now provides `values-dev-https.yaml` as a dev HTTPS overlay, similar in role to `compose.https.yaml`
- Routing rules:
  - `/admin` -> SMS Web Admin port
  - `/` and all other paths -> SMS HTTP port, so `/console`, `/api/*`, and `/swagger-ui` continue to work with same-origin requests

### What is intentionally not included yet

- No unused naming overrides, global labels, scheduling hooks, or image-pull extension points
- No HPA in the skeleton phase
- No PDB / NetworkPolicy / ServiceMonitor in the skeleton phase
- No attempt to template every AI, object storage, or Kubernetes runtime detail on day one

Those features are still important, but they should land as follow-up PRs after the skeleton is stable, instead of turning the first chart version into an oversized template bundle again.

## Values Boundaries

### `sms`

- Owns the control-plane workload
- Key fields:
  - `sms.image.*`
  - `sms.service.*`
  - `sms.persistence.*`
  - `sms.config.database.*`
  - `sms.config.objectStorage.*`
  - `sms.extraEnv`

### `rustfs`

- Owns the embedded object storage component for dev
- Key fields:
  - `rustfs.enabled`
  - `rustfs.image.*`
  - `rustfs.service.*`
  - `rustfs.persistence.*`
  - `rustfs.auth.*`

### `spearlet`

- Owns the node-runtime workload
- Key fields:
  - `spearlet.workload.kind`
  - `spearlet.workload.replicaCount`
  - `spearlet.persistence.type`
  - `spearlet.config.smsGrpcAddr`
  - `spearlet.config.smsHttpAddr`
  - `spearlet.config.storage.*`

## Usage

Render the default chart:

```bash
helm template spear deploy/helm/spear
```

Render with the dev overlay:

```bash
helm template spear deploy/helm/spear \
  -f deploy/helm/spear/values-dev.yaml
```

Install into a cluster:

```bash
helm upgrade --install spear deploy/helm/spear \
  -f deploy/helm/spear/values-dev.yaml \
  -n spear --create-namespace
```

With the dev overlay, `sms` switches to the `rustfs` object storage backend and points to the embedded RustFS Service automatically.

Render with the dev HTTPS overlay:

```bash
helm template spear deploy/helm/spear \
  -f deploy/helm/spear/values-dev.yaml \
  -f deploy/helm/spear/values-dev-https.yaml
```

Install dev + HTTPS:

```bash
helm upgrade --install spear deploy/helm/spear \
  -f deploy/helm/spear/values-dev.yaml \
  -f deploy/helm/spear/values-dev-https.yaml \
  -n spear --create-namespace
```

Before enabling dev HTTPS, make sure:

- An Ingress Controller is already installed in the cluster
- A TLS Secret named `spear-dev-tls` exists, or the secret name in `values-dev-https.yaml` is changed to your own value
- Local hosts / DNS resolves `spear.local` to the ingress entrypoint

## Recommended Next Steps

Continue in this order:

1. Add a clear Secret integration contract
2. Add Ingress
3. Add PDB / NetworkPolicy
4. Add metrics exposure and ServiceMonitor
5. Revisit the SMS state model before attempting real high availability

## Current Status

This Helm V2 skeleton is meant to be a clean new starting point, not a finished production Helm solution.

The repository intentionally keeps only the common values file and the dev overlay for now.
There is no `values-prod.yaml` at this stage, because the production boundary for embedded storage, ingress, observability, and security policy is not finalized yet, and adding a prod overlay too early would be misleading.

As the chart evolves, keep these principles:

- Do not let the template structure get ahead of actual runtime capabilities
- Do not create a values naming system that drifts away from application configuration semantics
- Do not force Secret handling, Ingress, monitoring, and autoscaling into the first version all at once
