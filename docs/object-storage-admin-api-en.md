# Object Storage Admin API

This document describes the current admin-side object APIs exposed by SMS Web Admin.

These APIs are the first implementation phase of the object-domain frontend redesign. Their goals are:

- let the frontend operate around the `Objects` domain
- provide admin APIs that are separate from the old `files` page semantics
- reuse the current file storage through a compatibility layer until the new object backend is fully implemented

## Design Position

This API set is an "object admin compatibility layer", not the final object service protocol.

Current characteristics:

- paths use `/admin/api/objects*`
- response shapes already match the frontend object domain
- the underlying storage still reuses the current file directory
- `key` is currently the compatibility file ID
- `state/ref_count/pinned` currently return compatibility defaults
- each object now carries stable `classification` metadata so uploaded assets and execution artifacts can be separated without splitting the blob backend

## Routes

### List Objects

- `GET /admin/api/objects`

Query parameters:

- `prefix`
- `source`
- `kind`
- `usage`
- `executable_type`
- `limit`
- `page_token`

Example response:

```json
{
  "items": [
    {
      "key": "8d4b8f8d-0f33-4f82-a8e0-5b4e0f8b6f1d",
      "name": "tool.wasm",
      "size": 12345,
      "updated_at": 1756656000,
      "state": "ready",
      "ref_count": 1,
      "pinned": false,
      "classification": {
        "source": "user_uploaded",
        "kind": "executable_wasm",
        "task_executable_types": ["wasm"]
      }
    }
  ],
  "total_count": 1,
  "next_page_token": null
}
```

### Get Object Metadata

- `GET /admin/api/objects/{key}`

Example response:

```json
{
  "found": true,
  "key": "8d4b8f8d-0f33-4f82-a8e0-5b4e0f8b6f1d",
  "size": 12345,
  "state": "ready",
  "ref_count": 1,
  "pinned": false,
  "active_consumer_count": 1,
  "blocking_delete": true,
  "consumer_kinds": ["task_executable"],
  "name": "tool.wasm",
  "created_at": 1756656000,
  "updated_at": 1756656000,
  "classification": {
    "source": "user_uploaded",
    "kind": "executable_wasm",
    "task_executable_types": ["wasm"]
  }
}
```

The lightweight delete-impact summary is backed by the authoritative object-consumer store. The dedicated consumer list remains available from the endpoint below.

### Get Object Consumers

- `GET /admin/api/objects/{key}/consumers`

Example response:

```json
{
  "key": "8d4b8f8d-0f33-4f82-a8e0-5b4e0f8b6f1d",
  "active_consumer_count": 1,
  "blocking_delete": true,
  "consumers": [
    {
      "kind": "task_executable",
      "consumer_id": "task-123",
      "consumer_display_name": "demo-task",
      "consumer_status": "active",
      "task_id": "task-123",
      "task_name": "demo-task",
      "task_status": "active",
      "endpoint": "demo-endpoint"
    }
  ]
}
```

### Download Object Content

- `GET /admin/api/objects/{key}/content`

Returns the binary object content.

### Upload Object

- `POST /admin/api/objects`

Request body:

- upload raw binary content
- optional headers:
  - `Content-Type`
  - `x-file-name`
- the admin upload path classifies uploaded WASM files as `executable_wasm` and other files as `generic_file`

Example response:

```json
{
  "success": true,
  "id": "8d4b8f8d-0f33-4f82-a8e0-5b4e0f8b6f1d",
  "key": "8d4b8f8d-0f33-4f82-a8e0-5b4e0f8b6f1d",
  "name": "tool.wasm",
  "uri": "object://8d4b8f8d-0f33-4f82-a8e0-5b4e0f8b6f1d"
}
```

### Delete Object

- `DELETE /admin/api/objects/{key}`

Example response:

```json
{
  "success": true
}
```

Delete rules:

- deletion is rejected when `ref_count > 0`
- deletion is rejected when `pinned = true`
- deletion is rejected when active task consumers still reference the object
- rejection returns `error = "OBJECT_IN_USE"` with the blocking consumer list

### Retain Object

- `POST /admin/api/objects/{key}/retain`

Example response:

```json
{
  "success": true,
  "key": "8d4b8f8d-0f33-4f82-a8e0-5b4e0f8b6f1d",
  "ref_count": 1,
  "pinned": false,
  "state": "ready"
}
```

### Release Object

- `POST /admin/api/objects/{key}/release`

It returns a failure message when the reference count is already `0`.

### Pin Object

- `POST /admin/api/objects/{key}/pin`

### Unpin Object

- `POST /admin/api/objects/{key}/unpin`

### Get Object Storage Status

- `GET /admin/api/object-storage/status`

Example response:

```json
{
  "backend": "local-fs-blobstore",
  "healthy": true,
  "message": "OpenDAL LocalFS content with authoritative KV metadata"
}
```

## Current Boundary

The current admin API boundary has been reduced to:

- `/admin/api/objects*` is the new frontend object-domain API
- one `KvBlobStore` implements lifecycle behavior for both LocalFS and RustFS content through OpenDAL

RPC, HTTP Gateway and Admin share this instance and its authoritative KV metadata.
Changing the content backend does not require rewriting API handlers.

## Current Limitations

The current implementation still has the following limitations:

- Object keys are canonical UUIDs. The task page submits structured object references.
- `retain/release/pin/unpin` persist atomically in KV; active consumers also prevent deletion.
- Lists retain exact totals and offset semantics, but reject limits above 1000.
- Single-SMS lifecycle coordination does not support multiple concurrent SMS writers.
- Old sidecars are not imported. First activation requires empty content and metadata namespaces.

## Next Steps

Measure native cache/RSS and cold-list latency under representative load before
introducing another cache or additional query indexes. See [Objects storage](objects-storage-en.md).

## Related Documents

- [object-storage-frontend-design-en.md](./object-storage-frontend-design-en.md)
- [rustfs-object-storage-design-en.md](./rustfs-object-storage-design-en.md)
- [object-safe-deletion-design-en.md](./object-safe-deletion-design-en.md)
- [web-admin-ui-guide-en.md](./web-admin-ui-guide-en.md)
