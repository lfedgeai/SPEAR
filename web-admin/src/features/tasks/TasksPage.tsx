import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Plus, Search } from 'lucide-react'
import { useNavigate } from 'react-router-dom'
import { toast } from 'sonner'

import { createTask, listTasks } from '@/api/tasks'
import { listMcpServers } from '@/api/mcp'
import type { TaskSummary } from '@/api/types'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import ObjectPickerModal from '@/features/objects/ObjectPickerModal'
import { ListPagination } from '@/features/shared/ListPagination'
import { TaskStatusBadge } from '@/features/shared/status-badges'
import TaskTemplatePickerDialog from '@/features/tasks/TaskTemplatePickerDialog'
import {
  buildCreateTaskPayload,
  buildTaskAdvancedSummary,
  createDefaultTaskForm,
  isExecutableReferenceReady,
  schemePrefix,
  type TaskCreateFormState,
} from '@/features/tasks/taskTemplateStrategies'
import {
  resolveTaskTemplateByExecutableType,
  resolveTaskTemplateById,
  TASK_TEMPLATES,
  type TaskTemplateId,
  type TaskUriScheme,
} from '@/features/tasks/taskTemplates'
import DeleteTaskDialog from '@/features/tasks/DeleteTaskDialog'
import { cn, isValidEndpointName, normalizeEndpointName } from '@/lib/utils'

function formatTs(ts: number) {
  if (!ts) return '-'
  const d = new Date(ts * 1000)
  return d.toLocaleString()
}

function ReplicaHealthBadge(props: { reconciling?: boolean; underprovisioned?: boolean }) {
  if (props.reconciling || props.underprovisioned) {
    return <Badge variant="secondary">reconciling</Badge>
  }
  return <Badge variant="success">at target</Badge>
}

function CreateTaskField(props: {
  label: string
  children: ReactNode
  className?: string
  hint?: string
}) {
  return (
    <div className={cn('space-y-1', props.className)}>
      <div className="text-sm font-medium">{props.label}</div>
      {props.children}
      {props.hint ? (
        <div className="text-xs text-[hsl(var(--muted-foreground))]">{props.hint}</div>
      ) : null}
    </div>
  )
}

function CreateTaskSection(props: {
  title: string
  description?: string
  children: ReactNode
  className?: string
  actions?: ReactNode
}) {
  return (
    <div
      className={cn(
        'col-span-2 space-y-3 rounded-[var(--radius)] border border-[hsl(var(--border))] p-3',
        props.className,
      )}
    >
      <div className="flex items-start justify-between gap-3">
        <div>
          <div className="text-sm font-medium">{props.title}</div>
          {props.description ? (
            <div className="text-xs text-[hsl(var(--muted-foreground))]">{props.description}</div>
          ) : null}
        </div>
        {props.actions ? <div className="shrink-0">{props.actions}</div> : null}
      </div>
      {props.children}
    </div>
  )
}

