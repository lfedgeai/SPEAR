// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../../i18n'
import { useMemo, useState } from 'react'
import { Trash2 } from 'lucide-react'
import { useSearchParams } from 'react-router-dom'
import { useQuery } from '@tanstack/react-query'

import { listExecutionHistory } from '@/api/instanceExecution'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { Input } from '@spear/web-ui/input'
import { ExecutionTable } from '@/features/executions/ExecutionTable'
import { ListPagination } from '@/features/shared/ListPagination'
import { useCursorPagination } from '@/features/shared/useCursorPagination'
import { canDeleteHistory, useExecutionDeletion } from './useExecutionDeletion'
import { ExecutionDeleteDialog } from './ExecutionDeleteDialog'
import { ExecutionDeleteResult } from './ExecutionDeleteResult'

type ScopeProps = {
  params: URLSearchParams
  setParams: ReturnType<typeof useSearchParams>[1]
}

export default function ExecutionHistoryPage() {
  const [params, setParams] = useSearchParams()
  // URL changes reset cursors, including browser back/forward navigation.
  // URL 变化时重置游标，包括浏览器前进与后退。
  return <HistoryScope key={params.toString()} params={params} setParams={setParams} />
}

function HistoryScope(props: ScopeProps) {
  const pagination = useCursorPagination(20)
  return <HistoryPage key={`${pagination.pageSize}:${pagination.page}`} {...props} pagination={pagination} />
}

function HistoryPage({ params, setParams, pagination }: ScopeProps & { pagination: ReturnType<typeof useCursorPagination> }) {
  const { t: tr } = useTranslation('executions')
  const [taskFilter, setTaskFilter] = useState(params.get('task_id') || '')
  const [statusFilter, setStatusFilter] = useState(params.get('status') || '')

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
  // 将已应用筛选保存在 URL 中，支持链接分享及浏览器前进、后退。
  const rows = useMemo(() => q.data?.executions || [], [q.data])
  const deletion = useExecutionDeletion(rows, () => q.refetch())
  const nextPageToken = q.data?.next_page_token

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div>
          <div className="text-lg font-semibold">{tr('execution_history')}</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('archived_execution_records_across_tasks_and_replicas')} </div>
        </div>
        <Button variant="secondary" disabled={deletion.busy} onClick={() => q.refetch()}>{tr('refresh')} </Button>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>{tr('filters')}</CardTitle>
        </CardHeader>
        <CardContent className="space-y-3">
          <div className="grid gap-3 md:grid-cols-3">
            <Input
              value={taskFilter}
              onChange={(e) => setTaskFilter(e.target.value)}
              placeholder={tr('filter_by_task_id')}
            />
            <Input
              value={statusFilter}
              onChange={(e) => setStatusFilter(e.target.value)}
              placeholder={tr('filter_by_status')}
            />
            <div className="flex items-center gap-2">
              <Button
                disabled={deletion.busy}
                onClick={() => {
                  deletion.clear()
                  const next = new URLSearchParams()
                  if (taskFilter.trim()) next.set('task_id', taskFilter.trim())
                  if (statusFilter.trim()) next.set('status', statusFilter.trim())
                  pagination.reset()
                  setParams(next)
                }}
              >{tr('apply')} </Button>
              <Button
                variant="secondary"
                disabled={deletion.busy}
                onClick={() => {
                  deletion.clear()
                  setTaskFilter('')
                  setStatusFilter('')
                  pagination.reset()
                  setParams(new URLSearchParams())
                }}
              >{tr('clear')} </Button>
            </div>
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader className="min-h-[68px] justify-center">
          {deletion.selected.length ? (
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="text-sm font-semibold" role="status">
                {tr('batch.selected', { count: deletion.selected.length })}
                <span className="ml-3 text-xs font-normal text-[hsl(var(--muted-foreground))]">{tr('batch.page_only')}</span>
              </div>
              <div className="flex gap-2">
                <Button size="sm" variant="ghost" disabled={deletion.busy} onClick={deletion.clear}>{tr('batch.clear')}</Button>
                <Button size="sm" variant="destructive" disabled={deletion.busy || q.isFetching || q.isError || q.data?.success === false}
                  onClick={() => deletion.requestDelete(deletion.selected)}>
                  <Trash2 className="mr-2 h-4 w-4" />{tr('batch.delete_selected', { count: deletion.selected.length })}
                </Button>
              </div>
            </div>
          ) : <CardTitle>{tr('archived_executions')}</CardTitle>}
        </CardHeader>
        <CardContent className="space-y-3">
          {deletion.result ? <ExecutionDeleteResult result={deletion.result} busy={deletion.busy}
            onDismiss={deletion.dismissResult}
            onRetry={() => deletion.requestDelete(deletion.result!.failed.map(item => item.row))} /> : null}
          {q.isError ? (
            <p role="alert" className="text-sm text-[hsl(var(--destructive))]">{tr('failed_to_load_execution_history')}</p>
          ) : !q.data ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              {q.isLoading ? tr('loading') : tr('no_data')}
            </div>
          ) : q.data.success === false ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              {q.data.message || tr('failed_to_load_execution_history')}
            </div>
          ) : deletion.rows.length === 0 ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('no_archived_executions_matched_the_current_filters')} </div>
          ) : (
            <>
              <ExecutionTable
                rows={deletion.rows}
                selection={{
                  selected: deletion.selectedSet,
                  eligible: new Set(deletion.eligible.map(row => row.execution_id)),
                  disabled: deletion.busy || q.isFetching,
                  onToggle: deletion.toggle, onToggleAll: deletion.toggleAll,
                }}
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
                    disabled={deletion.busy || q.isFetching || !canDeleteHistory(row.status) || deletion.selected.length > 0}
                    title={!canDeleteHistory(row.status) ? tr('batch.ineligible') : undefined}
                    onClick={(event) => {
                      event.stopPropagation()
                      deletion.requestDelete([row], false)
                    }}
                  >{tr('delete')} </Button>
                )}
              />
              <p className="text-xs text-[hsl(var(--muted-foreground))]">{tr('batch.eligibility')}</p>
            </>
          )}
          {q.data?.success && !q.isError ? (
            <fieldset disabled={deletion.busy} className="min-w-0">
              <ListPagination
                page={pagination.page}
                pageSize={pagination.pageSize}
                currentCount={deletion.rows.length}
                hasNextPage={!!nextPageToken}
                loading={q.isFetching || deletion.busy}
                itemLabel="executions"
                onPageChange={(nextPage) => {
                  if (deletion.busy) return
                  if (nextPage < pagination.page) {
                    pagination.goPrev()
                    return
                  }
                  if (nextPage > pagination.page) {
                    pagination.goNext(nextPageToken)
                  }
                }}
                onPageSizeChange={size => { if (!deletion.busy) pagination.setPageSize(size) }}
              />
            </fieldset>
          ) : null}
        </CardContent>
      </Card>

      <ExecutionDeleteDialog target={deletion.target} busy={deletion.busy}
        onCancel={deletion.cancel} onConfirm={deletion.confirm} />
    </div>
  )
}
