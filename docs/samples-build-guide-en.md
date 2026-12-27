# Building WASM guest examples

Run `make guest-examples` (or `make samples`) for a local build. To try a guest without building it, use the [shipped binaries](../examples/guests/prebuilt/). `make check-guest-prebuilt` rebuilds and compares bytes; differences can also reflect compiler versions or embedded paths. Only `make refresh-guest-prebuilt` copies the build into the shipped set. Use default build settings when checking or refreshing the complete set.

## Layout
- Source: `examples/guests/c/hello.c`
- Source: `examples/guests/c/chat_completion.c` (Chat Completions sample)
- Source: `examples/guests/c/user_stream_echo.c` (bidirectional user stream echo)
- Source: `examples/guests/c/user_stream_voice_chat.c` (Console press-and-hold: voice → transcription → chat sample)
- Source: `examples/guests/c/user_stream_live_caption.c` (Console voice uplink → RTASR incremental transcript sample)
- Source: `examples/guests/js/chat_completion/src/main.rs` (Boa JS runner compiled to WASM; runs `entry.mjs` → Chat Completion)
- Source: `examples/guests/js/chat_completion_tool_sum/src/main.rs` (Boa JS runner compiled to WASM; runs `entry.mjs` → Tool calling)
- Source: `examples/guests/js/router_filter_keyword/src/main.rs` (Boa JS runner compiled to WASM; runs `entry.mjs` → Router keyword filter)
- Source: `examples/guests/js/user_stream_echo/src/main.rs` (Boa JS runner compiled to WASM; runs `entry.mjs` → bidirectional user stream echo)
- Source: `examples/guests/js/user_stream_chat_completion/src/main.rs` (Boa JS runner compiled to WASM; runs `entry.mjs` → user input over user stream → Chat Completion)
- Source: `examples/guests/js/user_stream_live_caption/src/main.rs` (Boa JS runner compiled to WASM; runs `entry.mjs` → voice uplink → RTASR live captions)
- Source: `examples/guests/js/user_stream_voice_chat/src/main.rs` (Boa JS runner compiled to WASM; runs `entry.mjs` → voice uplink → RTASR transcript → Chat Completion)
- Source: `examples/guests/rust/user_stream_chat_completion/src/main.rs` (Rust guest SDK compiled to WASM; runs a modular epoll-driven interactive text chat state machine with bounded multi-turn transcript replay)
- Source: `examples/guests/rust/user_stream_live_caption/src/main.rs` (Rust guest SDK compiled to WASM; runs a modular epoll-driven live-caption state machine)
- Source: `examples/guests/rust/user_stream_voice_chat/src/main.rs` (Rust guest SDK compiled to WASM; runs a modular epoll-driven voice-chat state machine)
- Shared SDK helper crate: `sdk/rust/crates/spear-wasm-helper/src/lib.rs` (reusable Rust-first sample helpers for user-stream state, SSF parsing, RTASR event parsing, and the base RTASR session skeleton)
- Source: `examples/guests/c/mic_rtasr.c` (realtime mic → realtime ASR)
- Output: `target/guest-examples/hello.wasm`
  - WASM-JS outputs: `target/guest-examples/js/js-*.wasm`
  - WASM-Rust outputs: `target/guest-examples/rust/*.wasm`

## mic_rtasr prerequisites

- Host binaries must enable `mic-device` (otherwise `source=device` fails)
- Host must configure a realtime ASR backend (e.g. `rt_asr_openai_ws`) plus its API key
- Default backend name is `openai-realtime-asr` (override at build time via `-DSP_RTASR_BACKEND=\"...\"`)

Note: the `mic_rtasr` sample uses `server_vad` segmentation by default (silence-based).

Suggested setup:

- Spearlet config example: `config/spearlet/config.toml` (includes a realtime ASR backend example)
- Set env before running: `OPENAI_REALTIME_API_KEY`

How to run: after building `target/guest-examples/mic_rtasr.wasm`, upload it as a WASM executable and run it as a task (see `docs/api-usage-guide-en.md` for the upload/task workflow).

## chat_completion sample

- Uses `SP_MODEL` (default `gpt-4o-mini`) as the request model
- Optional: define `SP_ROUTE_OLLAMA_GEMMA3` at build time to switch the model to `SP_OLLAMA_GEMMA3_MODEL` (default `gemma3:1b`)
- Response JSON includes `_spear.backend` (selected backend name) and `_spear.model` (request model); the sample prints `debug_backend=...`

## Build
- Run: `make guest-examples`
- Compiler priority:
  - Prefer `zig`: `zig cc -target wasm32-wasi`
  - Fallback `clang`: requires `WASI_SYSROOT` pointing to WASI SDK sysroot

WASM-JS samples:
- Built by `cargo build --release --target wasm32-wasip1`
- Controlled by Makefile vars:
  - `BUILD_JS_SAMPLES=0` to skip WASM-JS samples
  - `JS_SAMPLES="chat_completion chat_completion_tool_sum router_filter_keyword user_stream_echo user_stream_chat_completion user_stream_live_caption user_stream_voice_chat"` to select which samples to build
  - `JS_WASM_PREFIX="js-"` to set the WASM-JS output filename prefix (default `js-`)

