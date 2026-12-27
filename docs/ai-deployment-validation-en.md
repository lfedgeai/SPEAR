# AI Deployment Validation

Date: 2026-12-15. [Chinese](ai-deployment-validation-zh.md).

## Isolation

The user freed disk space; about 87 GiB was available before building. Acceptance uses
Compose project `spear-acceptance-ayifhx`, images `spear-sms:acceptance-ayifhx` and
`spear-spearlet:acceptance-ayifhx`, separate volumes, and Web Admin port 28082.
The existing `spear-local` deployment is not upgraded or modified.

Both initial images built successfully from the working tree. The backend is Wasmi;
Spearlet uses `runtime_with_node`, without llama.cpp. This is not Docker WasmEdge or
local-model-controller acceptance. The Compose AI TLS skip-verify setting remains enabled;
these deployment results do not establish production TLS verification.

## Completed Checks

| Scope | Evidence |
|---|---|
| Embedded frontend builds | Web Admin and Web Console production builds passed inside the SMS image |
| Frontend regressions | Web Admin: 113 tests / 26 files; Web Console: 19 tests / 9 files; all passed |
| RustFS | Existing Compose smoke script passed upload, metadata/list, exact download, retain/release, pin protection and deletion |
| Credential persistence | Fake test credential created, present after isolated SMS restart, absent after deletion |
| Eager task deletion | A task without active instances disappeared from both detail and list after deletion |
| Browser | New SMS image serves the backend list and template picker; Qwen File ASR shows `qwen-audio-3.0-asr-flash-filetrans` and the native Beijing `/api/v1` URL, separately from realtime templates |
| Node registration | Newly built Spearlet registered online with the isolated SMS |

Credential persistence used the assertions from the existing Compose E2E script in a
temporary runner, without invoking its rebuild step while the image build was active.
No real API key was printed or stored in the temporary configuration files.

## Real Providers

All five opt-in tests ran without skipping, using the current host/adapter implementation:

| Test path | Result |
|---|---|
| OpenAI chat, `gpt-4o-mini` | Exact expected `pong` response |
| OpenAI file ASR, `gpt-4o-mini-transcribe` | Non-empty final transcript |
| Qwen file ASR, `qwen-audio-3.0-asr-flash-filetrans` | Temporary upload, submission, polling and result download; non-empty final transcript |
| OpenAI realtime ASR | Real TTS input and non-empty transcription; the test accepts accumulated deltas or a completed transcript |
| Qwen realtime ASR | Fixture transcript and `session.finished` |

These are host-side live tests, not container guest execution. Commands and default
synchronous semantics are recorded in the [async implementation status](ai-async-invocation-proposal-en.md).

## Deployment Defect

The first remote assignment did not become ready. Its status was
`backend hosting must be local or remote`, although the record was remote.
The domain-to-protobuf converter hardcoded runtime `BackendSpec.hosting` to zero.

The fix passes the record's typed hosting explicitly into the spec conversion, mapping
remote/local to the distinct runtime enum variants. It adds neither duplicate persisted
state nor a runtime fallback. The strengthened roundtrip test first failed with actual
`0` versus expected `1`; after the fix the complete library suites passed 860 Wasmi and
848 WasmEdge tests. The control-plane HTTP/preflight integration suites passed 20 tests
(12 model-admin and 8 preflight cases). None were skipped.
See [hosting projection](ai-backend-unified-control-plane-design-en.md#runtime-hosting-projection).

## Deployment Recheck

The corrected SMS image was rebuilt and replaced only the isolated SMS container.
The original failed backend recovered to `ready` without editing its record or placement.
The five profiles below then passed assignment, operation/transport reporting and real
preflight through SMS to Spearlet:

| Profile | Preflight evidence |
|---|---|
| `chat_http` | OpenAI models endpoint: authentication and model access |
| `asr_openai_http` | OpenAI transcription model access, without submitting audio |
| `asr_qwen_http` | Temporary-upload authorization; no claim of model execution from this check |
| `rt_asr_openai_ws` | Real WebSocket session configuration acknowledged |
| `rt_asr_qwen_ws` | Real WebSocket session configuration acknowledged |

The unchanged `examples/guests/prebuilt/chat_completion.wasm` was uploaded through the object API,
registered as a task and invoked synchronously. Archived output contained a non-empty
real model response, and task deletion converged to absence. The first temporary runner
attempt invoked before asynchronous instance materialization completed; the corrected
runner waits for an active instance. No runtime scheduling behavior was changed.

The browser displayed all six acceptance records as `ready` (five profiles plus the
original recovery record). RustFS and credential restart persistence were rerun on the
corrected SMS image and passed.

## Cleanup And Limits

The three acceptance containers, project network and three data volumes were removed.
Image tags are retained for reuse; the existing four-container local deployment remains
untouched. No global image or build-cache pruning was performed.

Container guest verification covers synchronous chat, not file/realtime transcription
inside a guest. File/realtime transcription has separate real host-side evidence above.
Browser checks cover the backend list, status and template flow, not a complete voice UI
or responsive-layout audit. Docker WasmEdge, local model controllers, production TLS and
the independent guest/SDK tool-loop migration remain outside this acceptance scope.
