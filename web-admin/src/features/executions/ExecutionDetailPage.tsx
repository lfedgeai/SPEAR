import { useState } from 'react'
import { Link, useNavigate, useParams } from 'react-router-dom'
import { useQuery } from '@tanstack/react-query'

import {
  getExecutionArtifactDownloadUrl,
  getExecutionArtifactText,
  getExecutionCaptures,
} from '@/api/captures'
import { deleteExecutionHistory, terminateExecution } from '@/api/control'
import { getExecution } from '@/api/instanceExecution'
import type { ExecutionCapture, ExecutionCaptureArtifact } from '@/api/types'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import ExecutionLogsDialog from '@/features/executions/ExecutionLogsDialog'
import { ReasonConfirmDialog } from '@/features/shared/ReasonConfirmDialog'
import StructuredDataPreview from '@/features/shared/StructuredDataPreview'
import { ExecutionStatusBadge } from '@/features/shared/status-badges'

function formatMs(ts: number) {
  if (!ts) return '-'
  return new Date(ts).toLocaleString()
}

function KVTable(props: { data: Record<string, string> }) {
  const entries = Object.entries(props.data || {})
  if (entries.length === 0) {
    return <div className="text-sm text-[hsl(var(--muted-foreground))]">No metadata.</div>
  }
  return (
    <div className="overflow-auto rounded-[var(--radius)] border border-[hsl(var(--border))]">
      <table className="w-full text-sm">
        <thead className="bg-[hsl(var(--muted))] text-left text-xs text-[hsl(var(--muted-foreground))]">
          <tr>
            <th className="px-3 py-2">Key</th>
            <th className="px-3 py-2">Value</th>
          </tr>
        </thead>
        <tbody>
          {entries.map(([k, v]) => (
            <tr key={k} className="border-t border-[hsl(var(--border))]">
              <td className="px-3 py-2 font-mono text-xs">{k}</td>
              <td className="px-3 py-2 font-mono text-xs">{v}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

function formatBytes(bytes: number) {
  if (!bytes) return '0 B'
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`
}

function isPreviewableArtifact(artifact: ExecutionCaptureArtifact) {
  const contentType = String(artifact.content_type || '').toLowerCase()
  return (
    contentType.includes('json') ||
    contentType.startsWith('text/') ||
    artifact.file_name.endsWith('.json') ||
    artifact.file_name.endsWith('.txt') ||
    artifact.file_name.endsWith('.log')
  )
}

function captureBadgeTone(capture: ExecutionCapture) {
  return capture.artifacts.some((artifact) => artifact.layer === 'error')
    ? 'bg-red-500/10 text-red-600 dark:text-red-400'
    : 'bg-emerald-500/10 text-emerald-600 dark:text-emerald-400'
}

function captureSummary(capture: ExecutionCapture) {
  const mode = capture.metadata.mode || 'capture'
  const layers = capture.artifacts.map((artifact) => artifact.layer).join(', ')
  return `${mode} · ${capture.artifacts.length} layer${capture.artifacts.length === 1 ? '' : 's'}${layers ? ` · ${layers}` : ''}`
}

export default function ExecutionDetailPage() {
  const navigate = useNavigate()
  const { executionId } = useParams()
  const id = executionId || ''
  const [logsOpen, setLogsOpen] = useState(false)
  const [terminateOpen, setTerminateOpen] = useState(false)
  const [terminateReason, setTerminateReason] = useState('')
  const [terminateLoading, setTerminateLoading] = useState(false)
  const [terminateError, setTerminateError] = useState('')
  const [deleteOpen, setDeleteOpen] = useState(false)
  const [deleteReason, setDeleteReason] = useState('')
  const [deleteLoading, setDeleteLoading] = useState(false)
  const [deleteError, setDeleteError] = useState('')
  const [expandedCaptureIndex, setExpandedCaptureIndex] = useState<number | null>(null)
  const [previewTarget, setPreviewTarget] = useState<ExecutionCaptureArtifact | null>(null)

  const q = useQuery({
    queryKey: ['execution-detail', id],
    queryFn: () => getExecution(id),
    enabled: !!id,
  })
  const capturesQuery = useQuery({
    queryKey: ['execution-captures', id],
    queryFn: () => getExecutionCaptures(id),
    enabled: !!id,
  })
  const previewQuery = useQuery({
    queryKey: ['execution-artifact-preview', id, previewTarget?.path || ''],
    queryFn: () =>
      getExecutionArtifactText({
        execution_id: id,
        path: previewTarget?.path || '',
      }),
    enabled: !!id && !!previewTarget,
  })

  const data = q.data
  const found = data?.success && data.found && data.execution
  const e = found ? data.execution : null
  const canTerminate =
    !!e && (String(e.status).toLowerCase() === 'running' || String(e.status).toLowerCase() === 'pending')
  // History deletion is a terminal-state cleanup operation, not a runtime control action.
  // 历史删除属于终态清理动作，不是运行时控制动作。
  const canDelete =
    !!e &&
    ['completed', 'failed', 'cancelled', 'timeout'].includes(String(e.status).toLowerCase())
  const captures = capturesQuery.data?.manifest?.captures || []

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div>
          <div className="text-lg font-semibold">Execution run</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">
            <Link to="/executions" className="hover:underline">
              Execution History
            </Link>
            <span className="mx-2">/</span>
            <span className="font-mono text-xs">{id}</span>
          </div>
          {e?.task_id ? (
            <div className="mt-1 text-xs text-[hsl(var(--muted-foreground))]">
              Task:{' '}
              <Link
                to={`/tasks/${encodeURIComponent(e.task_id)}`}
                className="font-mono hover:underline"
              >
                {e.task_id}
              </Link>
            </div>
          ) : null}
        </div>
        <div className="flex items-center gap-2">
          <Button
            variant="destructive"
            onClick={() => {
              setDeleteError('')
              setDeleteReason('')
              setDeleteOpen(true)
            }}
            disabled={!canDelete}
          >
            Delete history
          </Button>
          <Button
            variant="destructive"
            onClick={() => {
              setTerminateError('')
              setTerminateReason('')
              setTerminateOpen(true)
            }}
            disabled={!canTerminate}
          >
            Terminate
          </Button>
          <Button
            variant="secondary"
            onClick={() => {
              void q.refetch()
              void capturesQuery.refetch()
            }}
          >
            Refresh
          </Button>
          <Button
            variant="secondary"
            onClick={() => {
              void capturesQuery.refetch()
              document.getElementById('execution-captures')?.scrollIntoView({
                behavior: 'smooth',
                block: 'start',
              })
            }}
          >
            Captures
          </Button>
          <Button
            variant="secondary"
            onClick={() => setLogsOpen(true)}
            disabled={!e?.log_ref}
          >
            Logs
          </Button>
        </div>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>Run summary</CardTitle>
        </CardHeader>
        <CardContent>
          {q.isLoading ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">Loading…</div>
          ) : !data ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">No data</div>
          ) : !data.success ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              {data.message || 'Failed to load execution'}
            </div>
          ) : !found ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">Not found</div>
          ) : (
            <div className="space-y-3">
              <div className="flex items-center gap-2">
                <ExecutionStatusBadge status={e!.status} />
                <span className="font-mono text-xs text-[hsl(var(--muted-foreground))]">
                  {e!.execution_id}
                </span>
              </div>
              <div className="text-sm text-[hsl(var(--muted-foreground))]">
                A single execution produced by one invocation on one task replica.
              </div>

              <div className="grid grid-cols-2 gap-3 text-sm">
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">Task</div>
                  <div className="font-mono text-xs">
                    <Link to={`/tasks/${encodeURIComponent(e!.task_id)}`} className="hover:underline">
                      {e!.task_id}
                    </Link>
                  </div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">Replica instance</div>
                  <div className="font-mono text-xs">
                    <Link
                      to={`/instances/${encodeURIComponent(e!.instance_id)}`}
                      className="hover:underline"
                    >
                      {e!.instance_id}
                    </Link>
                  </div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">Node</div>
                  <div className="font-mono text-xs">
                    {e!.node_uuid ? (
                      <Link
                        to={`/nodes/${encodeURIComponent(e!.node_uuid)}`}
                        className="hover:underline"
                      >
                        {e!.node_uuid}
                      </Link>
                    ) : (
                      '-'
                    )}
                  </div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">Function</div>
                  <div className="font-mono text-xs">{e!.function_name || '-'}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">Started</div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">
                    {formatMs(e!.started_at_ms)}
                  </div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">Completed</div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">
                    {formatMs(e!.completed_at_ms)}
                  </div>
                </div>
              </div>

              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">Log ref</div>
                {e!.log_ref ? (
                  <div className="mt-1 rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--secondary))] p-3 text-xs">
                    <div className="font-mono">{e!.log_ref.uri_prefix}</div>
                    <div className="mt-2 grid grid-cols-2 gap-2 text-[hsl(var(--muted-foreground))]">
                      <div>backend: {e!.log_ref.backend}</div>
                      <div>content_type: {e!.log_ref.content_type}</div>
                      <div>compression: {e!.log_ref.compression || '-'}</div>
                    </div>
                  </div>
                ) : (
                  <div className="text-sm text-[hsl(var(--muted-foreground))]">-</div>
                )}
              </div>
            </div>
          )}
        </CardContent>
      </Card>

      <Card id="execution-captures">
        <CardHeader>
          <CardTitle>Captures</CardTitle>
        </CardHeader>
        <CardContent>
          {capturesQuery.isLoading ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">Loading captures…</div>
          ) : capturesQuery.isError ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              Failed to load captures.
            </div>
          ) : captures.length === 0 ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              No backend captures recorded for this execution.
            </div>
          ) : (
            <div className="space-y-3">
              {captures.map((capture) => {
                const expanded = expandedCaptureIndex === capture.capture_index
                return (
                  <div
                    key={capture.capture_index}
                    className="rounded-[var(--radius)] border border-[hsl(var(--border))]"
                  >
                    <button
                      type="button"
                      className="flex w-full items-start justify-between gap-3 px-4 py-3 text-left hover:bg-[hsl(var(--accent))]"
                      onClick={() =>
                        setExpandedCaptureIndex((current) =>
                          current === capture.capture_index ? null : capture.capture_index,
                        )
                      }
                    >
                      <div className="space-y-1">
                        <div className="flex items-center gap-2">
                          <span className="font-semibold">Capture #{capture.capture_index}</span>
                          <span
                            className={`rounded px-2 py-0.5 text-xs font-medium ${captureBadgeTone(capture)}`}
                          >
                            {capture.artifacts.some((artifact) => artifact.layer === 'error')
                              ? 'Error'
                              : 'OK'}
                          </span>
                        </div>
                        <div className="text-sm text-[hsl(var(--muted-foreground))]">
                          {captureSummary(capture)}
                        </div>
                        <div className="text-xs text-[hsl(var(--muted-foreground))]">
                          Captured: {formatMs(capture.captured_at_ms)}
                        </div>
                      </div>
                      <span className="text-xs text-[hsl(var(--muted-foreground))]">
                        {expanded ? 'Hide' : 'Show'}
                      </span>
                    </button>
                    {expanded ? (
                      <div className="border-t border-[hsl(var(--border))] px-4 py-3">
                        <div className="mb-3">
                          <KVTable data={capture.metadata || {}} />
                        </div>
                        <div className="space-y-2">
                          {capture.artifacts.map((artifact) => (
                            <div
                              key={artifact.path}
                              className="rounded-[var(--radius)] border border-[hsl(var(--border))] p-3"
                            >
                              <div className="flex flex-wrap items-center justify-between gap-2">
                                <div>
                                  <div className="flex items-center gap-2">
                                    <span className="rounded bg-[hsl(var(--secondary))] px-2 py-0.5 text-xs font-medium">
                                      {artifact.layer}
                                    </span>
                                    <span className="font-mono text-xs">{artifact.file_name}</span>
                                  </div>
                                  <div className="mt-1 font-mono text-xs text-[hsl(var(--muted-foreground))]">
                                    {artifact.path}
                                  </div>
                                </div>
                                <div className="flex items-center gap-2">
                                  {isPreviewableArtifact(artifact) ? (
                                    <Button
                                      variant="secondary"
                                      size="sm"
                                      onClick={() => setPreviewTarget(artifact)}
                                    >
                                      Preview
                                    </Button>
                                  ) : null}
                                  <Button
                                    variant="outline"
                                    size="sm"
                                    onClick={() =>
                                      window.open(
                                        getExecutionArtifactDownloadUrl({
                                          execution_id: id,
                                          path: artifact.path,
                                        }),
                                        '_blank',
                                        'noopener,noreferrer',
                                      )
                                    }
                                  >
                                    Download
                                  </Button>
                                </div>
                              </div>
                              <div className="mt-2 grid gap-2 text-xs text-[hsl(var(--muted-foreground))] md:grid-cols-2">
                                <div>Type: {artifact.content_type || 'application/octet-stream'}</div>
                                <div>Size: {formatBytes(artifact.size_bytes)}</div>
                                <div>Created: {formatMs(artifact.created_at_ms)}</div>
                                <div>Encoding: {artifact.content_encoding || '-'}</div>
                              </div>
                              <div className="mt-3">
                                <KVTable data={artifact.metadata || {}} />
                              </div>
                            </div>
                          ))}
                        </div>
                      </div>
                    ) : null}
                  </div>
                )
              })}
            </div>
          )}
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Metadata</CardTitle>
        </CardHeader>
        <CardContent>
          {e ? <KVTable data={e.metadata || {}} /> : null}
        </CardContent>
      </Card>

      <ExecutionLogsDialog
        open={logsOpen}
        onOpenChange={setLogsOpen}
        executionId={id}
      />

      <Dialog
        open={!!previewTarget}
        onOpenChange={(open) => {
          if (!open) {
            setPreviewTarget(null)
          }
        }}
      >
        <DialogContent className="w-[min(1000px,calc(100vw-24px))]">
          <DialogHeader
            title={previewTarget ? `Artifact preview · ${previewTarget.file_name}` : 'Artifact preview'}
            description={
              previewTarget
                ? `${previewTarget.layer} · ${previewTarget.path}`
                : undefined
            }
          />
          {!previewTarget ? null : previewQuery.isLoading ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">Loading preview…</div>
          ) : previewQuery.isError ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              Failed to load preview.
            </div>
          ) : (
            <div className="space-y-3">
              <div className="text-xs text-[hsl(var(--muted-foreground))]">
                Content type: {previewQuery.data?.contentType || previewTarget.content_type || 'text/plain'}
              </div>
              <StructuredDataPreview
                className="max-h-[60vh] p-4"
                format={
                  String(previewQuery.data?.contentType || previewTarget.content_type || '').toLowerCase().includes(
                    'json',
                  ) || previewTarget.file_name.toLowerCase().endsWith('.json')
                    ? 'json'
                    : 'text'
                }
                value={previewQuery.data?.body || ''}
              />
            </div>
          )}
        </DialogContent>
      </Dialog>

      <ReasonConfirmDialog
        open={deleteOpen}
        onOpenChange={setDeleteOpen}
        title="Delete execution history"
        description="This permanently removes the archived execution record, logs, captures, and artifacts."
        details={[
          { label: 'Execution', value: id },
          { label: 'Task', value: e?.task_id || '-' },
        ]}
        reason={deleteReason}
        onReasonChange={setDeleteReason}
        error={deleteError}
        confirmLabel="Delete history"
        confirmingLabel="Deleting…"
        confirming={deleteLoading}
        onConfirm={async () => {
          setDeleteError('')
          setDeleteLoading(true)
          try {
            const resp = await deleteExecutionHistory({ execution_id: id })
            if (!resp.success) {
              setDeleteError(resp.message || 'Delete failed')
              return
            }
            setDeleteOpen(false)
            void navigate('/executions', { replace: true })
          } catch (err) {
            setDeleteError(
              String((err as { message?: string } | null)?.message || err || 'Delete failed'),
            )
          } finally {
            setDeleteLoading(false)
          }
        }}
      />

      <ReasonConfirmDialog
        open={terminateOpen}
        onOpenChange={setTerminateOpen}
        title="Terminate execution"
        description="This stops the current execution attempt. It does not remove the task replica itself."
        details={[{ label: 'Execution', value: id }]}
        reason={terminateReason}
        onReasonChange={setTerminateReason}
        error={terminateError}
        confirmLabel="Terminate"
        confirmingLabel="Terminating…"
        confirming={terminateLoading}
        onConfirm={async () => {
          setTerminateError('')
          setTerminateLoading(true)
          try {
            const resp = await terminateExecution({
              execution_id: id,
              reason: terminateReason.trim() ? terminateReason.trim() : undefined,
            })
            if (!resp.success) {
              setTerminateError(resp.message || 'Terminate failed')
              return
            }
            setTerminateOpen(false)
            void q.refetch()
            void capturesQuery.refetch()
          } catch (err) {
            setTerminateError(
              String((err as { message?: string } | null)?.message || err || 'Terminate failed'),
            )
          } finally {
            setTerminateLoading(false)
          }
        }}
      />
    </div>
  )
}
