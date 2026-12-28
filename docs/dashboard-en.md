# Global Dashboard

## Presentation

The existing Web Admin shell hosts six inventory cards (Instances, Nodes, Projects,
Tasks, Objects, MCP), two SVG donut charts, runtime attention items, and the MCP
catalog breakdown. Layout adapts to available width and uses the existing theme.
Labels, counts, percentages and accessible chart descriptions complement colors.
The page refreshes every 15 seconds while active and supports manual refresh.

Tasks show active instances. Expand either termination group in the chart legend
to inspect persisted records even after heartbeats expire. Each row shows its
last heartbeat and links to the existing instance detail page.

The node chart reflects the SMS registry, not receipt of an acknowledgement by
Spearlet. Registration, node updates, deletion, and heartbeat recovery release
the registry write lock before reconciling task placement. To verify recovery
after a registration timeout, check the Spearlet log for `Successfully registered
with SMS` followed by `Heartbeat ACK` (debug level).

## Sources and Failure Semantics

`GET /admin/api/dashboard` uses the existing admin authentication middleware.
The BFF reads six sources concurrently, each with a five-second timeout:

| Field | Authoritative source |
| --- | --- |
| `instances` | ExecutionIndexService `GetInstanceOverview`, persisted instance records |
| `nodes` | NodeService full registered-node snapshot |
| `projects` | ProjectService global `total_count`, including subprojects |
| `tasks` | TaskService global `total_count` |
| `objects` | Shared BlobStore `total_count`, excluding ProjectFS |
| `mcp.external` | External MCP registry entries, excluding reserved builtin IDs |
| `mcp.builtin` | Shared builtin capability descriptors |

Each fallible source is `{data, error}`. Successful empty inventories return real
zero values. Errors/timeouts return `data: null` and a generic error; diagnostics
remain in server logs. One failed source does not erase successful sources.
Unavailable external MCP leaves the builtin count visible but the total unknown.
Catalog counts describe configuration, not connection health or task authorization.

The UI displays a dash for missing counts, loading/unavailable states for charts,
and gray empty rings for actual zero totals. It never invents a distribution or
uses missing data as evidence of health. A failed full refresh retains the last
successful snapshot with an explicit stale warning.

## Health Definitions

- Instance categories are exclusive: healthy (fresh Running + Idle), stale
  Running/Idle, fresh Terminating, stale Terminating, and Unknown. Terminated
  records are excluded. Expiry does not confirm shutdown or change stored state.
- `GET /admin/api/dashboard/terminations?stale=true` selects expired termination
  records; `false` selects fresh ones. Use `next` as `after` for another page
  (20 records, ordered by instance ID). Counts and pages use the same classifier;
  each request samples current state, not a frozen snapshot.
- Missing/nonpositive or future instance heartbeat timestamps are Unknown.
  Freshness uses the existing instance index threshold; equality is fresh.
- Node categories are Online, Offline, Maintenance, and Unknown. Online/active
  requires a positive, nonfuture heartbeat within `heartbeat_timeout`. An expired
  online heartbeat is Offline; Maintenance remains separate.
- This is control-plane liveness, not an application readiness or execution-success
  probe. Attention items cover stale instances, offline nodes and unknown states.

## Architecture and Limits

The server owns classification and thresholds. Frontend modules separate transport,
count validation, charts and detail panels; no chart dependency is introduced.
`sampled_at_ms` marks aggregation start. Sources are sampled independently, not in a
global transaction, and can change during a request.

The instance query scans the existing persistent index, including execution-derived
projections. Projections whose matching execution is already terminal are excluded
without modifying stored records. It is not a direct probe of every worker. Existing list implementations
can scan full catalogs even when only a total is requested. No statistics cache or
new storage index is introduced; large-installation load remains to be measured.

## Verification

Tests cover classification boundaries, unknown timestamps/enums, terminated
exclusion, source errors/timeouts, real HTTP-to-gRPC aggregation, API authentication
and cancellation, loading, actual zero, partial failure, stale refresh, and invalid
distributions. Test fixtures are isolated from production inventory.

See [Web Admin overview](web-admin-overview-en.md).
