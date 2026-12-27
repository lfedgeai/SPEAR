# AI Backend Provider Model Design

## Implemented Identity And Protocol Separation

`ProviderName` is an open string value object, not an enum or a vendor registry.
Its grammar is `[a-z0-9][a-z0-9._-]*` after trimming. Case is not silently
rewritten. The configured identity is preserved in storage, assignments,
runtime assembly, reports and admin projections. Every backend must supply it;
profiles never infer a vendor.

`ApiProfile` selects an implemented wire protocol. The provider enum,
vendor/profile whitelist, `CanonicalBackendKind` alias and `BACKEND_FAMILY_*`
aliases have been removed. `LocalRuntimeKind` selects managed controllers from
the validated profile, not from a brand name.

The llama.cpp supervisor returns only a ready endpoint. Assignment materialization
copies the original spec and changes only the endpoint and placement overrides;
it never manufactures a vendor or rewrites the profile to `chat_http`.
Local llama.cpp/vLLM profiles reuse the chat HTTP adapter once an endpoint exists.
Declarations without an endpoint cannot be assembled into invokable adapters.
vLLM supports existing external endpoints; managed process orchestration remains
unimplemented. Persistence rejects missing vLLM endpoints and unsupported modes.
Assignment probes connectivity and model access before registering the endpoint
as Ready; an unreachable endpoint or missing model produces Error.

### Shared Domain Types

`BackendHosting`, `BackendDesiredState`, `BackendManagementMode`, and
`BackendOrigin` are defined once in
[ai_backend_lifecycle.rs](../src/ai_backend_lifecycle.rs), exported through
[ai_backend_types.rs](../src/ai_backend_types.rs), and reused by SMS and Spearlet.
[ai_backend_proto.rs](../src/ai_backend_proto.rs) owns wire conversions. The old
backend `Canonical*` names and duplicate SMS `*Model` enums are removed without aliases.
Inference IR types such as `AiRequest`, `AiResponse`
and `CanonicalError` retain their names because they represent normalized adapter IR.

Lifecycle parsers return errors for invalid explicit values. Management mode
accepts only `sms_remote` or `sms_local`, not the old `remote`/`local` aliases.
Only an absent config origin defaults to `static_config`; invalid origins remain
unspecified in diagnostic reports and cannot enter runtime assembly. Unknown or
unspecified protobuf lifecycle values fail conversion. Admin parses identity once,
builds domain values directly, and rejects non-object metadata before exposing typed views.

Examples accepted by the same core model:

| provider_name | api_profile | operations | transports |
| --- | --- | --- | --- |
| qwen | chat_http | chat_completions | http |
| qwen | rt_asr_qwen_ws | speech_to_text | websocket |
| my-company-gateway | chat_http | chat_completions | http |
| my-company-asr-proxy | rt_asr_qwen_ws | speech_to_text | websocket |

Adding a vendor that implements an existing protocol requires configuration
only. Templates are optional conveniences, not admission rules. A new protocol
still requires an adapter/profile implementation; a new managed runtime requires
a controller implementation.
DeepSeek and TokenRhythm presets carry `deepseek` and `tokenrhythm` identities
while reusing `chat_http`; neither requires a new provider enum variant.

### Boundary Contract

- Identity and profile occur on the backend as `provider_name` and `api_profile`.
- Remote connection settings use `remote.config`, with `base_url`,
  `credential_ref`, `operations`, `features`, and `transports`. There is no nested
  vendor discriminator or brand-specific configuration enum.
- Local structured settings use `local.runtime` plus `local.config`.
- Local model preflight selects `runtime`; remote preflight carries
  `provider_name` and `api_profile`.
- Remote preflight responses share one `result` object containing the unchanged
  identity/profile, phase, optional error/status fields, checks, `auth_valid` and
  `model_accessible`. No provider-tagged outcome enum is needed.
- No old request aliases or dual-read/write compatibility path is provided.
- Shared `BackendSpec`, static `AiBackendConfig`, typed views and router debug
  snapshots now use `api_profile/provider_name`. Router filter `Candidate` uses
  `api_profile`; no old field aliases are accepted by static config.
