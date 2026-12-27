# gRPC API Implementation for SMS Task Service

## Overview

This document describes the current SMS gRPC and HTTP gateway surface for task registration, querying, endpoint resolution, and coordinated deletion.

The old standalone `ObjectRefService` is no longer part of the active SMS API surface. Task executable sources are now modeled directly inside `task.proto` through `TaskExecutableReference`, `TaskObjectReference`, and `TaskUriReference`.

## Architecture

### Service Layer Architecture

The current request path is:

```text
HTTP REST API (Gateway)
    ↓
HTTP handlers
    ↓
gRPC TaskService
    ↓
Task application / query layer
    ↓
KV-backed repositories and runtime coordination
```

### Key Components

1. **Proto definitions** (`proto/sms/`)
   - `task.proto`: task lifecycle, query, endpoint resolution, readiness, and executable references
   - `project.proto` / `project_fs.proto`: adjacent project-facing domains, separate from task transport

2. **Task RPC implementation** (`src/sms/task_rpc.rs`)
   - Adapts gRPC requests into task application and query flows
   - Returns `TaskView` and `TaskResolution` read models

3. **HTTP gateway** (`src/sms/handlers/task.rs`, `src/sms/routes.rs`)
   - Translates public JSON requests into `TaskService` RPCs
   - Exposes the current `/api/v1/tasks` REST routes

## Task Service Implementation

### Core Operations

#### Register Task
- **HTTP**: `POST /api/v1/tasks`
- **gRPC**: `RegisterTask(RegisterTaskRequest) -> RegisterTaskResponse`
- **Functionality**: Creates a declared task record with project ownership, endpoint, version, scheduling hints, and optional executable metadata

#### List Tasks
- **HTTP**: `GET /api/v1/tasks`
- **gRPC**: `ListTasks(ListTasksRequest) -> ListTasksResponse`
- **Response shape**: `ListTasksResponse.items` returns `TaskView` so the declared `Task` snapshot stays paired with derived `TaskOperationalState`
- **Supported HTTP filters**:
  - `project_id`
  - `status`
  - `priority`
  - `limit`
  - `offset`

#### Get Task
- **HTTP**: `GET /api/v1/tasks/{task_id}`
- **gRPC**: `GetTask(GetTaskRequest) -> GetTaskResponse`
- **Response shape**: `GetTaskResponse.item` returns one `TaskView`
- **Functionality**: Retrieves the current declared task plus derived readiness/operational state

#### Delete Task
- **HTTP**: `DELETE /api/v1/tasks/{task_id}`
- **gRPC**: `DeleteTask(DeleteTaskRequest) -> DeleteTaskResponse`
- **Functionality**: Starts coordinated deletion, stops new routing, and may eagerly finalize if no runtime cleanup remains

#### Complete Task Deletion
- **gRPC only**: `CompleteTaskDeletion(CompleteTaskDeletionRequest) -> CompleteTaskDeletionResponse`
- **Functionality**: Reuses the same finalization path when asynchronous runtime cleanup finishes later

#### Unregister Task
- **gRPC only**: `UnregisterTask(UnregisterTaskRequest) -> UnregisterTaskResponse`
- **Functionality**: Removes the task from active registration without using the older stop/kill execution model

#### Resolve Endpoint
- **gRPC**: `ResolveEndpoint(ResolveEndpointRequest) -> ResolveEndpointResponse`
- **Response shape**: `matched` plus optional `TaskResolution`
- **Functionality**: Resolves an endpoint to the matched task view and current routability decision

### Task Status And Readiness

The declared task lifecycle is now registration-oriented:

- `TASK_STATUS_UNKNOWN`: default / unspecified
- `TASK_STATUS_REGISTERED`: task is registered
- `TASK_STATUS_ACTIVE`: task is active
- `TASK_STATUS_INACTIVE`: task is inactive
- `TASK_STATUS_DELETING`: coordinated deletion is in progress

Runtime usability is tracked separately by `TaskReadiness` inside `TaskOperationalState`:

- `TASK_READINESS_UNKNOWN`
- `TASK_READINESS_READY`
- `TASK_READINESS_DEGRADED`
- `TASK_READINESS_BLOCKED`

This split keeps long-lived task ownership/state distinct from dependency-derived runtime readiness.

## Executable Reference Model

Task executable sources are now structured directly inside `task.proto`:

- `TaskExecutableReference.object`: references an SMS object by structured object key
- `TaskExecutableReference.uri`: references an external URI source
- `TaskExecutable`: groups executable type, source reference, checksum, args, and env

There is no separate ObjectRef transport layer in the current Task API documentation.

## HTTP Gateway Implementation

### Current Routes

The current gateway routes are:

```text
POST   /api/v1/tasks
GET    /api/v1/tasks
GET    /api/v1/tasks/{task_id}
DELETE /api/v1/tasks/{task_id}
```

### HTTP Query Parameters

The task list handler currently accepts:

```rust
#[derive(Debug, Deserialize)]
pub struct ListTasksParams {
    pub project_id: Option<String>,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub limit: Option<i32>,
    pub offset: Option<i32>,
}
```

### Error Handling

The gateway preserves the layered error contract:

- gRPC failures are mapped into HTTP status codes
- JSON error payloads remain stable for clients
- handler logs keep request/transport failures observable

## Key Implementation Details

### Filter Handling

The public handler converts optional filters into the existing `FilterState` compatibility form before building `ListTasksRequest`.

- Missing filters are represented as "no filter"
- Status parsing uses the public registration-state vocabulary
- Priority parsing uses the public priority vocabulary

### Storage And Read Models

The task transport layer persists declared task state in the shared KV-backed domain model and exposes read models rather than raw storage records:

- `TaskView` binds `Task` with `TaskOperationalState`
- `TaskResolution` binds a matched `TaskView` with `routable`
- endpoint resolution and task listing use the same query layer semantics

## Testing Focus

The current integration and unit coverage centers on:

- registration, querying, and deletion flows
- endpoint resolution behavior
- task status reconciliation during coordinated deletion
- HTTP parameter parsing and JSON contract stability
- executable reference mapping from public HTTP payloads into protobuf requests

## Conclusion

SMS now exposes a task-centric API surface. The current contract is based on registration, read models, executable references, and coordinated deletion rather than the earlier submit/stop/kill and standalone ObjectRef model.
