/**
 * Task creation form defaults and payload strategies.
 * Task 创建表单默认值与 payload 策略。
 */

import type { CreateTaskPayload } from '@/api/tasks'

import type { TaskExecutableType, TaskUriScheme } from './taskTemplates'

export type TaskCreateFormState = {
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
    mcp_enabled: false,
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
    `Endpoint: ${form.endpoint || 'auto from name'}`,
    `Version: ${form.version || 'v1'}`,
    `Replicas: ${form.desired_replicas || '1'}`,
    `Priority: ${form.priority || 'normal'}`,
  ].join(' • ')
}

export function buildCreateTaskPayload(input: BuildTaskPayloadInput): CreateTaskPayload {
  const { form, scheme, mcpAllowedIds, mcpDefaultEnabledIds } = input
  const config: Record<string, string> = {}

  if (form.mcp_enabled) {
    config['mcp.enabled'] = 'true'
    if (mcpDefaultEnabledIds.length > 0) {
      config['mcp.default_enabled_server_ids'] = toJsonArrayString(mcpDefaultEnabledIds)
    }
    const allowed = Array.from(new Set([...mcpAllowedIds, ...mcpDefaultEnabledIds])).sort()
    if (
      allowed.length > 0 &&
      (allowed.length !== mcpDefaultEnabledIds.length ||
        allowed.some((value, index) => value !== mcpDefaultEnabledIds[index]))
    ) {
      config['mcp.allowed_server_ids'] = toJsonArrayString(allowed)
    }
  }

  return {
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