- Protobuf field numbers remain unchanged, but source/JSON names have changed.
  Regenerate clients and update TOML files; mixed-version compatibility is not provided.
- Frontend profiles/presets live in `backendProfiles.ts`; local controller
  selection lives in `local_models/runtime.rs`. Assignment uses `LocalRuntimeKind`
  directly instead of a duplicate selector enum. `KIND_*` aliases are removed.
- Credential-source `kind = "env"` and protobuf Value `kind` are unrelated and unchanged.
- Response `_backend`, semantic/transport/error captures and Rust SDK
  `BackendDebugView` use `provider_name/api_profile`, without legacy aliases.
  The previous `adapter_kind` value came from the configured profile, not the
  internal adapter enum. Shared HTTP adapters retain `llamacpp`/`vllm` profiles;
  stub responses now retain their configured vendor rather than inventing `stub`.
  Capture layers share one metadata projection; structured adapter errors are no
  longer overwritten by generic host error artifacts.
  See the [chat hostcall contract](api/spear-hostcall/chat-completion-en.md).

The [configuration guide](llm-backends-configuration-en.md) contains current
examples. Identity contract tests cover new-key serialization, old-key rejection,
protobuf roundtrips, maintained config validity, debug snapshots and filter candidates.

### Verification Evidence

The shared profile capability check rejects empty, unknown or incompatible
operations/transports rather than filtering unknown entries. Chat profiles
accept `chat_completions/http`; realtime profiles accept
`speech_to_text/websocket`; the testing stub also supports `memory`.
Assignment record/spec identity must match. Hosting constraints remain explicit.

Static `BackendInfo` availability means configuration and adapter assembly are
valid, not that a network endpoint or audio transcription has been tested.
Remote assignment/preflight additionally performs protocol-specific probes:

- Chat HTTP: bearer-authenticated model-list access.
- Filetrans HTTP: upload authorization only; no audio upload or model-execution claim.
- Ollama HTTP: native model-list access.
- Realtime ASR: reuse the adapter's URL, headers and session initialization;
  require WebSocket upgrade and session-update acknowledgement. No audio is
  sent. Session acceptance is not an end-to-end transcription quality test.

WebSocket probes have a 15-second total timeout and 64 KiB frame/message limits.
Unknown profiles/checks fail explicitly. HTTP model lists cannot verify an ASR
WebSocket session. Real vendor credentials/endpoints are not exercised by local
mock-server tests.

The editor applies the same operation/transport constraints, accepts custom
provider identities and preserves them when hosting changes.
Guided and custom editors share capability validation. The old HTTP file-ASR
templates were removed because no adapter implemented that path. Dedicated
`asr_openai_http` / `asr_qwen_http` templates now provide file transcription.
The generic compatible
gateway template requires its own provider identity and does not assume tool support.
The vLLM template requires an existing endpoint and emits `mode=external_endpoint`.
Its network/model check runs during assignment reconciliation, not the llama.cpp
create-time model-source preflight.

### Regression Status

- Backend frontend suite: 53 tests passed; application TypeScript check passed.
- Filetrans integration run: 40 passed (8 file HTTP contracts, 6 FD lifecycle,
  6 Filetrans workflow, 12 Admin model API and 8 Admin preflight tests).
  Coverage includes concurrent execution cleanup and blocking reads, plus the
  non-retryable boundary once a billable Filetrans submission starts.
  After profile cleanup, contracts also verify `asr_qwen_http` response identity,
  rejection of the removed long name, and no fallback to audio chat.
  The earlier registry/router-filter/llama.cpp acceptance run remains historical evidence.
- Response-identity follow-up: two additional integration tests cover custom
  provider identity across chat HTTP, llama.cpp, vLLM, vLLM-compatible, Ollama and
  stub text/tool responses; the six existing identity contracts also pass.
  Rust SDK tests: 36 passed (12 core and 24 helper). Hostcall assertions additionally check guest,
  semantic, transport and error fields and prevent duplicate error-artifact writes.
