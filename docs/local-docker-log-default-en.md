## Summary

- The local Docker Compose stack now defaults `spearlet` to `debug` log level in `deploy/docker/compose.local.yaml`.
- This makes backend-request diagnostics visible by default during local development without requiring an extra `SPEARLET_LOG_LEVEL=debug` override.

## Scope

- Affected file: `deploy/docker/compose.local.yaml`
- Changed default: `SPEARLET_LOG_LEVEL`
- Old default: `info`
- New default: `debug`

## Notes

- This change only affects the local Docker Compose workflow.
- Operators can still override the value explicitly through environment variables when they want a quieter local stack.
