# Remote AI TLS Skip Verify

## Purpose

Use `spearlet.ai.insecure_skip_verify` only for development or controlled internal environments where a trusted enterprise TLS interception certificate is not installed inside the container.

## Configuration

- Default behavior:

  Local SPEARlet development defaults now enable `spearlet.ai.insecure_skip_verify = true` so remote AI backends can work in corporate TLS-intercepted environments without extra setup.

- Config file: `config/spearlet/config.toml`

```toml
[spearlet.ai]
insecure_skip_verify = true
```

- Docker Compose environment:

```bash
SPEARLET_AI_INSECURE_SKIP_VERIFY=true
```

- To opt out explicitly:

```bash
SPEARLET_AI_INSECURE_SKIP_VERIFY=false
```

## Scope

This flag affects:

- node-side remote backend preflight
- assignment-controller remote backend verification
- runtime HTTP JSON requests sent by AI backends

## Warning

- This disables TLS certificate verification for remote AI HTTP traffic.
- The default-enabled behavior is intended for local development only.
- Do not enable it in production or public-network deployments.
- Prefer installing the correct enterprise CA into the container trust store whenever possible.