- `cargo check --lib --tests` passed, including migrated live-test call sites.
- Actual file-ASR WASM ABI execution passed on both Wasmi and WasmEdge, including
  oversized input, buffer resizing, cached response and closed-FD behavior.
  WasmEdge library and the Rust SDK `wasm32-wasip1` target compile successfully.
- Serial Rust library suite (`--test-threads=1`): 841 passed, one existing task-deletion
  status test failed (`test_deleting_task_preserves_status_on_runtime_updates`).
  The default parallel run had 800 passes and 42 failures, mostly from credential
  tests racing over process-global `SMS_CREDENTIAL_MASTER_KEY`. Neither issue is
  fixed; serial execution is diagnostic evidence, not a claim that the default suite passes.
- Live Filetrans before the profile rename: `qwen_filetrans_temporary_upload_completes` passed using
  `qwen-audio-3.0-asr-flash-filetrans` and the Beijing native endpoint; temporary
  upload, submit, polling and download returned nonempty text through the new FD API.
- Earlier live synchronous file transcription: both OpenAI and Qwen passed
  `SPEAR_RUN_LIVE_TESTS=1 cargo test --test file_asr_live_tests -- --nocapture --test-threads=1`,
  sending the existing PCM fixture wrapped as WAV through the host API and requiring
  non-empty final text. Model-list preflight alone is not this acceptance.
  The synchronous Qwen adapter has since been removed; its result is historical
  evidence only, not a currently supported protocol.
- Earlier realtime OpenAI and Qwen audio transcription: both profile tests passed with
  `SPEAR_RUN_LIVE_TESTS=1 cargo test --test realtime_asr_live_tests -- --nocapture --test-threads=1`.
  Both sent the existing PCM fixture and required a final transcription event.
  Explicit live opt-in fails on missing configuration/credentials; partial text
  alone is not success. This verifies the configured endpoints and models, not
  every vendor deployment or transcription accuracy.
- Docker testcontainers and real managed vLLM process launch were not verified;
  the latter is not implemented.
- Browser checks confirmed the supported template list, required vLLM endpoint,
  required custom gateway identity, and the File ASR category/Qwen Filetrans
  model and native-endpoint defaults.
  Backend data APIs were unavailable in the
  dev page, so no browser-based create/persist verification is claimed.

## Summary

This document proposes a small but durable model for AI backend configuration that separates:

- vendor identity, such as `qwen` or `openai`
- capability, such as `chat_completions` or `speech_to_text`
- transport, such as `http` or `websocket`
- API profile, which is the protocol shape the runtime actually knows how to speak

The core recommendation is:

- keep `provider_name` as a stable string at the boundary and a validated value object internally
- validate `operations` and `transports` against the selected profile
- introduce one internal `api_profile` enum for runtime dispatch
- stop using vendor identity as the main dispatch key

This avoids over-engineering while fixing the current structural mismatch where `Qwen` is both:

- an OpenAI-compatible chat provider for some workloads
- a distinct realtime ASR provider with its own websocket protocol

## Current Problem

The previous implementation mixed multiple concerns into `provider_family` and `backend kind`.

Examples from the current code:

- The removed `CanonicalBackendProvider` enum enumerated brands.
- The profile type now lives in [../src/ai_backend_types.rs](../src/ai_backend_types.rs).
- Both `chat_http` and `rt_asr_qwen_ws` can serve any valid provider identity.
- Typed config and Admin now share protocol-neutral remote settings.

The important observation is that `Qwen` is not only a vendor label. It spans multiple API shapes:

- OpenAI-compatible chat HTTP
- Qwen-specific realtime ASR websocket

That means a single field such as `provider_family` cannot cleanly answer all of these questions:

- Which vendor is this backend for
- Which capability does it provide
- Which transport does it require
- Which protocol adapter should runtime use

## Design Goals