function CreateTaskDialog(props: {
  open: boolean
  onOpenChange: (v: boolean) => void
  onCreated: () => void
  templateId: TaskTemplateId
  onBack: () => void
}) {
  const mcpServersQuery = useQuery({
    queryKey: ['mcp-servers-for-task'],
    queryFn: () => listMcpServers(),
    staleTime: 10_000,
  })

  const [scheme, setScheme] = useState<TaskUriScheme>('object')
  const [pickerOpen, setPickerOpen] = useState(false)
  const [advancedOpen, setAdvancedOpen] = useState(false)

  const selectedTemplate = useMemo(
    () => resolveTaskTemplateById(props.templateId),
    [props.templateId],
  )
  const [form, setForm] = useState<TaskCreateFormState>(() =>
    createDefaultTaskForm({ executable_type: selectedTemplate.executable_type }),
  )

  const [endpointTouched, setEndpointTouched] = useState(false)
  const endpointOk = useMemo(
    () => isValidEndpointName(form.endpoint),
    [form.endpoint],
  )

  const mcpServers = useMemo(() => {
    if (!mcpServersQuery.data?.success) return []
    return mcpServersQuery.data.servers ?? []
  }, [mcpServersQuery.data])

  const [mcpFilter, setMcpFilter] = useState('')
  const [mcpAllowed, setMcpAllowed] = useState<Set<string>>(() => new Set())
  const [mcpDefaultEnabled, setMcpDefaultEnabled] = useState<Set<string>>(() => new Set())

  useEffect(() => {
    if (!props.open) return
    setScheme('object')
    setPickerOpen(false)
    setAdvancedOpen(!!selectedTemplate.default_advanced_open)
    setEndpointTouched(false)
    setMcpAllowed(new Set())
    setMcpDefaultEnabled(new Set())
    setMcpFilter('')
    setForm(createDefaultTaskForm({ executable_type: selectedTemplate.executable_type }))
  }, [props.open, selectedTemplate.default_advanced_open, selectedTemplate.executable_type])

  const mcpDefaultEnabledIds = useMemo(
    () => Array.from(mcpDefaultEnabled).sort(),
    [mcpDefaultEnabled],
  )
  const mcpAllowedIds = useMemo(
    () => Array.from(mcpAllowed).sort(),
    [mcpAllowed],
  )

  const mcpCanSubmit = !form.mcp_enabled || mcpDefaultEnabledIds.length > 0
  const executableOk = isExecutableReferenceReady(form, scheme)
  const canSubmit = !!(form.name && endpointOk && form.version && mcpCanSubmit && executableOk)
  const advancedSummary = useMemo(() => buildTaskAdvancedSummary(form), [form])
  const activeTaskTemplate = useMemo(
    () => resolveTaskTemplateByExecutableType(form.executable_type),
    [form.executable_type],
  )

  const filteredMcpServers = useMemo(() => {
    const needle = mcpFilter.trim().toLowerCase()
    if (!needle) return mcpServers
    return mcpServers.filter((s) => {
      const id = (s.server_id || '').toLowerCase()
      const name = (s.display_name || '').toLowerCase()
      return id.includes(needle) || name.includes(needle)
    })
  }, [mcpServers, mcpFilter])

  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      <DialogContent>
        <DialogHeader title={`Create ${selectedTemplate.title} Task`} description={selectedTemplate.summary} />
        <div className="min-h-0 flex-1 overflow-y-auto pr-1">
          <div className="grid grid-cols-2 gap-3">
            <CreateTaskSection
              title="Basics"
              description="Name the task. Routing and scheduling stay on the default path unless you expand Advanced."
            >
              <div className="grid grid-cols-2 gap-3">
                <CreateTaskField label="Name" className="col-span-2">
                  <Input
                    placeholder="Name"
                    value={form.name}
                    onChange={(e) => {
                      const nextName = e.target.value
                      setForm((f) => ({
                        ...f,
                        name: nextName,
                        endpoint: endpointTouched
                          ? f.endpoint
                          : normalizeEndpointName(nextName),
                      }))
                    }}
                  />
                </CreateTaskField>
                <CreateTaskField label="Description" className="col-span-2">
                  <Input
                    placeholder="Description"
                    value={form.description}
                    onChange={(e) => setForm((f) => ({ ...f, description: e.target.value }))}
                  />
                </CreateTaskField>
              </div>
            </CreateTaskSection>

            <CreateTaskSection
              title="Executable"
              description={activeTaskTemplate.summary}
            >
              <div className="grid grid-cols-2 gap-3">
                <CreateTaskField
                  label="Executable Type"
                  className="col-span-2"
                  hint={activeTaskTemplate.setup_hint}
                >
                  <select
                    className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
                    value={form.executable_type}
                    onChange={(e) => {
                      const nextType = e.target.value as TaskCreateFormState['executable_type']
                      setForm((f) => ({
                        ...f,
                        executable_type: nextType,
                        executable_object_key:
                          nextType === 'no-executable' ? '' : f.executable_object_key,
                        executable_uri:
                          nextType === 'no-executable'
                            ? ''
                            : scheme === 'object'
                              ? ''
                              : f.executable_uri || schemePrefix(scheme),
                      }))
                      setPickerOpen(false)
                    }}
                    data-testid="task-executable-type"
                    aria-label="Executable Type"
                  >
                    {TASK_TEMPLATES.map((template) => (
                      <option key={template.id} value={template.executable_type}>
                        {template.executable_type}
                      </option>
                    ))}
                  </select>
                </CreateTaskField>

                {form.executable_type !== 'no-executable' ? (
                  <>
                    <div className="col-span-2 grid grid-cols-3 gap-2">
                      <CreateTaskField label="Executable Source">
                        <select
                          className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
                          value={scheme}
                          onChange={(e) => {
                            const next = e.target.value as TaskUriScheme
                            setScheme(next)
                            setForm((f) => {
                              const nextPrefix = schemePrefix(next)
                              const knownPrefixes = [
                                schemePrefix('https'),
                                schemePrefix('s3'),
                                schemePrefix('minio'),
                              ]
                              if (next === 'object') {
                                return { ...f, executable_uri: '' }
                              }
                              if (!f.executable_uri || knownPrefixes.includes(f.executable_uri)) {
                                return { ...f, executable_uri: nextPrefix }
                              }
                              return f
                            })
                            setPickerOpen(false)
                          }}
                          data-testid="task-uri-scheme"
                          aria-label="Scheme"
                        >
                          {activeTaskTemplate.source_options.map((option) => (
                            <option key={option} value={option}>
                              {option}
                            </option>
                          ))}
                        </select>
                      </CreateTaskField>
                      {scheme === 'object' ? (
                        <CreateTaskField
                          label="Object Key"
                          className="col-span-2"
                          hint="Select an object from the catalog."
                        >
                          <Input
                            placeholder="Object key"
                            value={form.executable_object_key}
                            onChange={(e) =>
                              setForm((f) => ({ ...f, executable_object_key: e.target.value }))
                            }
                            data-testid="task-executable-object-key"
                          />
                        </CreateTaskField>
                      ) : (
                        <CreateTaskField label="Executable URI" className="col-span-2">
                          <Input
                            placeholder="Executable URI"
                            value={form.executable_uri}
                            onChange={(e) =>
                              setForm((f) => ({ ...f, executable_uri: e.target.value }))
                            }
                            data-testid="task-executable-uri"
                          />
                        </CreateTaskField>
                      )}
                    </div>

                    {scheme === 'object' ? (
                      <div className="col-span-2">
                        <div className="flex items-center justify-between rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--muted))] px-3 py-2">
                          <div className="text-xs text-[hsl(var(--muted-foreground))]">
                            Pick an object from the catalog and attach it to this task.
                          </div>
                          <Button
                            variant="secondary"
                            size="sm"
                            onClick={() => setPickerOpen((v) => !v)}
                            data-testid="task-choose-object"
                          >
                            Choose Object
                          </Button>
                        </div>
                        {form.executable_object_key ? (
                          <div className="mt-2 rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--background))] px-3 py-2 text-xs text-[hsl(var(--muted-foreground))]">
                            Selected object:
                            <div className="mt-1 break-all font-mono text-[hsl(var(--foreground))]">
                              {form.executable_object_key}
                            </div>
                          </div>
                        ) : null}
                      </div>
                    ) : null}

                  </>
                ) : (
                  <div className="col-span-2 rounded-[calc(var(--radius)-4px)] border border-dashed border-[hsl(var(--border))] px-3 py-3 text-sm text-[hsl(var(--muted-foreground))]">
                    No executable selected. This task will rely on control-plane metadata only.
                  </div>
                )}
              </div>
            </CreateTaskSection>

            <div className="col-span-2 overflow-hidden rounded-[var(--radius)] border border-[hsl(var(--border))]">
              <div className="flex items-center justify-between bg-[hsl(var(--muted))] px-3 py-2">
                <div>
                  <div className="text-sm font-medium">MCP tools</div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">
                    Keep capability selection in the main flow and scope access per task.
                  </div>
                </div>
                <input
                  type="checkbox"
                  checked={form.mcp_enabled}
                  onChange={(e) => {
                    const on = e.target.checked
                    setForm((f) => ({ ...f, mcp_enabled: on }))
                    if (!on) {
                      setMcpAllowed(new Set())
                      setMcpDefaultEnabled(new Set())
                    }
                  }}
                  aria-label="Enable MCP tools"
                />
              </div>

              {form.mcp_enabled ? (
                <div className="space-y-3 p-3">
                  {!mcpServersQuery.data?.success ? (
                    <div className="text-xs text-[hsl(var(--muted-foreground))]">
                      Failed to load MCP registry.
                    </div>
                  ) : mcpServers.length === 0 ? (
                    <div className="text-xs text-[hsl(var(--muted-foreground))]">
                      No MCP servers found. Create servers in MCP page first.
                    </div>
                  ) : (
                    <>
                      <div>
                        <div className="mb-1 text-xs font-medium text-[hsl(var(--muted-foreground))]">
                          Search servers
                        </div>
                        <Input
                          value={mcpFilter}
                          onChange={(e) => setMcpFilter(e.target.value)}
                          placeholder="Filter by server_id or display_name"
                        />
                      </div>

                      <div className="max-h-[220px] overflow-auto rounded-[var(--radius)] border border-[hsl(var(--border))]">
                        <div className="grid grid-cols-12 border-b border-[hsl(var(--border))] bg-[hsl(var(--secondary))] px-3 py-2 text-xs font-medium text-[hsl(var(--muted-foreground))]">
                          <div className="col-span-7">Server</div>
                          <div className="col-span-3">Allow</div>
                          <div className="col-span-2">Enabled by Default</div>
                        </div>
                        {filteredMcpServers.map((s) => {
                          const isAllowed = mcpAllowed.has(s.server_id)
                          const isDefaultEnabled = mcpDefaultEnabled.has(s.server_id)
                          return (
                            <div
                              key={s.server_id}
                              className="grid grid-cols-12 items-center gap-2 border-b border-[hsl(var(--border))] px-3 py-2 text-sm last:border-b-0"
                            >
                              <div className="col-span-7 min-w-0">
                                <div className="truncate font-mono text-xs">{s.server_id}</div>
                                <div className="mt-0.5 truncate text-xs text-[hsl(var(--muted-foreground))]">
                                  {s.display_name || '-'}
                                </div>
                              </div>

                              <div className="col-span-3">
                                <input
                                  type="checkbox"
                                  checked={isAllowed}
                                  onChange={(e) => {
                                    const next = new Set(mcpAllowed)
                                    const nextDefaultEnabled = new Set(mcpDefaultEnabled)
                                    if (e.target.checked) {
                                      next.add(s.server_id)
                                    } else {
                                      next.delete(s.server_id)
                                      nextDefaultEnabled.delete(s.server_id)
                                    }
                                    setMcpAllowed(next)
                                    setMcpDefaultEnabled(nextDefaultEnabled)
                                  }}
                                  aria-label={`Allow ${s.server_id}`}
                                />
                              </div>

                              <div className="col-span-2 flex justify-end">
                                <input
                                  type="checkbox"
                                  checked={isDefaultEnabled}
                                  onChange={(e) => {
                                    const nextAllowed = new Set(mcpAllowed)
                                    const nextDefaultEnabled = new Set(mcpDefaultEnabled)
                                    if (e.target.checked) {
                                      nextDefaultEnabled.add(s.server_id)
                                      nextAllowed.add(s.server_id)
                                    } else {
                                      nextDefaultEnabled.delete(s.server_id)
                                    }
                                    setMcpAllowed(nextAllowed)
                                    setMcpDefaultEnabled(nextDefaultEnabled)
                                  }}
                                  aria-label={`Enabled by default ${s.server_id}`}
                                />
                              </div>
                            </div>
                          )
                        })}
                        {filteredMcpServers.length === 0 ? (
                          <div className="px-3 py-4 text-xs text-[hsl(var(--muted-foreground))]">
                            No matches
                          </div>
                        ) : null}
                      </div>

                      {!mcpCanSubmit ? (
                        <div className="text-xs text-[hsl(var(--destructive))]">
                          Pick at least one MCP server enabled by default.
                        </div>
                      ) : null}

                    </>
                  )}
                </div>
              ) : null}
            </div>

            <CreateTaskSection
              title="Advanced"
              description={
                advancedOpen
                  ? 'Override the generated endpoint, tune scheduling, and add optional runtime parameters.'
                  : advancedSummary
              }
              actions={
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => setAdvancedOpen((value) => !value)}
                  data-testid="task-advanced-toggle"
                >
                  {advancedOpen ? 'Hide advanced' : 'Show advanced'}
                </Button>
              }
            >
              {advancedOpen ? (
                <div className="grid grid-cols-2 gap-3" data-testid="task-advanced-content">
                  <CreateTaskField
                    label="Endpoint"
                    className="col-span-2"
                    hint="Must match ^[A-Za-z0-9_-]+$"
                  >
                    <Input
                      placeholder="Endpoint (e.g. echo_01)"
                      value={form.endpoint}
                      onChange={(e) => {
                        setEndpointTouched(true)
                        setForm((f) => ({ ...f, endpoint: e.target.value }))
                      }}
                    />
                    {form.endpoint && !endpointOk ? (
                      <div className="mt-1 text-xs text-[hsl(var(--destructive))]">
                        Endpoint must match ^[A-Za-z0-9_-]+$
                      </div>
                    ) : null}
                  </CreateTaskField>
                  <CreateTaskField label="Version">
                    <Input
                      placeholder="Version"
                      value={form.version}
                      onChange={(e) => setForm((f) => ({ ...f, version: e.target.value }))}
                    />
                  </CreateTaskField>
                  <CreateTaskField label="Priority">
                    <select
                      className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
                      value={form.priority}
                      onChange={(e) => setForm((f) => ({ ...f, priority: e.target.value }))}
                    >
                      <option value="low">low</option>
                      <option value="normal">normal</option>
                      <option value="high">high</option>
                      <option value="urgent">urgent</option>
                    </select>
                  </CreateTaskField>
                  <CreateTaskField label="Desired Replicas">
                    <Input
                      type="number"
                      min={1}
                      placeholder="Desired replicas"
                      value={form.desired_replicas}
                      onChange={(e) =>
                        setForm((f) => ({ ...f, desired_replicas: e.target.value }))
                      }
                    />
                  </CreateTaskField>
                  <CreateTaskField label="Scheduling Strategy">
                    <select
                      className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
                      value={form.scheduling_strategy}
                      onChange={(e) =>
                        setForm((f) => ({ ...f, scheduling_strategy: e.target.value }))
                      }
                      aria-label="Scheduling strategy"
                    >
                      <option value="spread">spread</option>
                    </select>
                  </CreateTaskField>
                  <CreateTaskField label="Capabilities" className="col-span-2" hint="Comma separated">
                    <Input
                      placeholder="Capabilities (comma separated)"
                      value={form.capabilities}
                      onChange={(e) =>
                        setForm((f) => ({ ...f, capabilities: e.target.value }))
                      }
                    />
                  </CreateTaskField>
                  {form.executable_type !== 'no-executable' ? (
                    <>
                      <CreateTaskField
                        label="Executable Name"
                        className="col-span-2"
                        hint="Optional"
                      >
                        <Input
                          placeholder="Executable name (optional)"
                          value={form.executable_name}
                          onChange={(e) =>
                            setForm((f) => ({ ...f, executable_name: e.target.value }))
                          }
                        />
                      </CreateTaskField>
                      <CreateTaskField
                        label="Checksum (SHA-256)"
                        className="col-span-2"
                        hint="Optional"
                      >
                        <Input
                          placeholder="Checksum sha256 (optional)"
                          value={form.checksum}
                          onChange={(e) => setForm((f) => ({ ...f, checksum: e.target.value }))}
                        />
                      </CreateTaskField>
                      <CreateTaskField
                        label="Arguments"
                        className="col-span-2"
                        hint="Comma separated"
                      >
                        <Input
                          placeholder="Args (comma separated)"
                          value={form.args}
                          onChange={(e) => setForm((f) => ({ ...f, args: e.target.value }))}
                        />
                      </CreateTaskField>
                      <CreateTaskField
                        label="Environment Variables"
                        className="col-span-2"
                        hint="One key=value pair per line"
                      >
                        <textarea
                          className="h-24 w-full resize-none rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 py-2 text-sm"
                          placeholder="Env (key=value per line)"
                          value={form.env}
                          onChange={(e) => setForm((f) => ({ ...f, env: e.target.value }))}
                        />
                      </CreateTaskField>
                    </>
                  ) : null}
                </div>
              ) : null}
            </CreateTaskSection>
          </div>
        </div>

        <div className="mt-4 flex shrink-0 justify-end gap-2 border-t border-[hsl(var(--border))] pt-3">
          <Button variant="secondary" onClick={props.onBack}>
            Back
          </Button>
          <Button variant="secondary" onClick={() => props.onOpenChange(false)}>
            Cancel
          </Button>
          <Button
            disabled={!canSubmit}
            onClick={async () => {
              try {
                const payload = buildCreateTaskPayload({
                  form,
                  scheme,
                  mcpAllowedIds,
                  mcpDefaultEnabledIds,
                })
                const res = await createTask(payload)
                if (!res.success) throw new Error(res.message || 'Create failed')
                toast.success(`Task created: ${res.task_id || ''}`)

                props.onCreated()
                props.onOpenChange(false)
              } catch (e) {
                toast.error((e as Error).message)
              }
            }}
          >
            Create
          </Button>
        </div>
      </DialogContent>
      <ObjectPickerModal
        open={pickerOpen}
        onOpenChange={setPickerOpen}
        executableType={form.executable_type !== 'no-executable' ? form.executable_type : undefined}
        onSelect={(object) => {
          setForm((current) => ({
            ...current,
            executable_object_key: object.key,
            executable_name: current.executable_name || object.name || current.executable_name,
          }))
        }}
      />
    </Dialog>
  )
}

