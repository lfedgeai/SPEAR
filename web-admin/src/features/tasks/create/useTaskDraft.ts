// One draft per mounted creation dialog / 每次挂载的创建弹窗独占一份草稿。
import { useState } from 'react'
import { isValidEndpointName, normalizeEndpointName } from '@/lib/utils'
import { createDefaultTaskForm } from '../taskTemplateStrategies'
import type { TaskTemplatePreset, TaskUriScheme } from '../taskTemplates'

export function useTaskDraft(template: TaskTemplatePreset, projectId: string) {
  const [form, setForm] = useState(() => ({
    ...createDefaultTaskForm({ executable_type: template.executable_type }), project_id: projectId,
  }))
  const [scheme, setScheme] = useState<TaskUriScheme>('object')
  const [endpointTouched, setEndpointTouched] = useState(false)
  function changeName(name: string) {
    setForm(f => ({ ...f, name, endpoint: endpointTouched ? f.endpoint : normalizeEndpointName(name) }))
  }
  function changeEndpoint(endpoint: string) {
    setEndpointTouched(true)
    setForm(f => ({ ...f, endpoint }))
  }
  function changeProject(project_id: string) {
    setForm(f => ({ ...f, project_id, executable_object_key: '', executable_uri: '', executable_name: '', checksum: '' }))
  }
  return { form, setForm, scheme, setScheme, changeName, changeEndpoint, changeProject, endpointOk: isValidEndpointName(form.endpoint) }
}

export type TaskDraft = ReturnType<typeof useTaskDraft>