- Keep the model small and maintainable.
- Avoid a new enum branch every time a new OpenAI-compatible vendor appears.
- Preserve strong typing for code paths that really need `match`.
- Make Qwen chat and Qwen realtime ASR both fit naturally.
- Keep existing runtime adapters mostly intact.
- Avoid introducing a plugin system or a large registry framework.

## Non-Goals

- No fully dynamic protocol plugin loader.
- No generic schema engine for arbitrary vendor payloads.
- No attempt to unify all providers into one giant free-form JSON blob.

## Recommended Model

### 1. Provider Identity

Use `provider_name: String` at the write and read boundaries.

Examples:

- `openai`
- `qwen`
- `ollama`
- `vllm`
- `my-company-gateway`

This field answers only one question:

- who the backend belongs to from a product and operations perspective

It should not be the main runtime dispatch key.

### 2. Capability Set

Use a small enum set for what the backend provides.

Examples:

- `chat_completion`
- `speech_to_text`
- `text_to_speech`
- `embedding`

This field answers:

- what the backend can do

For the current scope, only a small number of values is needed.

### 3. Transport Set

Use a small enum set for how the backend is accessed.

Examples:

- `http`
- `websocket`
- `webrtc`

This field answers:

- how the caller reaches the backend

### 4. API Profile

Introduce one internal enum that represents the wire protocol and request-response shape the runtime knows how to execute.

Implemented remote profile identifiers:

- `chat_http`
- `rt_asr_openai_ws`
- `rt_asr_qwen_ws`
- `ollama_chat`

This field answers:

- which runtime adapter implementation should be used

This is the field that should remain strongly typed and enum-based, because code must branch on it.

## Why This Model Fits Qwen

With this split, Qwen no longer needs to be forced into one global family concept.

### Qwen chat

- `provider_name = "qwen"`
- `operations = ["chat_completions"]`
- `transports = ["http"]`
- `api_profile = chat_http`

This means:

- the vendor is Qwen
- the capability is chat
- the transport is HTTP
- the protocol shape is OpenAI-compatible chat completions

### Qwen realtime ASR

- `provider_name = "qwen"`
- `operations = ["speech_to_text"]`
- `transports = ["websocket"]`
- `api_profile = rt_asr_qwen_ws`

This means:

- the vendor is still Qwen
- the capability is realtime ASR
- the transport is websocket
- the protocol shape is Qwen realtime ASR

This cleanly explains why Qwen can be both:

- OpenAI-compatible for one capability
- non-OpenAI-compatible for another capability

## Current Implementation Status

The current control-plane implementation now follows this split more consistently:

- Rust admin read and write DTOs expose `provider_name` and `api_profile` instead of the older `provider` and `backend_kind` pair.
- Every valid provider name is accepted independently of brand.
- Web Admin editor, detail pages, guided templates, and template strategies now use `provider_name` and `api_profile` as their UI-facing fields.
- Structured `remote.config` is shared across remote profiles; the backend carries the sole provider identity.
- Web Admin model and backend detail views now render `api_profile` directly, so the UI matches the new control-plane boundary model.

This keeps the brand identity visible at the boundary while still letting runtime dispatch remain centered on protocol shape.

## Why `provider_name` Should Be a String

For boundary models, `provider_name` should be a canonical string, not a required enum.

Benefits:

- new OpenAI-compatible vendors do not force a Rust enum change everywhere
- admin UI can create templates for new vendors without runtime redesign
- unknown vendors can still be stored, displayed, and validated at a generic level

This is common practice in systems where vendor identity is product metadata rather than code dispatch.

However, not everything should become a string.

## What Should Stay Typed

The following should remain small enums:

- `capability`
- `transport`
- `api_profile`

These are true behavioral axes that the runtime must `match` on.

If a new vendor reuses an existing API profile, no new runtime enum is needed.

If a vendor introduces a genuinely new wire protocol, then adding one new `api_profile` enum branch is correct and expected.

That is not an anti-pattern. It is the right place for explicit branching.

## Best-Practice Interpretation

Industry systems usually separate:

- vendor metadata
- capability metadata
- transport
- protocol adapter

