// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { locale, i18n, useTranslation } from '../../i18n'
import { useState } from 'react'
import { Link, useNavigate, useParams } from 'react-router-dom'
import { useQuery } from '@tanstack/react-query'

import { destroyInstance } from '@/api/control'
import { getTaskDetail } from '@/api/tasks'
import type { TaskDetail as TaskDetailResponse } from '@/api/types'
import { Badge } from '@/components/ui/badge'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { ReasonConfirmDialog } from '@/features/shared/ReasonConfirmDialog'
import {
  TaskInstanceSummaryCards,
  TaskInstancesPanel,
} from '@/features/tasks/TaskInstancesSection'
import { summarizeTaskInstances } from '@/features/tasks/taskInstanceSummary'
import { useTaskInstances } from '@/features/tasks/useTaskInstances'

function formatSec(ts: number | undefined) {
  if (!ts) return '-'
  return new Date(ts * 1000).toLocaleString(locale())
}

export default function TaskInstancesPage() {
  const { t: tr } = useTranslation('tasks')
  const { taskId } = useParams()
  const id = taskId || ''
  const navigate = useNavigate()
  const [destroyOpen, setDestroyOpen] = useState(false)
  const [destroyTarget, setDestroyTarget] = useState<{ instanceId: string; nodeUuid: string } | null>(
    null,
  )
  const [destroyReason, setDestroyReason] = useState('')
  const [destroyLoading, setDestroyLoading] = useState(false)
  const [destroyError, setDestroyError] = useState('')

  const taskQuery = useQuery({
    queryKey: ['task-detail', id],
    queryFn: () => getTaskDetail(id),
    enabled: !!id,
  })

  const task = (taskQuery.data as TaskDetailResponse | undefined)?.task || null
  const {
    query: instancesQuery,
    displayedInstances,
    destroyPendingIds,
    loadErrorMessage,
    markDestroyPending,
  } = useTaskInstances(id)
  const summary = summarizeTaskInstances(displayedInstances)
  const isDeleting = (task?.status || '').toLowerCase() === 'deleting'

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div>
          <div className="text-lg font-semibold">{tr('task_instances')}</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">
            <Link to="/tasks" className="hover:underline">{tr('tasks')} </Link>
            <span className="mx-2">/</span>
            <Link to={`/tasks/${encodeURIComponent(id)}`} className="font-mono text-xs hover:underline">
              {id}
            </Link>
            <span className="mx-2">/</span>
            <span className="font-mono text-xs">{tr('instances')}</span>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <Link to={`/tasks/${encodeURIComponent(id)}`}>
            <Button variant="secondary">{tr('back_to_task')}</Button>
          </Link>
          <Button
            variant="secondary"
            onClick={() => {
              taskQuery.refetch()
              instancesQuery.refetch()
            }}
          >{tr('refresh')} </Button>
        </div>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>{tr('replica_overview')}</CardTitle>
        </CardHeader>
        <CardContent className="space-y-4">
          <TaskInstanceSummaryCards instances={displayedInstances} />
          {task ? (
            <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4 text-sm">
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('task')}</div>
                <div>{task.name || task.task_id}</div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('desired_replicas')}</div>
                <div>{task.desired_replicas ?? 0}</div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('endpoint')}</div>
                <div className="font-mono text-xs">{task.endpoint || '-'}</div>
              </div>
              <div>
                <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('task_status')}</div>
                <div>{task.status || '-'}</div>
              </div>
            </div>
          ) : null}
          {isDeleting ? (
            <div className="rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--muted))] p-3">
              <div className="flex items-center justify-between gap-3">
                <div>
                  <div className="text-sm font-medium">{tr('cleanup_progress')}</div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('task_deletion_waits_for_all_remaining_runtime_replicas_to_drain_and_stop')} </div>
                </div>
                <Badge variant={summary.total === 0 ? 'success' : 'secondary'}>
                  {summary.total === 0 ? tr('instances_cleared') : tr('cleanup_pending')}
                </Badge>
              </div>
              <div className="mt-3 grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('instances_remaining')}</div>
                  <div className="mt-1 text-lg font-semibold">{summary.total}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('active_executions_remaining')} </div>
                  <div className="mt-1 text-lg font-semibold">{summary.activeExecutions}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('deletion_requested')}</div>
                  <div className="mt-1 text-sm">{formatSec(task?.deletion_requested_at)}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('deletion_reason')}</div>
                  <div className="mt-1 text-sm">{task?.deletion_reason || '-'}</div>
                </div>
              </div>
            </div>
          ) : null}
        </CardContent>
      </Card>

      <TaskInstancesPanel
        title={tr('all_instances_for_this_task')}
        instances={displayedInstances}
        emptyMessage={i18n.t('tasks:message_no_replicas_are_currently_reported_for_this_task')}
        destroyPendingIds={destroyPendingIds}
        onSelectInstance={(instanceId) =>
          navigate(`/instances/${encodeURIComponent(instanceId)}`)
        }
        onDestroy={(row) => {
          setDestroyError('')
          setDestroyReason('')
          setDestroyTarget({
            instanceId: row.instance_id,
            nodeUuid: row.node_uuid,
          })
          setDestroyOpen(true)
        }}
        isLoading={instancesQuery.isLoading}
        hasData={!!instancesQuery.data}
        loadErrorMessage={
          instancesQuery.data?.pages.some((p) => !p.success)
            ? loadErrorMessage || i18n.t('tasks:message_failed_to_load_instances')
            : undefined
        }
        helpText={i18n.t('tasks:message_this_page_shows_task_scoped_runtime_replicas_use_it_to_confirm_convergence_and_c')}
        hasNextPage={instancesQuery.hasNextPage}
        isFetchingNextPage={instancesQuery.isFetchingNextPage}
        onLoadMore={() => instancesQuery.fetchNextPage()}
      />

      <ReasonConfirmDialog
        open={destroyOpen}
        onOpenChange={setDestroyOpen}
        title={tr('destroy_replica')}
        description={tr('this_removes_one_replica_instance_running_executions_on_it_will_be_terminat')}
        details={[
          { label: i18n.t('tasks:message_instance'), value: destroyTarget?.instanceId || '-' },
          { label: i18n.t('tasks:message_node'), value: destroyTarget?.nodeUuid || '-' },
        ]}
        reason={destroyReason}
        onReasonChange={setDestroyReason}
        error={destroyError}
        confirmLabel={i18n.t('tasks:message_destroy')}
        confirmingLabel={i18n.t('tasks:message_destroying')}
        confirmDisabled={!destroyTarget}
        confirming={destroyLoading}
        onConfirm={async () => {
          if (!destroyTarget) return
          setDestroyLoading(true)
          setDestroyError('')
          try {
            const res = await destroyInstance({
              instance_id: destroyTarget.instanceId,
              node_uuid: destroyTarget.nodeUuid,
              reason: destroyReason.trim() || undefined,
            })
            if (!res.success) throw new Error(res.message || i18n.t('tasks:message_destroy_failed'))
            markDestroyPending(destroyTarget.instanceId)
            setDestroyOpen(false)
            setDestroyTarget(null)
            setDestroyReason('')
            instancesQuery.refetch()
          } catch (e) {
            setDestroyError((e as Error).message)
          } finally {
            setDestroyLoading(false)
          }
        }}
      />
    </div>
  )
}