WASM-Rust samples:
- Built by `cargo build --release --target wasm32-wasip1`
- Rust chat-oriented samples now reuse `spear-wasm-helper::chat_response` so user-visible reply extraction and future `tool_calls` access stay consistent across samples
- Controlled by Makefile vars:
  - `BUILD_RUST_SAMPLES=0` to skip WASM-Rust samples
  - `RUST_SAMPLES="user_stream_chat_completion user_stream_live_caption user_stream_voice_chat"` to select which Rust-first samples to build
  - `SAMPLES_RUST_DIR="examples/guests/rust"` to point to the Rust-first sample root

## clang usage
- Environment: `WASI_SYSROOT=/opt/wasi-sdk/share/wasi-sysroot` (adjust as needed)
- Command uses: `clang --target=wasm32-wasi --sysroot=$(WASI_SYSROOT)`
- Without SDK or sysroot, command fails; install `zig` or set `WASI_SYSROOT`

## Important changes
- `make guest-examples` builds WASM-C, WASM-JS, and WASM-Rust samples and writes artifacts under `target/guest-examples/`

## Voice user-stream behavior
- `stream_id=1` is the text stream for transcript output, committed text input, and model replies.
- `stream_id=2` is the voice uplink stream; the runtime expects CTRL(OPEN) before DATA/COMMIT.
- Press-and-hold flows send `utterance_begin`, stream PCM16LE DATA, and send voice COMMIT on release.
- The live-caption and voice-chat samples accept both `input_audio_transcription.*` and `conversation.item.input_audio_transcription.*` RTASR event names.
- The Rust `live_caption` sample appends only Qwen's confirmed preview prefix during
  `Preview { text, stash }`, then fills any missing tail from the final
  `Completed(transcript)` event before committing the caption line.
- The Rust `live_caption` and `voice_chat` samples now share the same
  `spear-wasm-helper::transcript_draft` helper so OpenAI/Qwen transcript
  normalization lives in one place instead of diverging per sample.
- Current Console defaults are `16000Hz`, mono, `chunkMs=300`; the JS live-caption sample uses `server_vad` with `silence_ms=600` and also aggregates about `240ms` of PCM before each `rtasr.writeAudio()` call.
- The Rust live-caption sample mirrors the same protocol behavior, but uses Rust SDK `epoll` wrappers and typed modules instead of the Boa JS runner.
- Rust WASM samples now opt in to `spear_wasm::{println, eprintln}` macro shadowing, so unqualified `println!` / `eprintln!` inside the sample crate are written into the formal guest execution log stream.
- Rust WASM samples can also use `spear_wasm::{infoln, debugln, warnln, errorln}` when the log level should be explicit; this keeps sample diagnostics readable without inventing extra ad-hoc logging helpers.
- Rust WASM samples now keep user-facing `text_stream` output focused on transcript/reply content; protocol warnings and RTASR/chat failures are mirrored into guest execution logs instead of being mixed into the visible text stream.
- The Rust live-caption sample now mirrors RTASR `state` / `last_error` into guest runtime logs when RTASR connect, clear, write, flush, read, or transport-close paths fail, so execution logs preserve upstream causes such as OpenAI websocket connectivity failures.
- The Rust live-caption sample now also mirrors app-level diagnostic edges such as control-stream shutdown, stream hangup, invalid voice protocol frames, and DATA/COMMIT arriving before RTASR session setup, so execution logs preserve more failure context even when the task exits early.
- The Rust voice-chat sample mirrors the JS voice-chat behavior: wait for voice COMMIT, finish RTASR transcription, then invoke downstream Chat Completion and write the response back to `stream_id=1`.

## Realtime ASR troubleshooting
- If the browser reports `websocket disconnected (code 1005): connection closed`,
  treat it as a transport symptom first, not as proof that subtitle rendering is
  broken. Confirm the real cause from `sms` / `spearlet` logs or backend status.
- For Qwen-based runs, make sure the backend is configured as
  `provider=qwen` plus `backend_kind=rt_asr_qwen_ws`. If the same endpoint
  is created as `rt_asr_openai_ws`, the sample can fail during RTASR connect
  and then drop later voice DATA/COMMIT frames because the session never became
  ready.
- If a sample reports that no realtime ASR backend is available, inspect
  `GET /admin/api/ai-backend-statuses/{backend_id}`. The target backend must be
  `ready` and `available=true`; otherwise the node has not published a usable
  runtime backend and execution can degrade to `no candidate backend`.
- For Qwen transcript output, a successful connection is not enough by itself.
  The visible caption line is built from preview `text + stash` events plus the
  later `Completed(transcript)` tail, which is why the shared
  `transcript_draft` helper must stay in the loop for both `live_caption` and
  `voice_chat`.

## Runtime integration
- The generated `hello.wasm` can be uploaded via SMS file service and referenced in task registration `executable.uri`
- Spearlet WASM runtime validates module bytes during instance creation; invalid content errors out
- Backend tests in this repository now also validate `examples/guests/prebuilt/**/*.wasm` directly, confirming that compiled sample artifacts pass the current backend import/WASI precheck and export the runtime entry symbols; samples that explicitly rely on tool callbacks are additionally checked for an exported function table.

## Sample source
```c
int main() { return 0; }
```