The key best-practice idea is:

- dispatch on protocol shape, not on brand name

Brand name is useful for:

- templates
- defaults
- docs
- credential routing
- analytics

Protocol profile is useful for:

- request encoding
- response decoding
- realtime event handling
- transport-specific validation

## Recommended Minimal Data Shape

At the admin and config boundary:

```text
provider_name: string
capabilities: Capability[]
transports: Transport[]
api_profile: ApiProfile
endpoint:
  base_url: string
  model: string
  credential_ref?: string
```

Optional provider metadata can stay lightweight:

```text
provider_display_name?: string
provider_docs_slug?: string
```

No large registry is required for this first step.

## Recommended Changes In This Repository

### A. Replace boundary-facing `provider_family` with `provider_name`

At the admin write and read model level:

- rename the conceptual meaning from vendor family to vendor identity
- remove the old input contract without compatibility aliases

This change should happen in:

- admin DTOs
- typed config views
- web-admin form payloads

### B. Introduce `api_profile`

Use a strongly typed enum internally for runtime dispatch.

This should replace the current implicit mixing between:

- provider
- backend kind
- protocol family

The runtime should branch mainly on `api_profile`.

### C. Keep `capabilities` and `transports` explicit

Do not infer everything from `provider_name`.

For example:

- `provider_name = qwen` does not imply `speech_to_text`
- `provider_name = qwen` does not imply `websocket`

Those must be explicit in the backend model.

### D. Keep `backend kind` only if it still adds value

If `backend kind` is simply duplicating `api_profile`, merge them.

If it still carries internal adapter-family meaning beyond the boundary model, keep it internal only.

The important part is to stop making vendor identity and adapter identity fight each other.

## Execution Status And Next Phases

### Current Status

At the current code state, the first high-value layer of this model is already in place:

- the Web Admin create/edit path already uses `provider_name + api_profile`
- provider identity is open, with no vendor enum or `UnknownProvider` case
- backend templates, form defaults, detail views, and preflight result rendering are mostly aligned to the new semantics
- Web Admin profile helpers and preset modules no longer use backend-family naming
- the SMS -> Spearlet preflight wire contract and contract tests now use `provider_name / api_profile`
- SMS records/read models and shared runtime/config fields use `provider_name / api_profile`
- Spearlet remote preflight dispatches on API profile and preserves provider identity in reports
- node-side `BackendInfo` reporting includes typed-config and runtime-assembly verification
- assembly and assignments share profile/operation/transport verification, while record/spec identities must agree; brand/profile combinations are not restricted

This does not mean the full AI backend provider model migration is finished yet. The remaining work is mostly about:

- live vendor session/audio verification and explicit vLLM lifecycle scope
- remaining product support-matrix verification, rather than more compatibility aliases

### Phase 1: Boundary Model Convergence

Goal:

- establish `provider_name + api_profile + capabilities + transports` as the new boundary model

Scope:

- keep the existing runtime adapters
- introduce `provider_name` in admin DTOs, typed config views, and Web Admin payloads
- introduce `api_profile` in the boundary model
- use `ApiProfile` without a legacy type alias
- accept Qwen and custom identities through the same value object

Done when:

- Web Admin create/edit requests no longer depend on `provider_family`
- admin read/write DTOs use `provider_name / api_profile` as the primary semantics
- `Qwen chat` and `Qwen realtime ASR` are expressible in the new boundary model

Status:

- complete

### Phase 2: UI And Naming Convergence

Goal:

- align the full user-visible Web Admin path and naming system with the new model

Scope:

- migrate the editor, templates, list pages, and detail pages to `provider_name / api_profile`
- rename helpers, constants, defaults tables, and tests that still leak `provider family / backend family`
- update user-facing support-matrix and preflight docs to the new terminology

Done when:

- Web Admin pages no longer translate new fields back into old concepts
- new code stops introducing `provider_family / backend_kind / backend family`
- focused frontend tests and type-checks stay green

Status:

- complete

### Phase 3: Preflight Internal Contract Unification

