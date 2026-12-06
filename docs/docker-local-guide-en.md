# SPEAR Local Docker Compose Quick Guide

This document explains how to start a default local SPEAR stack with Docker Compose.

This path is best when you:

- are trying SPEAR for the first time
- want the fastest local startup path
- want to validate `sms`, `spearlet`, browser Console, and Web Admin first

The default topology starts:

- `rustfs`
- `sms`
- `spearlet`

If you add the HTTPS overlay, it also starts:

- `https-proxy`

## Prerequisites

Make sure the following tools are installed and working:

- `docker`
- `docker compose`

Optional sanity check:

```bash
docker version
docker compose version
```

## Start the default local stack

```bash
docker compose -f deploy/docker/compose.local.yaml up -d --build
```

This command builds and starts the default local HTTP stack.

## Default URLs

- Console: <http://127.0.0.1:18080/console>
- SMS Health: <http://127.0.0.1:18080/health>
- Swagger UI: <http://127.0.0.1:18080/swagger-ui/>
- Web Admin: <http://127.0.0.1:18082/>
- SPEARlet Health: <http://127.0.0.1:18081/health>

## Quick verification

You can run:

```bash
curl -fsS http://127.0.0.1:18080/health
curl -I -fsS http://127.0.0.1:18080/console
curl -I -fsS http://127.0.0.1:18082/
curl -fsS http://127.0.0.1:18081/health
```

If the main path is healthy, you will usually see:

- `sms /health` returns `healthy`
- `spearlet /health` returns `healthy`
- Console and Web Admin return `200 OK`

## Inspect services

```bash
docker compose -f deploy/docker/compose.local.yaml ps
```

To inspect logs:

```bash
docker compose -f deploy/docker/compose.local.yaml logs -f
```

## Stop and clean up

Stop:

```bash
docker compose -f deploy/docker/compose.local.yaml down
```

Remove local data:

```bash
docker compose -f deploy/docker/compose.local.yaml down -v
```

## Local HTTPS access

If you want browser-facing pages over HTTPS, add the local HTTPS overlay:

```bash
docker compose \
  -f deploy/docker/compose.local.yaml \
  -f deploy/docker/compose.https.yaml \
  up -d --build
```

Default HTTPS URLs:

- Web Admin: <https://127.0.0.1:18443/admin>
- Console: <https://127.0.0.1:18444/console>

For full HTTPS details, see:

- [deploy/docker/README-https.md](../deploy/docker/README-https.md)

## When to use Docker vs Kind

- `Docker Compose`
  - Best for first-time setup and the fastest local validation loop
- `kind + Helm`
  - Best for validating the Kubernetes deployment path

If you want to validate Helm on local Kubernetes, see:

- [Local Kind + Helm Quick Guide](./kind-local-helm-guide-en.md)
