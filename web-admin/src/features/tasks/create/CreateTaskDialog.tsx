// Compose one creation session; only success dismisses a submitted draft.
// 编排单次创建会话；提交后只有成功才关闭草稿。
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { i18n, useTranslation } from '@/i18n'
import { Button } from '@spear/web-ui/button'
import { Input } from '@spear/web-ui/input'
import { CreateTaskField, CreateTaskSection } from './TaskFormLayout'
import { toast } from 'sonner'
import { createTask } from '@/api/tasks'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import ProjectSelect from '@/features/projects/ProjectSelect'
import { resolveTaskTemplateById, type TaskTemplateId } from '../taskTemplates'
import { buildCreateTaskPayload, isExecutableReferenceReady } from '../taskTemplateStrategies'
import { TaskExecutableFields } from './TaskExecutableFields'
import { TaskAdvancedFields } from './TaskAdvancedFields'
import { TaskMcpFields } from './TaskMcpFields'
import { useTaskMcpSelection } from './useTaskMcpSelection'
import { useTaskDraft } from './useTaskDraft'

export default function CreateTaskDialog(props: {
  projectId: string
  templateId: TaskTemplateId
  onClose: () => void
  onCreated: () => void
  onBack: () => void
}) {
  const { t: tr } = useTranslation('tasks')
  const selectedTemplate = resolveTaskTemplateById(props.templateId)
  const draft = useTaskDraft(selectedTemplate, props.projectId)
  const { form, scheme, setForm, endpointOk } = draft
  const selection = useTaskMcpSelection()
  const client = useQueryClient()
  const creation = useMutation({
    mutationFn: async (payload: Parameters<typeof createTask>[0]) => {
      const result = await createTask(payload)
      if (!result.success) throw new Error(result.message || tr('message_create_failed'))
      return result
    },
    // Refresh server state even if the initiating dialog has unmounted.
    // 即使发起请求的弹窗已卸载，也要刷新服务端状态。
    onSuccess: result => {
      void client.invalidateQueries({ queryKey: ['tasks'] })
      toast.success(tr('format_task_created_v0', { v0: result.task_id || '' }))
    },
    onError: error => toast.error(error.message),
  })
  const submitting = creation.isPending
  const mcpCanSubmit = !form.mcp_enabled || !!selection.mcpServersQuery.data?.success
  const executableOk = isExecutableReferenceReady(form, scheme)
  const canSubmit = !!(form.project_id && form.name && endpointOk && form.version && mcpCanSubmit && executableOk)
  function submit() {
    if (!canSubmit || submitting) return
    creation.mutate(buildCreateTaskPayload({
      form, scheme, mcpAllowedIds: [...selection.mcpAllowed].sort(),
      mcpDefaultEnabledIds: [...selection.mcpDefaultEnabled].sort(),
    }), { onSuccess: props.onCreated })
  }
  return (
    <Dialog open onOpenChange={open => { if (!open && !submitting) props.onClose() }}>
      <DialogContent>
        <DialogHeader title={i18n.t('tasks:format_create_v0_task', { v0: tr(`templates.${selectedTemplate.id}.title`) })} description={tr(`templates.${selectedTemplate.id}.summary`)} />
        <div className="min-h-0 flex-1 overflow-y-auto pr-1">
          <div className="grid grid-cols-2 gap-3">
            <CreateTaskSection
              title={tr('basics')}
              description={tr('name_the_task_routing_and_scheduling_stay_on_the_default_path_unless_you_ex')}
            >
              <div className="grid grid-cols-2 gap-3">
                <CreateTaskField label={tr('project')} className="col-span-2">
                  <ProjectSelect value={form.project_id} onChange={project_id => {
                    draft.changeProject(project_id)
                    selection.reset()
                  }} />
                </CreateTaskField>
                <CreateTaskField label={tr('name')} className="col-span-2">
                  <Input
                    placeholder={tr('name')}
                    value={form.name}
                    onChange={e => draft.changeName(e.target.value)}
                  />
                </CreateTaskField>
                <CreateTaskField label={tr('description')} className="col-span-2">
                  <Input
                    placeholder={tr('description')}
                    value={form.description}
                    onChange={(e) => setForm((f) => ({ ...f, description: e.target.value }))}
                  />
                </CreateTaskField>
              </div>
            </CreateTaskSection>
            <TaskExecutableFields {...draft} />
            <TaskMcpFields selection={selection} enabled={form.mcp_enabled}
              onChange={mcp_enabled => setForm(f => ({ ...f, mcp_enabled }))} />
            <TaskAdvancedFields draft={draft} initiallyOpen={!!selectedTemplate.default_advanced_open} />
          </div>
        </div>

        <div className="mt-4 flex shrink-0 justify-end gap-2 border-t border-[hsl(var(--border))] pt-3">
          <Button variant="secondary" disabled={submitting} onClick={props.onBack}>{tr('back')} </Button>
          <Button variant="secondary" disabled={submitting} onClick={props.onClose}>{tr('cancel')} </Button>
          <Button disabled={!canSubmit || submitting} onClick={submit}>{tr('create')} </Button>
        </div>
      </DialogContent>
    </Dialog>
  )
}