Goal:

- make SMS -> Spearlet preflight requests and responses consistently use `provider_name / api_profile`

Scope:

- move `/internal/ai/local-models/preflight` to `runtime`
- move `/internal/ai/backends/preflight` to `provider_name + api_profile`
- use a shared result structure carrying identity/profile as data
- add real contract tests that assert the exact JSON sent from SMS to Spearlet

Done when:

- node-side handlers no longer parse `provider / backend_kind`
- contract tests prevent legacy fields from reappearing
- create-time preflight semantics are identical across SMS and Spearlet

Status:

- complete for the local mock-tested contract and protocol probes; live vendor testing remains in Phase 5

### Phase 4: Control Plane Core Model Convergence

Goal:

- stop leaving the SMS domain / proto / read model on old terminology for the long term

Scope:

- migrate the core field semantics of `AiBackendRecord`, `AiBackendSpec`, and `AiModelView`
- converge validator, proto conversion, repository, and service code away from `provider / backend_kind`
- keep the removed `CanonicalBackendKind` and legacy family aliases absent
- move AI backend list / AI model view query filters to `provider_name`
- use canonical fields in `BackendSpec`, static config, debug snapshots and filter candidates
- make `BackendInfo` status reporting follow the new model verification instead of depending only on credential presence
- verify runtime eligibility before assignment preflight / reconcile, instead of discovering model mismatches only after deeper runtime steps
- merge backend lifecycle types across SMS and Spearlet; keep wire conversion separate
- remove redundant Admin identity parsing and invalid-origin fallback
- converge response metadata, debug captures and Rust SDK field names, preserving
  configured identity when different profiles share the HTTP implementation

Done when:

- `provider_name / api_profile` becomes the canonical terminology inside and outside the control plane
- remove old field names rather than add compatibility layers
- AI Models read model semantics match backend read model semantics

Status:

- complete: core fields, shared lifecycle types and boundary conversions are unified
  without old-name aliases. The earlier field-only completion claim did not cover
  the duplicate domain types; this phase now includes their removal.

### Phase 5: Capability Closure And Documentation Finish

Goal:

- finish the model migration as a product/runtime closure, not just as a rename exercise

Scope:

- retain vLLM external-endpoint support; explicitly report managed process orchestration as unimplemented
- add Web Admin API contract tests, AI Models wire tests, and preflight contract tests
- remove unsupported HTTP ASR templates and require an identity for generic gateways
- require vLLM network/model verification before Ready; reject unsupported process launch
- run real OpenAI/Qwen fixture-audio tests and require final transcription events
- update bilingual docs so they clearly distinguish completed phases from in-progress migration work

Done when:

- the new model forms a closed loop across input, storage, runtime preflight, read models, frontend consumption, tests, and docs
- documentation no longer describes unfinished work as if it were complete
- future providers can be added cleanly through `provider_name + api_profile + capabilities + transports`

Status:

- complete for the implemented protocol scope and realtime fixture-audio checks,
  not for all speech capabilities or deployment acceptance. Synchronous file ASR is
  implemented in Phase 6; Docker/browser lifecycle acceptance remains Phase 7.
  The outstanding task-deletion regression prevents a full-suite green claim.

### Phase 6: Non-Realtime ASR

Status: bounded file ASR implemented with a unified FD lifecycle. OpenAI multipart
and Qwen Filetrans have live transcription evidence; deployment
acceptance remains separate in Phase 7.

Implemented:

1. Separate `asr_openai_http` and `asr_qwen_http` protocols.
   The Qwen File ASR template uses `qwen-audio-3.0-asr-flash-filetrans`,
   native `/api/v1`, automatic temporary upload, job polling and result download.
   `asr_qwen_http` exclusively selects Filetrans; the synchronous Qwen audio-chat
   implementation and the former long profile name are removed without aliases.
   There is no model-dependent protocol switch.
2. Optional `SpeechToTextPayload.audio`: caller-owned WAV/MP3/FLAC bytes, at most
   6 MiB. Realtime payloads omit it. No host paths, arbitrary URLs or object
   references are fetched.
