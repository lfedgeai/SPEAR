# AI Backends Configuration

This document describes how to configure `spearlet` AI backends and credentials.

## Where it lives

The configuration is loaded from `SPEAR_CONFIG` (TOML) and materialized into `config.toml` by the deployment layer for each environment.

## Credentials

Define API key sources under `[[spearlet.ai.credentials]]` and reference environment variables instead of storing plaintext keys.

```toml
[[spearlet.ai.credentials]]
name = "openai_default"
kind = "env"
api_key_env = "OPENAI_API_KEY"
```

## Backends

Each backend is configured under `[[spearlet.ai.backends]]`.

Required fields:

- `name`: unique backend name
- `api_profile`: implemented protocol profile, such as `chat_http`
- `provider_name`: explicit open identity, such as `openai` or `my-company-gateway`
- `base_url`: base URL (http(s))
- `hosting`: required, must be `local` or `remote`
- `ops`: supported operations
- `transports`: supported transports

Optional fields:

- `model`: fixed model for some backends
- `credential_ref`: optional secret reference (see below)
- `features`, `weight`, `priority`

Example:

Provider names use `[a-z0-9][a-z0-9._-]*`; profiles never infer the vendor.
Old backend keys `kind` and `provider` are rejected, including when mixed with
new keys. Credential `kind = "env"` is unrelated and remains unchanged.

```toml
[[spearlet.ai.backends]]
name = "openai-chat"
api_profile = "chat_http"
provider_name = "openai"
base_url = "https://api.openai.com/v1"
hosting = "remote"
model = "gpt-4o-mini"
credential_ref = "openai_default"
ops = ["chat_completions"]
features = ["supports_tools", "supports_json_schema"]
transports = ["http"]
weight = 100
priority = 0

[[spearlet.ai.backends]]
name = "openai-realtime-asr"
api_profile = "rt_asr_openai_ws"
provider_name = "openai"
model = "gpt-4o-mini-transcribe"
base_url = "https://api.openai.com/v1"
hosting = "remote"
credential_ref = "openai_default"
ops = ["speech_to_text"]
transports = ["websocket"]
weight = 100
priority = 0
```

## File ASR

For file transcription, use the **OpenAI File ASR** or **Qwen File ASR**
Web Admin template, or configure `api_profile = "asr_openai_http"` /
`"asr_qwen_http"`, `hosting = "remote"`, `ops = ["speech_to_text"]` and
`transports = ["http"]`. Default models are `gpt-transcribe` and
`qwen-audio-3.0-asr-flash-filetrans`, respectively. OpenAI uses `/v1`;
Qwen Filetrans uses `https://cn-beijing.maas.qianwenaiapi.com/api/v1`.
It automatically uploads temporary audio, submits a job, polls and downloads results.
`asr_qwen_http` exclusively selects Filetrans; the synchronous Qwen audio-chat
protocol and compatibility aliases are not supported.
Both accept WAV/MP3/FLAC bytes up to 6 MiB through the same FD/epoll API.
See the [file-ASR contract](api/spear-hostcall/file-asr-en.md) for SDK usage and limits.

## `hosting` semantics

`hosting` is configuration-driven and is used for reporting (Web Admin / SMS) and for clarity in multi-environment deployments.

- `local`: runs on the node (node-local process or local service)
- `remote`: external service (SaaS or remote cluster endpoint)

## `credential_ref` semantics

`credential_ref` is optional:

- If `credential_ref` is set (non-empty):
  - the referenced credential must exist
  - the referenced `api_key_env` must be present and non-empty in the runtime environment (`RuntimeConfig.global_environment` first, then the OS process env), otherwise the backend is filtered as unavailable
- If `credential_ref` is not set:
  - the backend is treated as “no-auth” (no API key header), useful for OpenAI-compatible proxies that do not require a key

## API Profiles

Common implemented profiles in this repository:

- `chat_http` (HTTP)
- `asr_openai_http` (HTTP file transcription)
- `asr_qwen_http` (temporary upload and asynchronous file transcription)
- `rt_asr_openai_ws` (WebSocket)
- `rt_asr_qwen_ws` (WebSocket)
- `ollama_chat` (HTTP, remote or node-local endpoint)
- `stub` (testing)

## Managed (local model) backends

Some backends are not configured in `config.toml`. They are created and reconciled by local model controllers (e.g. Web Admin “Local AI Models”).

Routing behavior:

- Configured backends (static) form the base registry.
- Managed backends are merged at routing time and can override availability for a provider/model combination on a node.

## SMS-managed remote backends

Remote backends created from SMS / Web Admin are now reconciled by `spearlet` through `BackendAssignmentController` and merged into the same dynamic backend registry used by local controllers.

Current protocol preflight support for SMS-managed remote backends:

- `chat_http`
- `asr_openai_http`
- `asr_qwen_http`
- `rt_asr_openai_ws`
- `rt_asr_qwen_ws`
- `ollama_chat`

Notes:

- Synchronous file-ASR preflight checks model access without audio. Filetrans
  preflight checks only upload authorization; neither proves successful transcription.
- The backend entry is created dynamically inside `spearlet`; this does not provision the remote service itself.
- If `credential_ref` is set, the referenced credential must still resolve successfully in the runtime environment, otherwise the backend is filtered as unavailable.
- Node backend reporting is intentionally one-way for node-owned facts only: `spearlet` reports static backends and local-controller backends, but does not echo SMS-managed remote backends back into SMS node snapshots.
