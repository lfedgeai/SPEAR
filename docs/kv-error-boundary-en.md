# KV Error Boundary

## Ownership

[KvError](../src/storage/kv/error.rs) belongs to storage. KV interfaces, Memory/RocksDB, the factory, paging and serialization return it without importing SMS, Spearlet, tonic or axum. Applications own domain and protocol conversion. No storage manager, compatibility alias or parallel implementation is introduced.

[SmsError::Storage](../src/sms/services.rs) retains `KvError` and its original error chain. Backend, I/O, worker and codec errors keep typed `source` values instead of being reduced to strings. SMS configuration assertions live in [SMS configuration tests](../src/sms/config/tests.rs), including the existing allocation regression.

## Contract

| Storage result | Meaning | SMS gRPC | Project HTTP |
|---|---|---|---|
| `Ok(None)` / `Ok(false)` | Missing key / nothing deleted | Domain decides | Domain decides |
| `InvalidArgument` | Invalid cursor, range parameter or key format | InvalidArgument | 400 |
| `Configuration` | Unsupported backend configuration | InvalidArgument | 400 |
| `Unsupported` | Backend cannot perform the operation | Internal | 500 |
| `Backend` | Backend, filesystem or worker failure | Internal | 500 |
| `Codec` | Serialization or decoding failure | Internal | 500 |

Domain `NotFound` and `Conflict` remain domain errors and retain their previous mappings. Storage failures must not be converted into missing records. Application repositories convert errors at their existing boundary; no automatic retry is added.

`AtomicWriteError::Rejected` and `Unknown` remain separate and unchanged. Unknown means a write may have committed, not a rollback. Ordinary batches remain sequential, not atomic. Data keys, serialization formats, cache budgets, locking, durability and user data are unchanged.

## Explicit Changes

- Public KV Rust signatures return `KvError`, not `SmsError`; custom backends and fault fixtures must implement the new contract.
- Unsupported backend configuration is now a configuration error instead of a serialization error. Through the SMS conversion this is InvalidArgument rather than Internal.
- Native backend and worker failures display `Storage error: …`; unsupported synchronization displays `Unsupported storage operation: sync`. Codec messages retain the serialization category.
- Failure to inspect a database directory is a backend error rather than an invalid request. Refusal to initialize a nonempty unknown directory remains an invalid argument and preserves its contents.
- Invalid node/resource key prefixes are invalid arguments; malformed UUID contents remain codec failures.
- Existing protocol-specific context wrappers remain in place, so their complete messages may include the new nested storage text.

No SDK or WASM hostcall signature changes are required: these consume unchanged protocol contracts, not the Rust KV trait.

## Verification

[Boundary tests](../tests/kv_error_boundary_tests.rs) check typed causes, complete error messages, missing versus failed reads, page validation, factory classification, existing-file preservation and absence of application/protocol dependencies anywhere in storage. The Project HTTP adapter tests its actual conversion. Existing Memory/RocksDB CRUD, pagination, atomic writes and recovery tests retain their assertions.

Targeted validation passed 399 Rust tests (376 library and 23 integration tests), retaining one existing Docker/RustFS ignored test. Another 130 inherited frontend tests passed. This batch adds 11 tests and updates or relocates two; no coverage percentage was collected.

Resource checks measured 772/772 Rust allocation bytes for configuration selection at 32/64 MiB cache budgets, and 415/415 bytes for one-record Memory pages over 2/64 matching records. The scan contains ten locations: two narrowly measured, one excluded because its constructors were deleted, and seven still pending. These results do not establish whole-hunk, native allocation or process RSS bounds.

Formal publication for trigger `348cfa39-cc1e-4421-af6d-04746c94dba5` is blocked by `INPUT_UNBOUND`: `task_repository.rs` contains both production code and inline tests, but the execution identity categorizes it only as a test input. The 403 unique report cases and both actually revalidated inherited issues are preserved; no report was published and the trigger is not closed. Final targeted Rust execution: `2206d739-98ed-4622-9bd8-6b45d11d74b2`.

After disk space was restored, the full `make test` target completed successfully, including compilation of [the corrected KV example](../examples/kv-examples.rs). WasmEdge passed 1,084 library tests and Wasmi passed 1,088; both engines also completed their integration tests. Web Admin passed 242 tests and Console passed 52. The run disabled test-profile debug symbols and incremental compilation to reduce disk usage, without changing test selection. This engineering result does not change the separate report-publication status above.