3. A 120-second default/30-minute maximum end-to-end deadline, 1 MiB synchronous
   response/8 MiB Filetrans download limits, no redirects or automatic retries.
   External resource URLs use public HTTPS and pinned DNS; no API key forwarding.
4. `asr_create/write/ctl/send/recv/close`, separate request/response FDs, epoll
   readiness, canonical errors, both engine bindings and Rust/C SDKs. The old
   `asr_transcribe` import is removed. Buffer resizing never resubmits work.
   The Rust SDK exposes explicit FD operations only; the one-shot blocking helper
   is removed. Applications own response readiness, cancellation and cleanup.
5. Response close and execution cleanup cancel local work; reused WasmEdge scopes
   clean up ASR descriptors. Vendor job cancellation is not implied.
6. Filetrans preflight verifies only upload authorization, never transcription
   or model execution. A real WAV completed upload, job execution and download
   through the host API with the specified Qwen model.

Remaining boundaries: input remains capped at 6 MiB despite the vendor's larger
file limits; no durable job recovery, cloud cancellation, URL/object inputs or
automatic artifact archival. Filetrans returns structured timestamps/speaker data;
live accuracy/diarization quality and long-file behavior are not certified.
See the [file-ASR contract](api/spear-hostcall/file-asr-en.md) for usage and verification.

Done when: a caller supplies an audio file through the supported input path,
receives a non-empty final transcript, and invalid audio, credential failures,
timeouts and unsupported capability combinations have explicit tested outcomes.
Session establishment or model-list access alone is not file-ASR acceptance.

### Phase 7: Deployment And Regression Acceptance

Status: pending.

- Run Docker and connected-browser creation, placement, Ready, invocation,
  disable and deletion as one lifecycle; confirm state and runtime registration.
- Verify existing vLLM endpoint access in a real deployment. Managed vLLM process
  launch is a separate, deferred feature, not a migration prerequisite.
- Diagnose and resolve `test_deleting_task_preserves_status_on_runtime_updates`
  separately without skipping it or weakening its lifecycle assertions.
- Isolate credential-test environment mutations so the default parallel suite
  does not race over `SMS_CREDENTIAL_MASTER_KEY`.
- Record test environment, supported profiles and remaining failures in this
  document. Do not equate mocked integration tests with deployment acceptance.

## What This Means For Qwen ASR

For the currently implemented Qwen realtime ASR path:

1. Treat Qwen as a normal vendor identity with `provider_name = "qwen"`.
2. Select the implemented `api_profile = rt_asr_qwen_ws`.
3. Declare `operations = ["speech_to_text"]`.
4. Keep `transports = ["websocket"]`.
5. Reuse OpenAI-compatible chat logic only for Qwen chat backends that explicitly select the OpenAI chat profile.

This is cleaner than forcing all Qwen behavior behind one provider-family interpretation.
Non-realtime Qwen ASR uses native Filetrans through `asr_qwen_http` in Phase 6,
not `rt_asr_qwen_ws`.

## Why This Is Not Over-Engineering

This proposal does not introduce:

- provider plugins
- schema interpreters
- code generation
- dynamic protocol loaders

It only separates four concerns that are already present in the current product:

- vendor identity
- capability
- transport
- protocol adapter

That is the smallest model that correctly explains current reality.

## Suggested Naming

Recommended names:

- `provider_name`
- `capabilities`
- `transports`
- `api_profile`

Avoid using `provider_family` as the main product concept, because it currently conflates vendor identity with protocol behavior.

## Decision

Adopt this model:

- `provider_name` as string
- `capabilities` as enum set
- `transports` as enum set
- `api_profile` as enum

Use `api_profile` for runtime dispatch.
Use `provider_name` for templates, defaults, docs, and vendor identity.

This gives a clean path for:

- Qwen chat over OpenAI-compatible HTTP
- Qwen realtime ASR over Qwen websocket
- future vendors that reuse an existing profile
- future vendors that require a genuinely new protocol
