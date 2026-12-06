# SPEAR Local Kind + Helm Quick Guide

This document describes the shortest local path for validating SPEAR on Kubernetes: create a local `kind` cluster and deploy the Helm dev overlay that stays close to the current `docker compose` experience.

The current path deploys:

- `rustfs`
- `sms`
- `spearlet`

The goal is to keep the local Kubernetes experience close to the Compose topology, not to define the long-term production deployment model yet.

## When to use this guide

- You want to verify that the Helm chart works locally
- You want a Kubernetes topology that stays close to the Compose experience
- You want to validate the basic connectivity between `sms`, `spearlet`, and `rustfs`

## Prerequisites

Make sure the following tools are installed and usable:

- `docker`
- `kind`
- `kubectl`
- `helm`

Optional sanity check:

```bash
kind version
kubectl version --client=true
helm version --short
docker version
```

## Step 1: Create a kind cluster

Use a dedicated local cluster name such as `spear-dev`:

```bash
kind create cluster --name spear-dev
```

If the cluster already exists, you can skip this step.

## Step 2: Build local images

The Helm dev overlay currently expects these image names:

- `spear-sms:latest`
- `spear-spearlet:latest`

For faster local validation, prefer the debug-oriented build:

```bash
docker build \
  -f deploy/docker/sms/Dockerfile \
  --build-arg CARGO_BUILD_PROFILE=dev \
  --build-arg CARGO_OUTPUT_DIR=debug \
  -t spear-sms:latest .

docker build \
  -f deploy/docker/spearlet/Dockerfile \
  --build-arg CARGO_BUILD_PROFILE=dev \
  --build-arg CARGO_OUTPUT_DIR=debug \
  -t spear-spearlet:latest .
```

If you want to validate something closer to a release image, you can omit those build args and use the default Dockerfile behavior, but the first cold build will take much longer.

## Step 3: Load images into kind

```bash
kind load docker-image --name spear-dev \
  spear-sms:latest \
  spear-spearlet:latest
```

This step is required. Nodes inside `kind` do not automatically see the image cache from your host Docker daemon.

## Step 4: Install with the Helm dev overlay

For local kind validation, use `values-dev.yaml`:

```bash
helm upgrade --install spear deploy/helm/spear \
  -n spear \
  --create-namespace \
  -f deploy/helm/spear/values-dev.yaml
```

This overlay currently:

- Enables embedded `rustfs`
- Configures `sms` to use `rustfs` object storage by default
- Explicitly overrides `sms` / `spearlet` back to the local development images `spear-sms:latest` and `spear-spearlet:latest`
- Uses development-oriented behavior that stays close to Compose

## Step 5: Wait for pods to become Ready

```bash
kubectl -n spear wait \
  --for=condition=Ready \
  pod \
  -l app.kubernetes.io/instance=spear \
  --timeout=300s
```

To inspect the current pod status:

```bash
kubectl -n spear get pods -o wide
```

Under normal conditions, you should see:

- `spear-spear-rustfs-0`
- `spear-spear-sms-0`
- `spear-spear-spearlet-*`

## Step 6: Access services locally

### Access SMS HTTP and Web Admin

```bash
kubectl -n spear port-forward svc/spear-spear-sms 18080:8080 18082:8081
```

Endpoints:

- Console: <http://127.0.0.1:18080/console>
- Health: <http://127.0.0.1:18080/health>
- Swagger UI: <http://127.0.0.1:18080/swagger-ui>
- Web Admin: <http://127.0.0.1:18082/>

### Access RustFS

```bash
kubectl -n spear port-forward svc/spear-spear-rustfs 19000:9000 19001:9001
```

Useful local endpoints:

- API: <http://127.0.0.1:19000>
- Console Port: <http://127.0.0.1:19001>

### Access SPEARlet health

```bash
kubectl -n spear port-forward svc/spear-spear-spearlet 18081:8081
```

Endpoint:

- SPEARlet Health: <http://127.0.0.1:18081/health>

## Step 7: Quick verification

Use the following commands for a basic health pass:

```bash
curl -fsS http://127.0.0.1:18080/health
curl -I -fsS http://127.0.0.1:18080/console
curl -I -fsS http://127.0.0.1:18082/
curl -fsS http://127.0.0.1:18081/health
```

If the main path is healthy, you will usually observe:

- `sms /health` returns `healthy`
- `spearlet /health` returns `healthy`
- Console and Web Admin return `200 OK`

It is also useful to inspect logs:

```bash
kubectl -n spear logs spear-spear-sms-0 --tail=80
kubectl -n spear logs spear-spear-rustfs-0 --tail=80
kubectl -n spear logs deploy/spear-spear-spearlet --tail=80
```

In `sms` logs, messages like the following usually indicate the main path is working:

- `SMS server started successfully`
- `SPEARlet registered`

## HTTPS note

If you also want to validate HTTPS in kind, add this overlay on top of the dev overlay:

- `deploy/helm/spear/values-dev-https.yaml`

That path depends on:

- An Ingress Controller already installed in the cluster
- A TLS Secret already created
- Local hosts or DNS resolving `spear.local` to the ingress entrypoint

Prefer the direct host `443` path when possible. If you already have an existing kind cluster and do not want to recreate it, fall back to the local `8443` port-forward path.

### Option A: map host `80/443` and access `https://spear.local`

If you have not created the kind cluster yet, use this config instead:

```yaml
# kind-spear-https.yaml
kind: Cluster
apiVersion: kind.x-k8s.io/v1alpha4
nodes:
  - role: control-plane
    extraPortMappings:
      - containerPort: 80
        hostPort: 80
        protocol: TCP
      - containerPort: 443
        hostPort: 443
        protocol: TCP
```

Create the cluster:

```bash
kind create cluster --name spear-dev --config kind-spear-https.yaml
```

Install `ingress-nginx`:

```bash
kubectl apply -f https://raw.githubusercontent.com/kubernetes/ingress-nginx/main/deploy/static/provider/kind/deploy.yaml
kubectl -n ingress-nginx wait \
  --for=condition=Ready \
  pod \
  -l app.kubernetes.io/component=controller \
  --timeout=300s
```

Then create the `spear-dev-tls` Secret.

For temporary validation, a self-signed certificate is enough:

```bash
openssl req -x509 -nodes -days 365 -newkey rsa:2048 \
  -keyout spear.local.key \
  -out spear.local.crt \
  -subj "/CN=spear.local"
```

Create the TLS Secret:

```bash
kubectl -n spear create secret tls spear-dev-tls \
  --cert=spear.local.crt \
  --key=spear.local.key
```

Install with the `dev + https` overlays:

```bash
helm upgrade --install spear deploy/helm/spear \
  -n spear \
  --create-namespace \
  -f deploy/helm/spear/values-dev.yaml \
  -f deploy/helm/spear/values-dev-https.yaml
```

Finally, point `spear.local` to your host:

```bash
echo "127.0.0.1 spear.local" | sudo tee -a /etc/hosts
```

You can now access:

- `https://spear.local/console`
- `https://spear.local/admin`

### Option B: keep the existing kind cluster and forward to local `8443`

If you already have a kind cluster without host `80/443` mappings, keep it, install `ingress-nginx`, and forward the Ingress Controller `443` port to your host:

```bash
kubectl apply -f https://raw.githubusercontent.com/kubernetes/ingress-nginx/main/deploy/static/provider/kind/deploy.yaml
kubectl -n ingress-nginx wait \
  --for=condition=Ready \
  pod \
  -l app.kubernetes.io/component=controller \
  --timeout=300s

kubectl -n ingress-nginx port-forward svc/ingress-nginx-controller 8443:443
```

Create the same `spear-dev-tls` Secret and install with:

```bash
helm upgrade --install spear deploy/helm/spear \
  -n spear \
  --create-namespace \
  -f deploy/helm/spear/values-dev.yaml \
  -f deploy/helm/spear/values-dev-https.yaml
```

Add the local hosts entry:

```bash
echo "127.0.0.1 spear.local" | sudo tee -a /etc/hosts
```

The access URLs become:

- `https://spear.local:8443/console`
- `https://spear.local:8443/admin`

### HTTPS verification

If you use a self-signed certificate, browser trust warnings are expected. For a quick CLI check, start with `curl -k`:

```bash
curl -kI https://spear.local/console
curl -kI https://spear.local/admin
```

If you use the `8443` path:

```bash
curl -kI https://spear.local:8443/console
curl -kI https://spear.local:8443/admin
```

If you want a smoother browser experience locally, prefer generating a locally trusted certificate for `spear.local` with `mkcert` and use it instead of the self-signed certificate above.

For the broader design boundary, see:

- [Helm V2 Skeleton](./helm-v2-skeleton-en.md)

## Common issues

### 1. Pods never become Ready

Inspect events and logs first:

```bash
kubectl -n spear describe pod spear-spear-sms-0
kubectl -n spear logs spear-spear-sms-0
```

Common causes include:

- Images were not loaded into `kind`
- Local image tags do not match the values configuration
- Object storage or local volume permissions are wrong during first startup

### 2. Pages are not reachable

Check these first:

- The `port-forward` commands are still running
- The target pods are `Ready`
- The local ports are not already occupied

### 3. You want to redeploy

You can simply run:

```bash
helm upgrade --install spear deploy/helm/spear \
  -n spear \
  -f deploy/helm/spear/values-dev.yaml
```

## Cleanup

Remove the Helm release:

```bash
helm uninstall spear -n spear
```

Delete the kind cluster:

```bash
kind delete cluster --name spear-dev
```

## Suggested reading

- [Helm V2 Skeleton](./helm-v2-skeleton-en.md)
