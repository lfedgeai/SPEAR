# Shared Content Storage

> Current storage supports RocksDB (persistent) and Memory (volatile). References here to Sled/evmap, the old factory and legacy environment variables are historical, not executable configuration. See [backend consolidation](storage-backend-cleanup-en.md) for current commands, data protection and validation limits.

## Responsibility

[ContentStore](../src/storage/content.rs) uses OpenDAL 0.55 for immutable bytes.
ProjectFS uses this adapter for LocalFS and S3-compatible RustFS. Metadata,
authorization, file descriptors and publication remain in the domain service.
Objects now uses the same adapter with KV-authoritative metadata and no sidecars.
See [Objects storage](objects-storage-en.md) for lifecycle and validation details.

## Objects Instance Ownership

SMS constructs its Objects store once. gRPC keeps the runtime handle, and HTTP
Gateway and Web Admin receive clones of that same `SharedBlobStore`. Neither HTTP
listener opens another backend. The existing object-consumer repository remains
shared across all three entry points. Pin, retention and consumer deletion checks
now use the same domain write lock and durability recovery barrier.

Tests assert runtime and listener pointer identity, preserve shared session/stream
checks, and read/delete through the HTTP router against an injected temporary store.
Pinned deletion must still fail, and a different configured root must remain unused.
The runtime, HTTP and Admin regression modules use standard child files
([runtime](../src/sms/service/shared_state_tests.rs),
[HTTP](../src/sms/http_gateway/tests.rs),
[Admin](../src/sms/web_admin/shared_store_tests.rs)), without `#[path]` overrides.
The focused Rust regression passed 55 tests plus three child-process runs. The
functional report contains 164 distinct inherited/current cases, including two
new tests and two strengthened tests for this change; all passed. These are
functional counts, not coverage percentages or measurements of startup allocations.

## Durability And Isolation

Local writes use OpenDAL's staging-and-rename writer, then sync the resulting file
and parent directories before reporting success. Domain code publishes metadata
only after content succeeds. ProjectFS cancels uncommitted write handles; Objects
publication owns its lock and can finish after caller cancellation. ProjectFS GC
handles its unreferenced content; Objects recovers explicitly pending records.
This does not create a transaction spanning KV and content storage.

The configured S3 root is the namespace boundary. Domain keys remain
`<project>/content/<content-id>` for ProjectFS and `blobs/<uuid>` for Objects S3
(`uuid` for Objects LocalFS). Keys must be relative, without empty segments,
dot segments, backslashes or NULs. Bucket provisioning is not part of this adapter.
S3 uses OpenDAL's credential chain or paired explicit Objects credentials and
requires permission for HTTP endpoints. Objects preserves path/virtual-host
addressing and configured connect/operation timeouts. AWS SDK provisions buckets.

## Range Reads

Reads require an exact offset and length. The adapter rejects arithmetic overflow
and individual reads above 16 MiB. ProjectFS clamps against the pinned file size
and already uses at most 64 KiB per read, including append initialization.
A zero-length read returns empty bytes without opening content.

S3 range responses must have status 206, the exact requested Content-Range, a
numeric total greater than the last requested byte and the expected Content-Length.
Servers ignoring Range are rejected before their body is consumed. Stream errors
and incomplete data are propagated. Normal error statuses remain available to
OpenDAL's backend error mapping.

The returned buffer is allocated for the requested range, not the whole object.
ProjectFS S3 operations use a 30-second timeout; Objects uses its configured
timeouts. Both use a per-operator concurrency limit of 32.
These are not a process RSS limit or the planned global metadata memory budget.
Listing is lazy at this layer. [Indexed ProjectFS GC](project-filesystem-indexes-en.md)
now streams content candidates and checks current references by key, without
collecting project identifiers, content keys or complete metadata trees.

## Validation

[Content tests](../src/storage/content/tests.rs) exercise local reopen, exact binary
ranges, invalid keys, limits, namespace isolation, returned-buffer capacity and
HTTP range validation. Existing ProjectFS tests continue to cover close, append,
permissions, pinned readers and reclamation. A fake HTTP transport tests protocol
behavior; it does not replace the separate Docker RustFS acceptance test.

The existing [live backend acceptance](project-filesystem-validation-en.md) has
also passed with this OpenDAL adapter: all three Sled, evmap and isolated RustFS
cases executed successfully, including the normally ignored S3 case. RustFS checks
exact binary append, pinned old versions through GC, no upload before close and
preservation of an unrelated Objects-like sentinel. This confirms the ProjectFS
content path, not Objects acceptance, power-loss durability or native
cache/RSS bounds.

Full `make test` also exited successfully after the shared-instance change:
WasmEdge ran 955 library tests, Wasmi ran 967, both integration suites completed,
Web Admin passed 235 tests and Console passed 52. External-service tests retain
their existing environment/ignore gates; this is not an assertion that every live
AI provider was exercised. No existing tests or warnings were suppressed.
The subsequent indexed-ProjectFS change removes the unused test-only
`ProjectFileSystem::abort_owner` helper; its tests now exercise the production RPC
cleanup path. The earlier shared-instance allocation audit remains incomplete:
23 candidates, zero measured, one non-applicable and 22 pending. Current index
validation and its separate resource measurements are tracked in the
[index implementation notes](project-filesystem-indexes-en.md).
