# File ASR: FD And Epoll

## Protocols

- `asr_openai_http`: multipart `POST {base_url}/audio/transcriptions`, JSON response.
  Default model: `gpt-transcribe`.
- `asr_qwen_http`: native temporary upload and asynchronous Filetrans,
  default model `qwen-audio-3.0-asr-flash-filetrans`.
- Both declare `speech_to_text` over `http`, with remote hosting. Provider identity
  remains configurable; neither profile requires a vendor-name whitelist.
- OpenAI's API base URL includes `/v1`, not the operation path.
- Filetrans uses the native `/api/v1` base URL, not `/compatible-mode/v1`.
  It preserves structured transcripts, sentence timestamps and returned speaker information.
  Caller-supplied URL/object-reference input is not implemented.

Protocol references checked: OpenAI “Create transcription” and Qianwen's
temporary-upload and Qwen-Audio-ASR-Filetrans HTTP documentation.
`asr_qwen_http` exclusively identifies Filetrans. The synchronous Qwen audio-chat
implementation has been removed; there are no compatibility aliases or
model-dependent protocol switches.

Assembly and adapter entry points use consistent protocol-level names:

| API Profile | Runtime Adapter Kind | Backend Type | Module |
| --- | --- | --- | --- |
| `asr_openai_http` | `AsrOpenAiHttp` | `OpenAiAsrHttpBackend` | `asr_openai_http` |
| `asr_qwen_http` | `AsrQwenHttp` | `QwenAsrHttpBackend` | `asr_qwen_http` |

The typed parameters are `QwenAsrHttpParameters`, preflight uses
`preflight_qwen_asr_http`, and protocol contracts live in
`qwen_asr_http_contract_tests.rs`. These parameters retain Qwen-specific validation
and wire serialization; the guest JSON field remains `parameters`.
Filetrans remains in the official model ID and concrete workflow descriptions,
errors and workflow-specific test names. The `qwen_temporary_upload` helper
retains its specific responsibility.
These protocol names do not restrict `provider_name` or introduce a generic job framework.

## Execution Model

The guest creates a request FD, configures it, appends audio chunks, and sends
exactly once. `send` binds one backend before scheduling and returns a separate
response FD without waiting for network completion. Both synchronous HTTP and
asynchronous vendor protocols use this same guest contract.

Qwen execution is: `GET uploads?action=getPolicy&model=...` -> signed multipart
upload -> `POST services/audio/asr/transcription` -> `GET tasks/{task_id}` ->
download the result. Submission sets `X-DashScope-Async: enable` and
`X-DashScope-OssResourceResolve: enable`. Upload and submission share the same
model/account. The file is the last multipart field. Pending/running tasks are
polled every 3 seconds. Top-level success also requires successful file status.
No persistent task service, compatibility alias or automatic resubmission is added.

## Input And Limits

`SpeechToTextPayload.audio` contains caller-owned bytes and an explicit format.
Realtime requests omit it and continue sending audio through their stream.

- WAV, MP3 or FLAC, 1 byte to 6 MiB. Basic format signatures are checked locally;
  full codec validation is performed by the upstream service.
- The 6 MiB limit bounds buffered audio per request independently of vendor limits.
- Options JSON: at most 4096 bytes; unknown fields and unsupported formats fail.
- `timeout_ms`: 1–1800000, default 120000. Upload, polling and download share the
  deadline. Synchronous upstream bodies are limited to 1 MiB; Filetrans downloaded
  JSON is limited to 8 MiB. Final JSON also contains the joined text and identity.
- No guest-supplied paths or URLs are fetched. HTTP redirects are not followed.
  Dynamic upload/result destinations must be public HTTPS with pinned DNS, except
  the explicitly configured backend origin. API keys are never sent to OSS or
  result downloads. Upload limits also honor the returned upload policy.
  Audio bytes and upstream error bodies are not logged or archived by this path.
- Credentials use the existing resolver; a specified missing/disabled credential
  fails closed. Requests are not automatically retried.
  Once Filetrans submission starts, failures (including polling/download HTTP
  errors) set `retryable=false`: retrying the whole invocation could create a
  duplicate billable task. Pre-submission errors retain their original retryability.
