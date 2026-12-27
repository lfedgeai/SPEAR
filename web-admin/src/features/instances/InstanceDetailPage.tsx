// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { locale, i18n, useTranslation } from '../../i18n'
import { useEffect, useMemo, useState } from 'react'
import { Link, useNavigate, useParams } from 'react-router-dom'
import { useInfiniteQuery, useQuery } from '@tanstack/react-query'

import { destroyInstance } from '@/api/control'
import { getInstance, listInstanceExecutions } from '@/api/instanceExecution'
import type { ExecutionSummary } from '@/api/types'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { ExecutionTable } from '@/features/executions/ExecutionTable'
import { ReasonConfirmDialog } from '@/features/shared/ReasonConfirmDialog'
import { InstanceStatusBadge } from '@/features/shared/status-badges'

function formatMs(ts: number) {
  if (!ts) return '-'
  return new Date(ts).toLocaleString(locale())
}

export default function InstanceDetailPage() {
  const { t: tr } = useTranslation('instances')
  const { instanceId } = useParams()
  const id = instanceId || ''
  const navigate = useNavigate()
  const [destroyOpen, setDestroyOpen] = useState(false)
  const [destroyReason, setDestroyReason] = useState('')
  const [destroyLoading, setDestroyLoading] = useState(false)
  const [destroyError, setDestroyError] = useState('')
  const [destroyRequested, setDestroyRequested] = useState(false)

  const instanceQuery = useQuery({
    queryKey: ['instance-detail', id],
    queryFn: () => getInstance(id),
    enabled: !!id,
    retry: false,
    refetchInterval: destroyRequested ? 1_500 : 15_000,
  })

  const executionsQuery = useInfiniteQuery({
    queryKey: ['instance-executions', id],
    queryFn: ({ pageParam }) =>
      listInstanceExecutions({
        instance_id: id,
        limit: 50,
        page_token: pageParam || undefined,
      }),
    enabled: !!id,
    initialPageParam: '',
    getNextPageParam: (lastPage) => {
      if (!lastPage.success) return undefined
      return lastPage.next_page_token || undefined
    },
  })

  const rows: ExecutionSummary[] = useMemo(() => {
    const pages = executionsQuery.data?.pages || []
    const all: ExecutionSummary[] = []
    for (const p of pages) {
      if (!p.success) continue
      all.push(...(p.executions || []))
    }
    return all
  }, [executionsQuery.data])
  const executionRetention = useMemo(() => {
    const firstPage = executionsQuery.data?.pages[0]
    return {
      retentionLimited: Boolean(firstPage?.retention_limited),
      evictedBeforeStartedAtMs: firstPage?.evicted_before_started_at_ms || 0,
      retentionLimit: firstPage?.retention_limit || 0,
    }
  }, [executionsQuery.data])

  const inferredTaskId = useMemo(() => rows[0]?.task_id || '', [rows])

  const liveInstance = useMemo(() => {
    const data = instanceQuery.data
    if (!data || !data.success || !data.found || !data.instance) return null
    return data.instance
  }, [instanceQuery.data])

  const isInstanceActive = Boolean(instanceQuery.data?.success && instanceQuery.data?.active)
  const resolvedNodeUuid = liveInstance?.node_uuid || ''
  const resolvedTaskId = liveInstance?.task_id || inferredTaskId
  const currentStatus =
    destroyRequested && isInstanceActive
      ? 'terminating'
      : liveInstance?.status || (instanceQuery.data?.found ? 'terminated' : 'absent')

  useEffect(() => {
    if (!destroyRequested) return
    if (!instanceQuery.data?.success) return
    if (instanceQuery.data.found && instanceQuery.data.active) return
    if (resolvedTaskId) {
      navigate(`/tasks/${encodeURIComponent(resolvedTaskId)}`, { replace: true })
    }
  }, [destroyRequested, resolvedTaskId, instanceQuery.data, navigate])

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div>
          <div className="text-lg font-semibold">{tr('instance')}</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">
            <Link to="/tasks" className="hover:underline">{tr('tasks')} </Link>
            <span className="mx-2">/</span>
            <span className="font-mono text-xs">{id}</span>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <Button
            variant="destructive"
            onClick={() => {
              setDestroyError('')
              setDestroyReason('')
              setDestroyOpen(true)
            }}
            disabled={!isInstanceActive || !resolvedNodeUuid || destroyRequested}
          >
            {destroyRequested ? tr('destroying') : tr('destroy')}
          </Button>
          {resolvedTaskId ? (
            <Link to={`/tasks/${encodeURIComponent(resolvedTaskId)}`}>
              <Button variant="secondary">{tr('view_task')}</Button>
            </Link>
          ) : null}
          <Button
            variant="secondary"
            onClick={() => {
              void instanceQuery.refetch()
              void executionsQuery.refetch()
            }}
          >{tr('refresh')} </Button>
        </div>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>{tr('replica_state')}</CardTitle>
        </CardHeader>
        <CardContent>
          <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
            <div>
              <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('replica_status')}</div>
              <div className="mt-2">
                <InstanceStatusBadge status={currentStatus} />
              </div>
            </div>
            <div>
              <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('task')}</div>
              <div className="font-mono text-xs">
                {resolvedTaskId ? (
                  <Link to={`/tasks/${encodeURIComponent(resolvedTaskId)}`} className="hover:underline">
                    {resolvedTaskId}
                  </Link>
                ) : (
                  '-'
                )}
            </div>
            </div>
            <div>
              <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('node')}</div>
              <div className="font-mono text-xs">{resolvedNodeUuid || '-'}</div>
            </div>
            <div>
              <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('current_execution')}</div>
              <div className="font-mono text-xs">
                {liveInstance?.current_execution_id ? (
                  <Link
                    to={`/executions/${encodeURIComponent(liveInstance.current_execution_id)}`}
                    className="hover:underline"
                  >
                    {liveInstance.current_execution_id}
                  </Link>
                ) : (
                  '-'
                )}
              </div>
            </div>
            <div>
              <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('last_seen')}</div>
              <div className="text-sm">{liveInstance ? formatMs(liveInstance.last_seen_ms) : '-'}</div>
            </div>
            <div>
              <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('created')}</div>
              <div className="text-sm">{liveInstance ? formatMs(liveInstance.created_at_ms) : '-'}</div>
            </div>
            <div>
              <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('updated')}</div>
              <div className="text-sm">{liveInstance ? formatMs(liveInstance.updated_at_ms) : '-'}</div>
            </div>
          </div>
          {isInstanceActive ? (
            <div className="mt-3 text-sm text-[hsl(var(--muted-foreground))]">{tr('this_instance_is_one_replica_of_the_task_destroying_it_terminates_running_e')} </div>
          ) : null}
          {!isInstanceActive ? (
            <div className="mt-3 text-sm text-[hsl(var(--muted-foreground))]">{tr('this_replica_is_no_longer_active_on_the_node_historical_executions_may_stil')} </div>
          ) : null}
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>{tr('executions_on_this_replica')}</CardTitle>
        </CardHeader>
        <CardContent>
          {executionRetention.retentionLimited ? (
            <div className="mb-3 rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--muted))] p-3 text-xs text-[hsl(var(--muted-foreground))]">{tr('this_execution_list_is_a_bounded_hot_view_older_executions_before')}{' '}
              {formatMs(executionRetention.evictedBeforeStartedAtMs)} {tr('may_already_be_evicted_retention_limit')} {executionRetention.retentionLimit}.
              {resolvedTaskId ? (
                <>
                  {' '}{tr('for_broader_history_open')}{' '}
                  <Link
                    to={`/executions?task_id=${encodeURIComponent(resolvedTaskId)}`}
                    className="text-[hsl(var(--primary))] hover:underline"
                  >{tr('execution_history')} </Link>
                  .
                </>
              ) : null}
            </div>
          ) : null}
          {!executionsQuery.data ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              {executionsQuery.isLoading ? tr('loading') : tr('no_data')}
            </div>
          ) : executionsQuery.data.pages.some((p) => !p.success) ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              {executionsQuery.data.pages.find((p) => !p.success)?.message ||
                tr('failed_to_load_executions')}
            </div>
          ) : rows.length === 0 ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('no_executions')}</div>
          ) : (
            <ExecutionTable
              rows={rows}
              columns={['execution', 'status', 'function', 'started', 'completed', 'duration']}
              onRowClick={(row) =>
                navigate(`/executions/${encodeURIComponent(row.execution_id)}`)
              }
            />
          )}

          {executionsQuery.hasNextPage ? (
            <div className="mt-3">
              <Button
                variant="secondary"
                onClick={() => executionsQuery.fetchNextPage()}
                disabled={!executionsQuery.hasNextPage || executionsQuery.isFetchingNextPage}
              >
                {executionsQuery.isFetchingNextPage ? tr('loading') : tr('load_more')}
              </Button>
            </div>
          ) : null}
        </CardContent>
      </Card>

      <ReasonConfirmDialog
        open={destroyOpen}
        onOpenChange={setDestroyOpen}
        title={tr('destroy_replica')}
        description={tr('this_removes_one_replica_instance_running_executions_on_it_will_be_terminat')}
        details={[
          { label: i18n.t('instances:message_instance'), value: id },
          { label: i18n.t('instances:message_node'), value: resolvedNodeUuid || '-' },
        ]}
        reason={destroyReason}
        onReasonChange={setDestroyReason}
        error={destroyError}
        confirmLabel={i18n.t('instances:message_destroy')}
        confirmingLabel={i18n.t('instances:message_destroying')}
        confirmDisabled={!isInstanceActive || !resolvedNodeUuid}
        confirming={destroyLoading}
        onConfirm={async () => {
          if (!isInstanceActive || !resolvedNodeUuid) return
          setDestroyError('')
          setDestroyLoading(true)
          try {
            const resp = await destroyInstance({
              instance_id: id,
              node_uuid: resolvedNodeUuid,
              reason: destroyReason.trim() ? destroyReason.trim() : undefined,
            })
            if (!resp.success) {
              setDestroyError(resp.message || i18n.t('instances:message_destroy_failed'))
              return
            }
            setDestroyRequested(true)
            setDestroyOpen(false)
            void instanceQuery.refetch()
            void executionsQuery.refetch()
          } catch (err) {
            setDestroyError(
              String((err as { message?: string } | null)?.message || err || i18n.t('instances:message_destroy_failed')),
            )
          } finally {
            setDestroyLoading(false)
          }
        }}
      />
    </div>
  )
}
