// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { locale, i18n, useTranslation } from '../../i18n'
import { useState } from 'react'
import { Link, useNavigate, useParams } from 'react-router-dom'
import { useQuery } from '@tanstack/react-query'

import { destroyInstance } from '@/api/control'
import { getTaskDetail } from '@/api/tasks'
import type {
  TaskDetail as TaskDetailResponse,
  TaskExecutableReference,
  TaskOperationalState,
} from '@/api/types'
import { Badge } from '@/components/ui/badge'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { ReasonConfirmDialog } from '@/features/shared/ReasonConfirmDialog'
import { TaskStatusBadge } from '@/features/shared/status-badges'
import { TaskInstancesPanel } from '@/features/tasks/TaskInstancesSection'
import { summarizeTaskInstances } from '@/features/tasks/taskInstanceSummary'
import DeleteTaskDialog from '@/features/tasks/DeleteTaskDialog'
import { TaskGatewayRuntimePanel } from '@/features/tasks/TaskGatewayRuntimePanel'
import { useTaskInstances } from '@/features/tasks/useTaskInstances'

function formatSec(ts: number | undefined) {
  if (!ts) return '-'
  return new Date(ts * 1000).toLocaleString(locale())
}

function formatMs(ts: number | undefined) {
  if (!ts) return '-'
  return new Date(ts).toLocaleString(locale())
}

function formatExecutableReference(reference: TaskExecutableReference | undefined) {
  if (!reference) return '-'
  if (reference.kind === 'object') return `object:${reference.object_key}`
  return reference.uri || '-'
}

function readinessBadgeVariant(readiness: string | undefined) {
  switch ((readiness || '').toLowerCase()) {
    case 'ready':
      return 'success' as const
    case 'blocked':
      return 'destructive' as const
    case 'degraded':
      return 'secondary' as const
    default:
      return 'secondary' as const
  }
}

function readinessLabel(state: TaskOperationalState | null | undefined) {
  return (state?.readiness || 'unknown').toLowerCase()
}

