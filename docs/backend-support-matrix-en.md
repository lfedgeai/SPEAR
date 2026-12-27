# Backend Support Matrix

This document summarizes the backend capability matrix that is already implemented in the current `spear` codebase.

It separates three concerns:

- what operations exist in IR / protocol enums
- what built-in adapters actually implement
- what Web Admin currently allows users to create

This matrix reflects current behavior only. Historical design notes, reserved fields, or future plans are not treated as shipped support.

## Design Principles

- `provider_name` is an open identity, not a vendor whitelist. Any valid identity
  can reuse an implemented profile; the examples below are presets, not admission rules.
- `api_profile` identifies the backend adapter shape, such as `chat_http`
- `operations` identify the externally declared capability, such as `chat_completions`
- a backend can participate in routing only if:
  - the declared operation is valid
  - the selected `api_profile` actually implements that operation
- the runtime assembly layer validates profile, hosting, operations and transports before registration
- static availability is not network verification; realtime preflight requires a WebSocket
  session acknowledgement and does not claim to test audio transcription

## Built-in Runtime Matrix

| API profile | Hosting | Transport | Currently supported operations | Notes |
|---|---|---|---|---|
| `chat_http` | remote | `http` | `chat_completions` | Provider-neutral HTTP chat adapter used by OpenAI and Qwen |
| `asr_openai_http` | remote | `http` | `speech_to_text` | Synchronous multipart file transcription |
| `asr_qwen_http` | remote | `http` | `speech_to_text` | Temporary upload, async Qwen Filetrans and structured result download |
| `ollama_chat` | remote or local endpoint-style | `http` | `chat_completions` | Ollama-compatible HTTP adapter |
| `rt_asr_openai_ws` | remote | `websocket` | `speech_to_text` | OpenAI-style realtime websocket ASR adapter |
| `rt_asr_qwen_ws` | remote | `websocket` | `speech_to_text` | Qwen realtime websocket ASR adapter |
| `llamacpp` | local | `http` | `chat_completions` | Node-local managed `llama-server` adapter |
| `vllm` / `vllm_openai_compatible` | local | `http` | `chat_completions` | Existing external endpoint; managed process orchestration is not implemented |
| `stub` | local / internal | in-process | `chat_completions` | Test / development only |

## Current Web Admin Create Flows

Web Admin offers guided templates and a Custom Backend editor:

- remote templates use shared `remote.config`
- local templates select `local.runtime` and use `local.config`
- Custom Backend accepts arbitrary valid provider identities
- Guided and custom editors share profile capability checks. The generic
  compatible gateway requires its own identity and does not assume tool support.
- Dedicated file-ASR templates use `asr_openai_http` / `asr_qwen_http`;
  `chat_http + speech_to_text` remains invalid.

### Remote

Current `provider_name / api_profile` combinations available from the UI:

| Hosting | Provider | API profile | Default / common operations | Notes |
|---|---|---|---|---|
| `remote` | `openai` | `chat_http` | `chat_completions` | Standard remote HTTP chat backend |
| `remote` | `openai` | `asr_openai_http` | `speech_to_text` | File ASR; default `gpt-transcribe` |
| `remote` | `qwen` | `asr_qwen_http` | `speech_to_text` | Qwen File ASR template; default `qwen-audio-3.0-asr-flash-filetrans` |
| `remote` | `openai` | `rt_asr_openai_ws` | `speech_to_text` | Remote websocket ASR backend |
| `remote` | `qwen` | `chat_http` | `chat_completions` | Remote Qwen chat backend through the shared HTTP chat adapter |
| `remote` | `qwen` | `rt_asr_qwen_ws` | `speech_to_text` | Remote Qwen websocket ASR backend |
| `remote` | `ollama` | `ollama_chat` | `chat_completions` | External Ollama-compatible endpoint |

### Local

Current `provider_name / api_profile` combinations available from the UI:

| Hosting | Provider | API profile | Current behavior | Notes |
|---|---|---|---|---|
| `local` | `llamacpp` | `llamacpp` | managed local runtime | Starts / manages node-local `llama-server` |
| `local` | `vllm` | `vllm` | existing endpoint | Requires a base URL; does not launch a process |

The vLLM template writes `local.runtime=vllm`, `local.config.mode=external_endpoint`
and `spec.base_url`. Assignment reconciliation checks connectivity and model access
before Ready; failed probes report Error without registering the backend.
An absent endpoint or unsupported explicit mode is rejected before persistence.
This does not imply that llama.cpp model-source preflight supports vLLM.

OpenAI and Qwen realtime profiles both passed real PCM fixture transcription tests,
including final transcription events. This is separate from no-audio preflight and
does not establish accuracy or Docker deployment readiness. See the
[design acceptance evidence](ai-backend-provider-model-design-en.md#regression-status).

The synchronous profiles and the new Qwen Filetrans profile have real WAV
transcription evidence through the host API. All use request/response FDs and
epoll, with local close/termination cancellation. Inputs remain WAV/MP3/FLAC up
to 6 MiB; deadlines default to 120 seconds and can reach 30 minutes.
Filetrans preflight verifies upload authorization, not model execution or
transcription. Cloud job cancellation, durable recovery and guest URL inputs
remain unsupported. See the
[file-ASR hostcall contract](api/spear-hostcall/file-asr-en.md).

### Local llama.cpp surfaced fields

For `local + llamacpp`, Web Admin now exposes common runtime fields directly and persists them into backend metadata:

- `model_url`
- `model_path`
- `skip_download`
- `download_timeout_s`
- `threads`
- `ctx_size`

## Operations Present in Protocol But Not Fully Implemented

The following operations may still appear in parts of IR, filters, or future-facing abstractions, but there is no complete built-in adapter support today:

- `embeddings`
- `image_generation`
- `text_to_speech`
- `realtime_voice`

So when judging support, use the runtime adapter matrix plus `api_profile` / `operation` validation, not enum presence alone.

## Recommended Current Usage

- Standard chat backend:
  - `api_profile = chat_http`
  - `operations = ["chat_completions"]`
- Realtime ASR backend:
  - `api_profile = rt_asr_openai_ws` or `rt_asr_qwen_ws`
  - `operations = ["speech_to_text"]`
- Local llama.cpp backend:
  - `api_profile = llamacpp`
  - `operations = ["chat_completions"]`
  - plus local metadata-backed runtime fields

## Discouraged Configurations

The following should not be treated as valid runtime-ready configurations in the current codebase:

- `rt_asr_openai_ws` + `realtime`
- `rt_asr_openai_ws` + `realtime_voice`
- `rt_asr_qwen_ws` + `realtime`
- `rt_asr_qwen_ws` + `realtime_voice`
- `chat_http` + `speech_to_text`
- any `api_profile` declaring an operation that its adapter does not implement

## Recommended Extension Order

If a new operation needs to become first-class support:

1. implement the adapter behavior first
2. register the `api_profile` / `operation` mapping in runtime assembly
3. expose it in Web Admin only after runtime support exists

Avoid exposing operations in UI before the runtime can actually execute them.

## Related Current Docs

- [web-admin-overview-en.md](./web-admin-overview-en.md) for the current Web Admin page and API surface
- [web-admin-ui-guide-en.md](./web-admin-ui-guide-en.md) for actual operator workflows
- [ai-backend-unified-control-plane-design-en.md](./ai-backend-unified-control-plane-design-en.md) for the control-plane model behind backend identity, placement, and status
