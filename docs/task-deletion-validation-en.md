# Task Deletion Validation

Date: 2026-12-15. [Chinese](task-deletion-validation-zh.md).

## Scope

- Crate: `spear-next`, repository root, Rust 2021 / rustc 1.91.1 / Tokio.
- Business targets: `SmsServiceImpl::delete_task`, `update_task_status`, and
  `complete_task_deletion_inner` in [task_rpc.rs](../src/sms/task_rpc.rs).
- Only [task_status_test.rs](../src/sms/task_status_test.rs) and documentation changed
  in this repair. No production logic, dependencies, guest ABI or sample behavior changed.

## Analysis

The previous status-preservation test registered no active instance. `DeleteTask`
therefore correctly completed eager deletion, and the subsequent runtime report returned
`Task not found`. Expecting a successful update to an existing `deleting` task was an
outdated test precondition, not evidence of a production defect.

The repair registers a running instance before requesting deletion. It preserves the
original assertion that runtime reports cannot change a pending deletion back to another
status. No confirmed production defects were identified in this scoped investigation.

## Cases

Two existing tests were strengthened; no tests were removed, disabled or ignored.

| Test | Assertions |
|---|---|
| `test_deleting_task_preserves_status_on_runtime_updates` | A live instance keeps deletion pending; registered/inactive reports succeed but retain `Deleting`, deletion time/reason and force metadata; the durable snapshot equals the response; finalization waits for instance removal and then removes the snapshot |
| `delete_task_eagerly_completes_when_no_active_instances` | Eager deletion succeeds; later registered/inactive reports return failure, `Task not found`, and no task; task lookup and endpoint resolution remain absent |

Both use the existing in-memory service fixture and real service methods, without mocking
the methods being tested. See the [deletion contract](task-api-refactor-en.md).

## Verification

Commands run from the repository root:

```bash
cargo test -p spear-next --lib sms::task_status_test:: -- --test-threads=1
cargo test -p spear-next --lib -- --test-threads=1
cargo test -p spear-next --no-default-features --features wasmedge --lib -- --test-threads=1
```

| Round | Result | Handling |
|---|---|---|
| 1 | Compile error in added assertions: instance responses expose `accepted`, not `success` | Corrected field names and also checked stored timestamps |
| 2 | 15 targeted tests passed, exit 0 | Assertions reviewed; original deletion protection remains intact |
| Expanded regression | Wasmi: 860 passed; WasmEdge: 848 passed; both exit 0, no failed or ignored tests | All-pass |

Formatting and scoped whitespace checks passed. The required `utree flush` completed
successfully. No coverage percentage is claimed. The 43 AI integration contracts recorded
in the [async refactor status](ai-async-invocation-proposal-en.md) belong to the preceding
validation round and were not rerun in this test-only repair.

## Deployment Boundary

The earlier build was deferred with about 11 GiB free. After the user cleaned the disk,
about 87 GiB was available and isolated Wasmi image builds resumed. The Compose project is
`spear-acceptance-ayifhx`, with separate image tags, volumes and ports (Web Admin: 28082).
The Spearlet target includes Node, but not llama.cpp. Both images built and started.
RustFS, credential persistence across SMS restart, and eager task deletion passed.
The deployed backend check exposed a runtime hosting projection defect. After its fix,
the SMS image was rebuilt; five backend profiles and a real synchronous chat guest passed
acceptance. Deleting the guest's task also converged successfully.

The existing four-container stack remains untouched; no agent-initiated cache cleanup
was performed. Existing containers are not evidence for this source version. Subsequent
real-provider file-ASR tests both passed without skipping, independently of Docker.
See the latest [AI acceptance status](ai-async-invocation-proposal-en.md).
Browser template checks passed. Current deployment scope and remaining checks are in the
[deployment validation record](ai-deployment-validation-en.md).
