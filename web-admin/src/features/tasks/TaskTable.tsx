// Present query results without mirroring server state / 展示查询结果，不复制服务端状态。
import { locale, useTranslation } from '@/i18n'
import { Badge } from '@/components/ui/badge'
import { Button } from '@spear/web-ui/button'
import { TaskStatusBadge } from '@/features/shared/status-badges'
import type { TaskSummary } from '@/api/types'
import { cn } from '@/lib/utils'

function formatTs(ts: number) {
  if (!ts) return '-'
  const d = new Date(ts * 1000)
  return d.toLocaleString(locale())
}

function ReplicaHealthBadge(props: {
  status?: string
  reconciling?: boolean
  underprovisioned?: boolean
}) {
  const { t: tr } = useTranslation('tasks')
  if ((props.status || '').toLowerCase() === 'deleting') {
    return <Badge variant="secondary">{tr('cleaning_up')}</Badge>
  }
  if (props.reconciling || props.underprovisioned) {
    return <Badge variant="secondary">{tr('reconciling')}</Badge>
  }
  return <Badge variant="success">{tr('at_target')}</Badge>
}

export function TaskTable({ rows, loading, error, onOpen, onDelete }: {
  rows: TaskSummary[]; loading: boolean; error: boolean
  onOpen: (id: string) => void; onDelete: (task: TaskSummary) => void
}) {
  const { t: tr } = useTranslation('tasks')
  return (
    <div className="overflow-auto rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--background))]">
      <div className="min-w-[960px]">
      <div className="grid grid-cols-[repeat(14,minmax(0,1fr))] gap-2 border-b border-[hsl(var(--border))] bg-[hsl(var(--muted))] px-3 py-2 text-xs font-medium text-[hsl(var(--muted-foreground))]">
        <div className="col-span-3">{tr('task_endpoint')}</div>
        <div className="col-span-2">{tr('status')}</div>
        <div className="col-span-2">{tr('replica_state')}</div>
        <div className="col-span-2">{tr('replica_policy')}</div>
        <div className="col-span-2">{tr('priority')}</div>
        <div className="col-span-3">{tr('registered_actions')}</div>
      </div>

      {rows.length === 0 ? (
        <div className="p-6 text-sm text-[hsl(var(--muted-foreground))]">
          {loading
            ? tr('loading_222')
            : error
              ? tr('failed_to_load_tasks')
              : tr('no_tasks')}
        </div>
      ) : (
        <div className="max-h-[560px] overflow-auto">
          {rows.map((t) => (
            <div
              key={t.task_id}
              onClick={() => {
                onOpen(t.task_id)
              }}
              className={cn(
                'grid w-full grid-cols-[repeat(14,minmax(0,1fr))] items-center gap-2 px-3 py-2 text-left text-sm hover:bg-[hsl(var(--accent))]',
                'border-b border-[hsl(var(--border))] last:border-b-0',
              )}
              role="button"
              tabIndex={0}
              onKeyDown={(e) => {
                if (e.target === e.currentTarget && (e.key === 'Enter' || e.key === ' ')) {
                  e.preventDefault()
                  onOpen(t.task_id)
                }
              }}
              data-testid={`task-row-${t.task_id}`}
            >
              <div className="col-span-3 min-w-0">
                <div className="truncate font-medium">{t.name}</div>
                <div className="truncate text-xs">{tr('project_689')} {t.project_id}</div>
                <div className="mt-1 truncate text-xs text-[hsl(var(--muted-foreground))]">
                  {t.endpoint || t.task_id}
                </div>
                <div className="mt-1 truncate font-mono text-[0.625rem] text-[hsl(var(--muted-foreground))]">
                  {t.task_id}
                </div>
              </div>
              <div className="col-span-2">
                <TaskStatusBadge status={t.status} />
              </div>
              <div className="col-span-2">
                <div className="flex flex-col gap-1">
                  <ReplicaHealthBadge
                    status={t.status}
                    reconciling={t.reconciling}
                    underprovisioned={t.underprovisioned}
                  />
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('active')} {t.active_instances ?? 0} {tr('ready_691')} {t.ready_instances ?? 0}
                  </div>
                </div>
              </div>
              <div className="col-span-2 truncate text-sm text-[hsl(var(--muted-foreground))]">
                <div>{(t.desired_replicas || 1) + ' x ' + (t.scheduling_strategy || 'spread')}</div>
                <div className="text-xs">{tr('target_replicas')}</div>
              </div>
              <div className="col-span-2 text-sm text-[hsl(var(--muted-foreground))]">
                {t.priority}
              </div>
              <div className="col-span-3 flex items-center justify-between gap-2 text-sm text-[hsl(var(--muted-foreground))]">
                <div className="min-w-0 truncate">{formatTs(t.registered_at)}</div>
                <div className="flex items-center gap-2">
                  <Button
                    variant="destructive"
                    size="sm"
                    onClick={(e) => {
                      e.preventDefault()
                      e.stopPropagation()
                      onDelete(t)
                    }}
                    data-testid={`task-delete-${t.task_id}`}
                  >{tr('delete')} </Button>
                </div>
              </div>
            </div>
          ))}
        </div>
      )}
      </div>
    </div>
  )
}