- Closing a response cancels local HTTP/polling and wakes blocked readers.
  Background work observes termination notifications; synchronous readers retain a
  100 ms termination check. Execution teardown closes its registered descriptors
  and cancels tracked tasks, including reused WasmEdge scopes. Workers hold only a weak FD-table
  reference. None of these operations promises cancellation of a submitted cloud
  task or prevention of upstream charges. There is no cross-execution job recovery.
- A finished execution scope rejects new request/response allocations with
  `-ECANCELED`; only explicitly beginning another execution reopens admission.
- Temporary audio expires after 48 hours; upload-policy expiry is separate.
  Neither the temporary URL nor result download URL is exposed in final JSON.

## Hostcall ABI

Internally, ASR uses the operation-neutral runtime task scope and shared single-result
response storage. AiEngine/adapter invocation and external filter routing are asynchronous;
the engine does not spawn tasks. See [refactoring status](../../ai-async-invocation-proposal-en.md).

All pointers refer to guest linear memory. Returns are negative errno on ABI/input
failure, otherwise a request/response FD or byte count. `ctl` and `close` return
zero on success. The old `asr_transcribe` import is removed without an alias.

```c
int32_t asr_create(void);
int32_t asr_write(int32_t request_fd, int32_t audio_ptr, int32_t audio_len);
int32_t asr_ctl(int32_t request_fd, int32_t cmd,
                int32_t options_ptr, int32_t options_len_ptr);
int32_t asr_send(int32_t request_fd, int32_t flags);
int32_t asr_recv(int32_t response_fd, int32_t out_ptr, int32_t out_len_ptr);
int32_t asr_close(int32_t fd);
```

Options:

```json
{"format":"wav","backend":"my-file-asr","timeout_ms":60000}
```

`format` is required. `backend`, `model` and `timeout_ms` are optional. A configured
backend model takes precedence; the request model is used when it is not configured.
Routing explicitly requires HTTP and never falls back to realtime WebSocket ASR.
`ASR_CTL_SET_OPTIONS=1` replaces the complete option set; `options_len_ptr` points
to a `u32` byte length, matching existing control ABI conventions. `send` flags
must be zero. Optional Filetrans `parameters` accept `channel_id` (0/1),
`diarization_enabled` and `speaker_count` (2–100, requires diarization). Sync
adapters are excluded from routing when Filetrans parameters are present.

- Request FDs are writable until sent/full. Cumulative overflow returns `-EFBIG`.
  Invalid options/audio return `-EINVAL`; unsuccessful validation leaves the
  request editable. After sending, write/configure/send return `-EALREADY`.
- Closing a sent request does not cancel its response. Close both descriptors.
- Responses start pending. Generic `spear_fd_ctl` controls `O_NONBLOCK`:
  pending nonblocking recv returns `-EAGAIN`, otherwise recv waits.
- Completion sets `EPOLLIN`; errors set `EPOLLIN | EPOLLERR` and remain readable.
  Use the existing `spear_epoll_*` imports. Cached results remain readable.
- `asr_recv` uses `u32` capacity/required size. `-ENOSPC` reports required size;
  resizing and receiving again never repeats the paid request.
- Wrong/closed FDs return `-EBADF`. Generic close/close_all also cancel ASR work.

Success:

```json
{"text":"recognized speech","model":"gpt-transcribe","_backend":{"backend_name":"my-file-asr","provider_name":"my-gateway","api_profile":"asr_openai_http"}}
```

Silence may legitimately return an empty `text`. Missing/non-string final text is
an invalid upstream response, never a successful transcript. Runtime routing or
upstream failures are returned as an `error` JSON object without `text`. The
host boundary preserves canonical error codes and retryability, including routing,
timeout and credential errors.
Malformed caller input returns `-EINVAL` before the HTTP request.

## Rust SDK

The SDK exposes `create/configure/write/send/recv/close`, without a one-shot
blocking transcription helper. The caller owns both FDs and integrates the response
with its existing event loop. With an existing `epfd` and audio bytes, submit and
register without waiting for transcription:

```rust
use spear_wasm::{asr, constants::*, epoll_ctl};

let request = asr::create()?;
let submitted = (|| {
    asr::configure(
        request,
        r#"{"format":"wav","backend":"my-file-asr","timeout_ms":60000}"#,
    )?;
    asr::write(request, audio_bytes)?;
    asr::send(request)
})();
let request_closed = asr::close(request);
let response = submitted?;
if let Err(error) = request_closed {
    let _ = asr::close(response);
    return Err(error);
}
if let Err(error) = epoll_ctl(
    epfd, SPEAR_EPOLL_CTL_ADD, response.raw(), SPEAR_EPOLLIN | SPEAR_EPOLLERR,
) {
    let _ = asr::close(response);
    return Err(error);
}
// Store response in application state, then return to the event loop.
// 将 response 保存到应用状态，然后返回事件循环。
```

In the single-owner event handler, when `event` targets that response:

```rust
if event.fd == response.raw() && event.events & (SPEAR_EPOLLIN | SPEAR_EPOLLERR) != 0 {
    let received = asr::recv(response);
    let unregistered = epoll_ctl(epfd, SPEAR_EPOLL_CTL_DEL, response.raw(), 0);
    let closed = asr::close(response);
    // Release resources before propagating any read or cleanup error.
    // 在返回读取或清理错误前释放资源。
    let result_json = received?;
    unregistered?;
    closed?;
    // Inspect JSON error before consuming text.
    // 消费 text 前检查 JSON 中的 error。
}
```

Remove the finished response from application state. Cancellation, event-loop
failure and shutdown must also unregister and close any pending response FD.
The application owns the shared epoll FD and closes it when the loop ends.
`recv` retains bounded buffer resizing; it never resubmits the request.
Calling `recv` before readiness still blocks unless `O_NONBLOCK` is set.
C guests use the corresponding six `sp_asr_*` declarations.

## Configuration And Verification

Web Admin has separate **OpenAI File ASR** and **Qwen File ASR** templates.
Qwen's template and custom profile `asr_qwen_http` both select Filetrans.
Custom providers can select the same profiles. The normal chat editor default
does not change when new provider presets are added.

OpenAI file preflight checks model-list access without audio. Qwen Filetrans preflight
only obtains upload authorization; it uploads no audio and does not claim model
execution (`model_accessible=null`). Explicit `model_access` checks are rejected.
A successful preflight/Ready status is not proof of transcription.

```toml
[[spearlet.ai.backends]]
name = "qwen-filetrans"
provider_name = "qwen"
api_profile = "asr_qwen_http"
hosting = "remote"
base_url = "https://cn-beijing.maas.qianwenaiapi.com/api/v1"
model = "qwen-audio-3.0-asr-flash-filetrans"
credential_ref = "qwen-live"
ops = ["speech_to_text"]
transports = ["http"]
```

The credential reference must exist in the normal credential configuration.
Before the profile rename, the Filetrans path passed a real WAV upload/task/download through the host
API and returned nonempty final text. This does not certify long-file accuracy
or Docker/browser deployment acceptance.

```sh
cargo test --test file_asr_contract_tests --test file_asr_fd_tests --test qwen_asr_http_contract_tests
cargo test --lib file_transcription_abi
cargo test --no-default-features --features wasmedge --lib file_transcription_abi
SPEAR_RUN_LIVE_TESTS=1 cargo test --test file_asr_live_tests -- --nocapture --test-threads=1
```

Live tests require `OPENAI_API_KEY` and `DASHSCOPE_API_KEY`. Optional overrides:
`FILE_ASR_OPENAI_BASE_URL`, `FILE_ASR_OPENAI_MODEL`, `FILE_ASR_QWEN_BASE_URL`,
`FILE_ASR_QWEN_MODEL`. Explicitly requested live tests fail if credentials are
missing; normal runs do not contact paid services.

See the [support matrix](../../backend-support-matrix-en.md) and
[phase status](../../ai-backend-provider-model-design-en.md).
