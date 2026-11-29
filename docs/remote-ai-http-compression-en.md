# Remote AI HTTP Compression

## Summary

SPEAR remote HTTP AI backends now support automatic decoding for gzip-compressed JSON responses.

## Why this matters

Some OpenAI-compatible providers return `Content-Encoding: gzip` for chat responses.
Without response decompression, the runtime can receive compressed bytes and fail JSON parsing with errors like:

```text
expected value at line 1 column 1
```

## Current behavior

- `reqwest` runtime support includes `gzip` decoding.
- `chat_http` and shared `http_json` execution paths can parse decoded JSON bodies normally.
- Existing backend configuration does not need to change.

## Affected scenarios

- DeepSeek and other OpenAI-compatible remote chat backends
- Any remote AI HTTP backend that returns gzip-compressed JSON payloads

## Verification

- Added a regression test that serves a gzip-compressed JSON response and verifies that `post_json_blocking(...)` returns a decoded body that can be parsed successfully.