export default function TaskDetailPage() {
  const { t: tr } = useTranslation('tasks')
  const { taskId } = useParams()
  const id = taskId || ''
  const navigate = useNavigate()
  const [destroyOpen, setDestroyOpen] = useState(false)
  const [destroyTarget, setDestroyTarget] = useState<{ instanceId: string; nodeUuid: string } | null>(null)
  const [destroyReason, setDestroyReason] = useState('')
  const [destroyLoading, setDestroyLoading] = useState(false)
  const [destroyError, setDestroyError] = useState('')
  const [deleteOpen, setDeleteOpen] = useState(false)

  const taskQuery = useQuery({
    queryKey: ['task-detail', id],
    queryFn: () => getTaskDetail(id),
    enabled: !!id,
  })

  const {
    query: instancesQuery,
    instances,
    displayedInstances,
    destroyPendingIds,
    loadErrorMessage,
    markDestroyPending,
  } = useTaskInstances(id)

  const title = i18n.t('tasks:format_task_v0', { v0: id })
  const task = (taskQuery.data as TaskDetailResponse | undefined)?.task || null
  const taskName = task?.name || ''
  const desiredReplicas = task?.desired_replicas ?? 0
  const activeReplicas = instances.length
  const readyReplicas = instances.filter((row) => {
    const status = row.status.toLowerCase()
    return status === 'running' || status === 'idle'
  }).length
  const isReconciling = desiredReplicas > activeReplicas
  const taskCapabilities = (task?.capabilities || []).filter(Boolean)
  const resultUris = (task?.result_uris || []).filter(Boolean)
  const operationalState = task?.operational_state || null
  const operationalDetails = operationalState?.details
    ? Object.entries(operationalState.details).filter(([, value]) => !!value)
    : []
  const instanceSummary = summarizeTaskInstances(displayedInstances)
  const isDeleting = (task?.status || '').toLowerCase() === 'deleting'
  const reconcileBadgeLabel = isDeleting ? i18n.t('tasks:message_cleaning_up') : isReconciling ? 'reconciling' : i18n.t('tasks:message_at_target')
  const reconcileBadgeVariant = isDeleting || isReconciling ? 'secondary' : 'success'

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div>
          <div className="text-lg font-semibold">{title}</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">
            <Link
              to="/tasks"
              className="text-[hsl(var(--muted-foreground))] hover:underline"
            >{tr('tasks')} </Link>
            <span className="mx-2">/</span>
            <span className="font-mono text-xs">{id}</span>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <Link to={`/executions?task_id=${encodeURIComponent(id)}`}>
            <Button variant="secondary" disabled={!taskQuery.data?.found}>{tr('execution_history')} </Button>
          </Link>
          <Button
            variant="destructive"
            onClick={() => setDeleteOpen(true)}
            disabled={!taskQuery.data?.found}
          >{tr('delete')} </Button>
          <Button variant="secondary" onClick={() => taskQuery.refetch()}>{tr('refresh')} </Button>
        </div>
      </div>

      <Card>
        <CardHeader>
          <div className="flex items-center justify-between">
            <CardTitle>{tr('replica_status')}</CardTitle>
            <Button variant="secondary" onClick={() => taskQuery.refetch()}>{tr('refresh')} </Button>
          </div>
        </CardHeader>
        <CardContent>
          {taskQuery.isLoading ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('loading')}</div>
          ) : taskQuery.isError ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('failed_to_load_task_detail')} </div>
          ) : taskQuery.data?.found && task ? (
            <div className="space-y-4">
              <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
                <div className="rounded-[var(--radius)] border border-[hsl(var(--border))] p-3">
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('task_status')}</div>
                  <div className="mt-2">
                    <TaskStatusBadge status={task.status} />
                  </div>
                </div>
                <div className="rounded-[var(--radius)] border border-[hsl(var(--border))] p-3">
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('desired_replicas')}</div>
                  <div className="mt-2 text-2xl font-semibold">{desiredReplicas}</div>
                </div>
                <div className="rounded-[var(--radius)] border border-[hsl(var(--border))] p-3">
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('active_replicas')}</div>
                  <div className="mt-2 text-2xl font-semibold">{activeReplicas}</div>
                  <div className="mt-1 text-xs text-[hsl(var(--muted-foreground))]">{tr('ready')} {readyReplicas}
                  </div>
                </div>
                <div className="rounded-[var(--radius)] border border-[hsl(var(--border))] p-3">
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('reconcile_state')}</div>
                  <div className="mt-2">
                    <Badge variant={reconcileBadgeVariant}>
                      {reconcileBadgeLabel}
                    </Badge>
                  </div>
                </div>
                <div className="rounded-[var(--radius)] border border-[hsl(var(--border))] p-3">
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('operational_readiness')} </div>
                  <div className="mt-2">
                    <Badge variant={readinessBadgeVariant(operationalState?.readiness)}>
                      {readinessLabel(operationalState)}
                    </Badge>
                  </div>
                </div>
              </div>

              <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
                <div>
                  {/* Ownership is explicit, not inferred from task metadata / 显式归属，不从元数据推断 */}
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('project')}</div>
                  <Link to={`/tasks?project_id=${encodeURIComponent(task.project_id)}`}>{task.project_id}</Link>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('task_id')}</div>
                  <div className="font-mono text-xs">{task.task_id}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('endpoint')}</div>
                  <div className="font-mono text-xs">{task.endpoint || '-'}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('version')}</div>
                  <div className="text-sm">{task.version || '-'}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('priority')}</div>
                  <div className="text-sm">{task.priority || '-'}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('scheduling')}</div>
                  <div className="text-sm">{String(task.scheduling_strategy || '-')}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('last_heartbeat')}</div>
                  <div className="text-sm">{formatSec(task.last_heartbeat)}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('registered')}</div>
                  <div className="text-sm">{formatSec(task.registered_at)}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('executable')}</div>
                  <div className="text-sm">{task.executable_type || '-'}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('executable_source')}</div>
                  <div className="break-all font-mono text-xs">
                    {formatExecutableReference(task.executable_reference)}
                  </div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('last_result')}</div>
                  <div className="text-sm">{task.last_result_status || '-'}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('failure_class')}</div>
                  <div className="text-sm">{operationalState?.failure_class || '-'}</div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('last_checked')}</div>
                  <div className="text-sm">{formatMs(operationalState?.checked_at_ms)}</div>
                </div>
              </div>

              {task.description ? (
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('description')}</div>
                  <div className="text-sm">{task.description}</div>
                </div>
              ) : null}

              {taskCapabilities.length > 0 ? (
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('capabilities')}</div>
                  <div className="mt-2 flex flex-wrap gap-2">
                    {taskCapabilities.map((capability) => (
                      <Badge key={capability} variant="secondary">
                        {capability}
                      </Badge>
                    ))}
                  </div>
                </div>
              ) : null}

              {resultUris.length > 0 ? (
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('result_uris')}</div>
                  <div className="mt-2 space-y-1">
                    {resultUris.map((uri) => (
                      <div key={uri} className="font-mono text-xs">
                        {uri}
                      </div>
                    ))}
                  </div>
                </div>
              ) : null}

              {operationalState ? (
                <div className="rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--muted))] p-3">
                  <div className="flex items-center justify-between gap-3">
                    <div>
                      <div className="text-sm font-medium">{tr('operational_state')}</div>
                      <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('dependency_validation_stays_separate_from_lifecycle_status_so_blocked_tasks')} </div>
                    </div>
                    {operationalState.bootstrap_blocked ? (
                      <Badge variant="destructive">{tr('bootstrap_blocked')}</Badge>
                    ) : (
                      <Badge variant="secondary">{tr('bootstrap_allowed')}</Badge>
                    )}
                  </div>
                  <div className="mt-3 grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
                    <div>
                      <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('readiness')}</div>
                      <div className="mt-1">
                        <Badge variant={readinessBadgeVariant(operationalState.readiness)}>
                          {readinessLabel(operationalState)}
                        </Badge>
                      </div>
                    </div>
                    <div>
                      <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('failure_class')} </div>
                      <div className="mt-1 text-sm">{operationalState.failure_class || '-'}</div>
                    </div>
                    <div>
                      <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('validation_time')} </div>
                      <div className="mt-1 text-sm">{formatMs(operationalState.checked_at_ms)}</div>
                    </div>
                  </div>
                  <div className="mt-3">
                    <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('message')}</div>
                    <div className="mt-1 text-sm">{operationalState.message || '-'}</div>
                  </div>
                  {operationalDetails.length > 0 ? (
                    <div className="mt-3">
                      <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('details')}</div>
                      <div className="mt-2 space-y-1">
                        {operationalDetails.map(([key, value]) => (
                          <div key={key} className="font-mono text-xs">
                            {key}: {value}
                          </div>
                        ))}
                      </div>
                    </div>
                  ) : null}
                </div>
              ) : null}

              {isDeleting ? (
                <div className="rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--muted))] p-3">
                  <div className="flex items-center justify-between gap-3">
                    <div>
                      <div className="text-sm font-medium">{tr('cleanup_status')}</div>
                      <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('runtime_cleanup_is_in_progress_task_deletion_completes_after_all_active_rep')} </div>
                    </div>
                    <Badge variant={instanceSummary.total === 0 ? 'success' : 'secondary'}>
                      {instanceSummary.total === 0 ? tr('runtime_cleaned') : tr('cleanup_pending')}
                    </Badge>
                  </div>
                  <div className="mt-3 grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
                    <div>
                      <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('instances_remaining')} </div>
                      <div className="mt-1 text-lg font-semibold">{instanceSummary.total}</div>
                    </div>
                    <div>
                      <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('active_executions_remaining')} </div>
                      <div className="mt-1 text-lg font-semibold">
                        {instanceSummary.activeExecutions}
                      </div>
                    </div>
                    <div>
                      <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('deletion_requested')} </div>
                      <div className="mt-1 text-sm">{formatSec(task.deletion_requested_at)}</div>
                    </div>
                    <div>
                      <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('deletion_reason')} </div>
                      <div className="mt-1 text-sm">{task.deletion_reason || '-'}</div>
                    </div>
                  </div>
                </div>
              ) : null}
            </div>
          ) : (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('not_found')}</div>
          )}
        </CardContent>
      </Card>

      <TaskInstancesPanel
        title={tr('current_replicas')}
        headerActions={
          <>
            <Link to={`/tasks/${encodeURIComponent(id)}/instances`}>
              <Button variant="secondary">{tr('view_all_instances')}</Button>
            </Link>
            <Button
              variant="secondary"
              onClick={() => {
                instancesQuery.refetch()
              }}
            >{tr('refresh')} </Button>
          </>
        }
        instances={displayedInstances}
        showSummaryCards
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
        helpText={i18n.t('tasks:message_destroying_a_replica_terminates_its_running_execution_if_this_task_still_needs_r')}
        hasNextPage={instancesQuery.hasNextPage}
        isFetchingNextPage={instancesQuery.isFetchingNextPage}
        onLoadMore={() => instancesQuery.fetchNextPage()}
      />

      {taskQuery.data?.found && task ? (
        <TaskGatewayRuntimePanel taskId={id} endpoint={task.endpoint || undefined} />
      ) : null}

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
            void instancesQuery.refetch()
          } catch (e) {
            setDestroyError((e as Error).message)
          } finally {
            setDestroyLoading(false)
          }
        }}
      />
      <DeleteTaskDialog
        open={deleteOpen}
        onOpenChange={setDeleteOpen}
        taskId={id}
        taskName={taskName}
        onDeleted={() => {
          setDeleteOpen(false)
          navigate('/tasks')
        }}
      />
    </div>
  )
}
