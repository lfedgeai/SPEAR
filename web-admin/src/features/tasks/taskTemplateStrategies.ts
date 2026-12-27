// Resolve local UI messages at invocation time, not module initialization.
// 本地界面文案在调用时解析，不在模块初始化时固化。
import { i18n } from '../../i18n'
/**
 * Task creation form defaults and payload strategies.
 * Task 创建表单默认值与 payload 策略。
 */

import type { CreateTaskPayload } from '@/api/tasks'

import type { TaskExecutableType, TaskUriScheme } from './taskTemplates'

export type TaskCreateFormState = {
  /** Explicit project; no automatic default / 显式项目，无自动默认值 */
  project_id: string
  name: string
  description: string
  priority: string
  desired_replicas: string
  scheduling_strategy: string
  endpoint: string
  version: string
  capabilities: string
  executable_type: TaskExecutableType
  executable_object_key: string
  executable_uri: string
  executable_name: string
  checksum: string
  args: string
  env: string
  mcp_enabled: boolean
}

type BuildTaskPayloadInput = {
  form: TaskCreateFormState
  scheme: TaskUriScheme
  mcpAllowedIds: string[]
  mcpDefaultEnabledIds: string[]
}

function parseCsv(value: string) {
  return value
    .split(',')
    .map((item) => item.trim())
    .filter(Boolean)
}

function parseEnv(value: string) {
  const lines = value
    .split('\n')
    .map((item) => item.trim())
    .filter(Boolean)
  const out: Record<string, string> = {}
  for (const line of lines) {
    const separatorIndex = line.indexOf('=')
    if (separatorIndex > 0) {
      out[line.slice(0, separatorIndex).trim()] = line.slice(separatorIndex + 1).trim()
    }
  }
  return out
}

function toJsonArrayString(items: string[]) {
  return JSON.stringify(items)
}

export function createDefaultTaskForm(
  overrides?: Partial<Pick<TaskCreateFormState, 'executable_type'>>,
): TaskCreateFormState {
  return {
    project_id: '',
    name: '',
    description: '',
    priority: 'normal',
    desired_replicas: '1',
    scheduling_strategy: 'spread',
    endpoint: '',
    version: 'v1',
    capabilities: '',
    executable_type: overrides?.executable_type ?? 'no-executable',
    executable_object_key: '',
    executable_uri: '',
    executable_name: '',
    checksum: '',
    args: '',
    env: '',
    mcp_enabled: true,
  }
}

export function schemePrefix(scheme: TaskUriScheme) {
  if (scheme === 'object') return ''
  if (scheme === 'https') return 'https://'
  if (scheme === 's3') return 's3://'
  if (scheme === 'minio') return 'minio://'
  return ''
}

export function isExecutableReferenceReady(
  form: TaskCreateFormState,
  scheme: TaskUriScheme,
): boolean {
  if (form.executable_type === 'no-executable') return true
  return scheme === 'object' ? !!form.executable_object_key : !!form.executable_uri
}

export function buildTaskAdvancedSummary(form: TaskCreateFormState): string {
  return [
    i18n.t('tasks:format_endpoint_v0', { v0: form.endpoint || i18n.t('tasks:message_auto_from_name') }),
    i18n.t('tasks:format_version_v0', { v0: form.version || 'v1' }),
    i18n.t('tasks:format_replicas_v0', { v0: form.desired_replicas || '1' }),
    i18n.t('tasks:format_priority_v0', { v0: form.priority || 'normal' }),
  ].join(' • ')
}

export function buildCreateTaskPayload(input: BuildTaskPayloadInput): CreateTaskPayload {
  const { form, scheme, mcpAllowedIds, mcpDefaultEnabledIds } = input
  // Always persist explicit choices; omission would activate server-side creation defaults.
  // 始终保存显式选择；省略字段会触发服务端创建默认值。
  const config: Record<string, string> = {
    'mcp.enabled': String(form.mcp_enabled),
    'mcp.default_enabled_server_ids': toJsonArrayString(mcpDefaultEnabledIds),
    'mcp.allowed_server_ids': toJsonArrayString(
      Array.from(new Set([...mcpAllowedIds, ...mcpDefaultEnabledIds])).sort(),
    ),
  }

  return {
    project_id: form.project_id,
    name: form.name,
    description: form.description || undefined,
    priority: form.priority,
    endpoint: form.endpoint,
    version: form.version,
    desired_replicas: Math.max(1, Number(form.desired_replicas || '1') || 1),
    scheduling_strategy: form.scheduling_strategy || 'spread',
    capabilities: parseCsv(form.capabilities),
    executable:
      form.executable_type === 'no-executable'
        ? undefined
        : {
            type: form.executable_type,
            reference:
              scheme === 'object'
                ? {
                    kind: 'object',
                    object_key: form.executable_object_key,
                  }
                : {
                    kind: 'uri',
                    uri: form.executable_uri,
                  },
            name: form.executable_name || undefined,
            checksum_sha256: form.checksum || undefined,
            args: parseCsv(form.args),
            env: parseEnv(form.env),
          },
    config: Object.keys(config).length > 0 ? config : undefined,
  }
}
