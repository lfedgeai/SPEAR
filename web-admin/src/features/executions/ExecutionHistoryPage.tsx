import { useMemo, useState } from 'react'
import { useSearchParams } from 'react-router-dom'
import { useQuery } from '@tanstack/react-query'

import { deleteExecutionHistory } from '@/api/control'
import { listExecutionHistory } from '@/api/instanceExecution'
import type { ExecutionSummary } from '@/api/types'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { ExecutionTable } from '@/features/executions/ExecutionTable'
import { ListPagination } from '@/features/shared/ListPagination'
import { ReasonConfirmDialog } from '@/features/shared/ReasonConfirmDialog'
import { useCursorPagination } from '@/features/shared/useCursorPagination'

// History deletion is only valid for terminal archive rows.
// 只有终态 archive 行才允许执行历史删除。
function canDeleteHistory(status: string) {
  return ['completed', 'failed', 'cancelled', 'timeout'].includes(String(status).toLowerCase())
}

export default function ExecutionHistoryPage() {
  const [params, setParams] = useSearchParams()
  const [taskFilter, setTaskFilter] = useState(params.get('task_id') || '')
  const [statusFilter, setStatusFilter] = useState(params.get('status') || '')
  const [deleteTarget, setDeleteTarget] = useState<ExecutionSummary | null>(null)
  const [deleteReason, setDeleteReason] = useState('')
  const [deleteError, setDeleteError] = useState('')
  const [deleteLoading, setDeleteLoading] = useState(false)
  const pagination = useCursorPagination(20)

  const q = useQuery({
    queryKey: ['execution-history', params.toString(), pagination.pageSize, pagination.pageToken],
    queryFn: () =>
      listExecutionHistory({
        task_id: params.get('task_id') || undefined,
        status: params.get('status') || undefined,
        limit: pagination.pageSize,
        page_token: pagination.pageToken,
      }),
  })

  // Keep the applied filters in the URL so the archive view is linkable and
  // back/forward navigation preserves the current search.
  const rows = useMemo(() => q.data?.executions || [], [q.data])
  const nextPageToken = q.data?.next_page_token

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div>
          <div className="text-lg font-semibold">Execution History</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">
            Archived execution records across tasks and replicas.
          </div>
        </div>
        <Button variant="secondary" onClick={() => q.refetch()}>
          Refresh
        </Button>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>Filters</CardTitle>
        </CardHeader>
        <CardContent className="space-y-3">
          <div className="grid gap-3 md:grid-cols-3">
            <Input
              value={taskFilter}
              onChange={(e) => setTaskFilter(e.target.value)}
              placeholder="Filter by task id"
            />
            <Input
              value={statusFilter}
              onChange={(e) => setStatusFilter(e.target.value)}
              placeholder="Filter by status"
            />
            <div className="flex items-center gap-2">
              <Button
                onClick={() => {
                  const next = new URLSearchParams()
                  if (taskFilter.trim()) next.set('task_id', taskFilter.trim())
                  if (statusFilter.trim()) next.set('status', statusFilter.trim())
                  pagination.reset()
                  setParams(next)
                }}
              >
                Apply
              </Button>
              <Button
                variant="secondary"
                onClick={() => {
                  setTaskFilter('')
                  setStatusFilter('')
                  pagination.reset()
                  setParams(new URLSearchParams())
                }}
              >
                Clear
              </Button>
            </div>
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Archived executions</CardTitle>
        </CardHeader>
        <CardContent>
          {!q.data ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              {q.isLoading ? 'Loading…' : 'No data'}
            </div>
          ) : q.data.success === false ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              {q.data.message || 'Failed to load execution history'}
            </div>
          ) : rows.length === 0 ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              No archived executions matched the current filters.
            </div>
          ) : (
            <>
              <ExecutionTable
                rows={rows}
                columns={[
                  'execution',
                  'task',
                  'status',
                  'function',
                  'instance',
                  'node',
                  'started',
                  'completed',
                ]}
                renderRowActions={(row) => (
                  <Button
                    variant="destructive"
                    size="sm"
                    disabled={!canDeleteHistory(row.status)}
                    onClick={(event) => {
                      event.stopPropagation()
                      setDeleteError('')
                      setDeleteReason('')
                      setDeleteTarget(row)
                    }}
                  >
                    Delete
                  </Button>
                )}
              />
              <ListPagination
                page={pagination.page}
                pageSize={pagination.pageSize}
                currentCount={rows.length}
                hasNextPage={!!nextPageToken}
                loading={q.isLoading}
                itemLabel="executions"
                onPageChange={(nextPage) => {
                  if (nextPage < pagination.page) {
                    pagination.goPrev()
                    return
                  }
                  if (nextPage > pagination.page) {
                    pagination.goNext(nextPageToken)
                  }
                }}
                onPageSizeChange={pagination.setPageSize}
              />
            </>
          )}
        </CardContent>
      </Card>

      <ReasonConfirmDialog
        open={!!deleteTarget}
        onOpenChange={(open) => {
          if (!open) {
            setDeleteTarget(null)
          }
        }}
        title="Delete execution history"
        description="This permanently removes the archived execution record, logs, captures, and artifacts."
        details={[
          { label: 'Execution', value: deleteTarget?.execution_id || '-' },
          { label: 'Task', value: deleteTarget?.task_id || '-' },
          { label: 'Status', value: deleteTarget?.status || '-' },
        ]}
        reason={deleteReason}
        onReasonChange={setDeleteReason}
        error={deleteError}
        confirmLabel="Delete history"
        confirmingLabel="Deleting…"
        confirming={deleteLoading}
        onConfirm={async () => {
          if (!deleteTarget) return
          setDeleteError('')
          setDeleteLoading(true)
          try {
            const resp = await deleteExecutionHistory({
              execution_id: deleteTarget.execution_id,
            })
            if (!resp.success) {
              setDeleteError(resp.message || 'Delete failed')
              return
            }
            setDeleteTarget(null)
            void q.refetch()
          } catch (err) {
            setDeleteError(
              String((err as { message?: string } | null)?.message || err || 'Delete failed'),
            )
          } finally {
            setDeleteLoading(false)
          }
        }}
      />
    </div>
  )
}