export default function TasksPage() {
  const navigate = useNavigate()
  const [q, setQ] = useState('')
  const [pageSize, setPageSize] = useState(20)
  const [page, setPage] = useState(1)
  const [pickerOpen, setPickerOpen] = useState(false)
  const [creating, setCreating] = useState(false)
  const [selectedTemplateId, setSelectedTemplateId] = useState<TaskTemplateId>('wasm')
  const [deletingTask, setDeletingTask] = useState<TaskSummary | null>(null)

  const tasksQuery = useQuery({
    queryKey: ['tasks', q, pageSize, page],
    queryFn: () =>
      listTasks({
        q,
        sort_by: 'registered_at',
        order: 'desc',
        limit: pageSize,
        offset: (page - 1) * pageSize,
      }),
    refetchInterval: 15_000,
  })

  const rows = tasksQuery.data?.tasks || []
  const total = tasksQuery.data?.total_count ?? 0
  const currentPage = Math.max(1, Math.min(page, Math.ceil(Math.max(total, 1) / pageSize)))
  const title = useMemo(
    () => `Tasks (${rows.length}/${total})`,
    [rows.length, total],
  )

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div>
          <div className="text-lg font-semibold">Tasks</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">
            Observe workload specs, replica targets, and current replica convergence
          </div>
        </div>
        <div className="flex items-center gap-2">
          <Button variant="secondary" onClick={() => tasksQuery.refetch()}>
            Refresh
          </Button>
          <Button onClick={() => setPickerOpen(true)} data-testid="tasks-open-create">
            <Plus className="h-4 w-4" />
            Create
          </Button>
        </div>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>{title}</CardTitle>
        </CardHeader>
        <CardContent>
          <div className="mb-3 flex items-center gap-2">
            <div className="relative w-full max-w-md">
              <Search className="absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-[hsl(var(--muted-foreground))]" />
              <Input
                value={q}
                onChange={(e) => {
                  setQ(e.target.value)
                  setPage(1)
                }}
                placeholder="Search task/name/endpoint"
                className="pl-9"
              />
            </div>
          </div>

          <div className="overflow-hidden rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--background))]">
            <div className="grid grid-cols-12 border-b border-[hsl(var(--border))] bg-[hsl(var(--muted))] px-3 py-2 text-xs font-medium text-[hsl(var(--muted-foreground))]">
              <div className="col-span-3">Task / Endpoint</div>
              <div className="col-span-2">Status</div>
              <div className="col-span-2">Replica state</div>
              <div className="col-span-2">Replica policy</div>
              <div className="col-span-2">Priority</div>
              <div className="col-span-3">Registered / Actions</div>
            </div>

            {rows.length === 0 ? (
              <div className="p-6 text-sm text-[hsl(var(--muted-foreground))]">
                {tasksQuery.isLoading
                  ? 'Loading...'
                  : tasksQuery.isError
                    ? 'Failed to load tasks'
                    : 'No tasks'}
              </div>
            ) : (
              <div className="max-h-[560px] overflow-auto">
                {rows.map((t) => (
                  <div
                    key={t.task_id}
                    onClick={() => {
                      navigate(`/tasks/${encodeURIComponent(t.task_id)}`)
                    }}
                    className={cn(
                      'grid w-full grid-cols-12 items-center gap-2 px-3 py-2 text-left text-sm hover:bg-[hsl(var(--accent))]',
                      'border-b border-[hsl(var(--border))] last:border-b-0',
                    )}
                    role="button"
                    tabIndex={0}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter' || e.key === ' ') {
                        e.preventDefault()
                        navigate(`/tasks/${encodeURIComponent(t.task_id)}`)
                      }
                    }}
                    data-testid={`task-row-${t.task_id}`}
                  >
                    <div className="col-span-3 min-w-0">
                      <div className="truncate font-medium">{t.name}</div>
                      <div className="mt-1 truncate text-xs text-[hsl(var(--muted-foreground))]">
                        {t.endpoint || t.task_id}
                      </div>
                      <div className="mt-1 truncate font-mono text-[10px] text-[hsl(var(--muted-foreground))]">
                        {t.task_id}
                      </div>
                    </div>
                    <div className="col-span-2">
                      <TaskStatusBadge status={t.status} />
                    </div>
                    <div className="col-span-2">
                      <div className="flex flex-col gap-1">
                        <ReplicaHealthBadge
                          reconciling={t.reconciling}
                          underprovisioned={t.underprovisioned}
                        />
                        <div className="text-xs text-[hsl(var(--muted-foreground))]">
                          active {t.active_instances ?? 0} / ready {t.ready_instances ?? 0}
                        </div>
                      </div>
                    </div>
                    <div className="col-span-2 truncate text-sm text-[hsl(var(--muted-foreground))]">
                      <div>{(t.desired_replicas || 1) + ' x ' + (t.scheduling_strategy || 'spread')}</div>
                      <div className="text-xs">target replicas</div>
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
                            setDeletingTask(t)
                          }}
                          data-testid={`task-delete-${t.task_id}`}
                        >
                          Delete
                        </Button>
                      </div>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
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

      <TaskTemplatePickerDialog
        open={pickerOpen}
        onOpenChange={setPickerOpen}
        onSelectTemplate={(templateId) => {
          setSelectedTemplateId(templateId)
          setPickerOpen(false)
          setCreating(true)
        }}
      />
      <CreateTaskDialog
        open={creating}
        onOpenChange={setCreating}
        onCreated={() => tasksQuery.refetch()}
        templateId={selectedTemplateId}
        onBack={() => {
          setCreating(false)
          setPickerOpen(true)
        }}
      />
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
        }}
      />
    </div>
  )
}
