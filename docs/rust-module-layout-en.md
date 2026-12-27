# Rust Module Layout

[中文版本](./rust-module-layout-zh.md)

## Conventions

Use Rust's standard file-based module resolution for handwritten source and tests. `#[path = "..."]` is a valid Rust feature, but unnecessary overrides hide module ownership when the file tree can represent it directly.

- A module defined in `owner.rs` declares children with `mod child;`; place the child in `owner/child.rs`. Existing `owner/mod.rs` layouts are also valid and do not need wholesale conversion.
- Private unit tests remain children of the module under test, normally declared with `#[cfg(test)] mod tests;` and stored in `owner/tests.rs`. Do not widen production visibility just to relocate tests.
- Integration tests share fixtures through `tests/common/mod.rs`. Consumers declare `mod common;` and import the fixture they need, such as `use common::file_asr as fixture;`. Unused shared fixture helpers are allowed because each integration binary uses a subset.
- Preserve feature and target gates. `#[cfg(feature = "wasmedge")]` and the SDK's `#[cfg(target_arch = "wasm32")]` describe supported build configurations, not filesystem path overrides.

## Cleanup

All 17 existing explicit module-path attributes were removed. Thirteen files were moved without changing their contents, and four integration-test targets now import the existing shared ASR fixture through `common`.

Examples of the resulting ownership:

- [Manager tests](../src/spearlet/execution/manager/tests.rs) belong to `manager::tests`.
- [Wasmi lifecycle](../src/spearlet/execution/runtime/wasm/backends/wasmi/lifecycle.rs) belongs to `wasmi::lifecycle`.
- [Hostcall contracts](../src/spearlet/execution/runtime/wasm/backends/tests_hostcall_contracts.rs) own their test suites in the matching `tests_hostcall_contracts/` directory.
- [RustFS range tests](../src/sms/blob_store_rustfs/range_tests.rs) remain private children of the RustFS adapter.

Module names, visibility, feature gates, production behavior, and test assertions remain unchanged. Existing test filters continue to work. This is a layout cleanup, not a new runtime abstraction or a public API change.

## Verification

Check both Wasmi and WasmEdge configurations because conditional compilation can hide a missing child module. Run the existing manager, realtime preflight, chat invocation, websocket, task-scope, Wasm hostcall, and RustFS adapter tests. Run the ASR HTTP/FD integration contracts and compile the opt-in live target without contacting external services. No new behavioral test is needed solely to repeat unchanged assertions after a file move.

The cleanup verification passed 102 focused Wasmi/RustFS unit tests, 38 WasmEdge backend tests, and 20 ASR integration tests (8 HTTP contracts, 6 FD contracts, and 6 Qwen HTTP contracts). Some backend-neutral tests execute under both engines; these are execution counts, not unique coverage counts. `cargo test --locked --test file_asr_live_tests --no-run` also passed; live service tests were not executed. Source scans found no remaining explicit module-path attributes or stale moved-file references, and the updated documentation links resolve. The full `make test` suite was not run.
