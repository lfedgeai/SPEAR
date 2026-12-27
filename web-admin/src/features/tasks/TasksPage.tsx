import { i18n, useTranslation } from '@/i18n'
import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Plus, Search } from 'lucide-react'
import { useNavigate, useSearchParams } from 'react-router-dom'
import { listTasks } from '@/api/tasks'
import type { TaskSummary } from '@/api/types'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { Input } from '@spear/web-ui/input'
import ProjectSelect from '@/features/projects/ProjectSelect'
import { ListPagination } from '@/features/shared/ListPagination'
import { ListSummary } from '@/features/shared/ListSummary'
import { useListTotal } from '@/features/shared/useListTotal'
import TaskTemplatePickerDialog from '@/features/tasks/TaskTemplatePickerDialog'
import type { TaskTemplateId } from './taskTemplates'
import CreateTaskDialog from './create/CreateTaskDialog'
import { TaskTable } from './TaskTable'
import DeleteTaskDialog from '@/features/tasks/DeleteTaskDialog'

/** Reuse the full task workflow inside a fixed project directory / 在固定项目目录中复用完整任务流程 */
export default function TasksPage(props: { projectId?: string }) {
  const { t: tr } = useTranslation('tasks')
  const navigate = useNavigate()
  const [searchParams, setSearchParams] = useSearchParams()
  const projectId = props.projectId ?? searchParams.get('project_id') ?? ''
  const [q, setQ] = useState('')
  const [pageSize, setPageSize] = useState(20)
  const [page, setPage] = useState(1)
  const [creation, setCreation] = useState<'picker' | TaskTemplateId | null>(null)
  const [deletingTask, setDeletingTask] = useState<TaskSummary | null>(null)

  const tasksQuery = useQuery({
    queryKey: ['tasks', projectId, q, pageSize, page],
    queryFn: () =>
      listTasks({
        project_id: projectId || undefined,
        q,
        sort_by: 'registered_at',
        order: 'desc',
        limit: pageSize,
        offset: (page - 1) * pageSize,
      }),
    refetchInterval: 15_000,
  })

  const rows = tasksQuery.data?.tasks || []
  // Keep project scope, but omit search and pagination from the summary.
  // 概况保留项目范围，不受搜索和分页影响。
  const overall = useListTotal(['tasks', projectId], async () =>
    (await listTasks({ project_id: projectId || undefined, limit: 1 })).total_count)
  const total = tasksQuery.data?.total_count ?? 0
  const currentPage = Math.max(1, Math.min(page, Math.ceil(Math.max(total, 1) / pageSize)))
  const title = i18n.t('tasks:format_tasks_v0_v1', { v0: rows.length, v1: total })

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0 flex-1 basis-64">
          <div className="text-lg font-semibold">{tr('tasks')}</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('observe_workload_specs_replica_targets_and_current_replica_convergence')} </div>
        </div>
        <div className="flex items-center gap-2">
          <Button variant="secondary" onClick={() => Promise.all([tasksQuery.refetch(), overall.refetch()])}>{tr('refresh')} </Button>
          <Button onClick={() => setCreation('picker')} data-testid="tasks-open-create">
            <Plus className="h-4 w-4" />{tr('create')} </Button>
        </div>
      </div>

      <ListSummary total={overall.data} loading={overall.isPending} error={overall.isError}
        scope={tr(projectId ? 'shared:summary.scopes.projectTasks' : 'shared:summary.scopes.tasks')} />
      <Card>
        <CardHeader>
          <CardTitle>{title}</CardTitle>
        </CardHeader>
        <CardContent>
          {props.projectId === undefined ? <div className="mb-3 max-w-md">
            <ProjectSelect value={projectId} allowAll onChange={id => {
              setSearchParams(previous => {
                const next = new URLSearchParams(previous)
                if (id) next.set('project_id', id)
                else next.delete('project_id')
                return next
              })
              setPage(1)
            }} />
          </div> : null}
          <div className="mb-3 flex items-center gap-2">
            <div className="relative w-full max-w-md">
              <Search className="absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-[hsl(var(--muted-foreground))]" />
              <Input
                value={q}
                onChange={(e) => {
                  setQ(e.target.value)
                  setPage(1)
                }}
                placeholder={tr('search_task_name_endpoint')}
                className="pl-9"
              />
            </div>
          </div>

          <TaskTable rows={rows} loading={tasksQuery.isLoading} error={tasksQuery.isError}
            onOpen={id => navigate(`/tasks/${encodeURIComponent(id)}`)} onDelete={setDeletingTask} />
          <ListPagination
            page={currentPage}
            pageSize={pageSize}
            currentCount={rows.length}
            totalCount={total}
            loading={tasksQuery.isLoading}
            itemLabel="tasks"
            onPageChange={setPage}
            onPageSizeChange={(nextPageSize) => {
              setPageSize(nextPageSize)
              setPage(1)
            }}
          />
        </CardContent>
      </Card>

      <TaskTemplatePickerDialog open={creation === 'picker'}
        onOpenChange={open => setCreation(open ? 'picker' : null)} onSelectTemplate={setCreation} />
      {creation && creation !== 'picker' && <CreateTaskDialog key={projectId} projectId={projectId}
        templateId={creation} onClose={() => setCreation(null)} onBack={() => setCreation('picker')}
        onCreated={() => setCreation(null)} />}
      <DeleteTaskDialog
        open={!!deletingTask}
        onOpenChange={(open) => {
          if (!open) setDeletingTask(null)
        }}
        taskId={deletingTask?.task_id || ''}
        taskName={deletingTask?.name}
        onDeleted={() => {
          setDeletingTask(null)
          void tasksQuery.refetch()
          void overall.refetch()
        }}
      />
    </div>
  )
}
