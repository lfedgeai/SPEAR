/**
 * Task template strategy unit tests.
 * Task 模板策略单元测试。
 */

import { describe, expect, it } from 'vitest'

import {
  buildCreateTaskPayload,
  buildTaskAdvancedSummary,
  createDefaultTaskForm,
} from '@/features/tasks/taskTemplateStrategies'

describe('taskTemplateStrategies', () => {
  it('enables MCP by default and persists explicit empty and disabled choices', () => {
    // Omission and explicit emptiness have different backend semantics.
    // 后端区分字段省略与显式空值。
    const form = createDefaultTaskForm()
    expect(form.mcp_enabled).toBe(true)
    for (const enabled of [true, false]) {
      form.mcp_enabled = enabled
      const payload = buildCreateTaskPayload({ form, scheme: 'object', mcpAllowedIds: [], mcpDefaultEnabledIds: [] })
      expect(payload.config).toEqual({
        'mcp.enabled': String(enabled),
        'mcp.default_enabled_server_ids': '[]',
        'mcp.allowed_server_ids': '[]',
      })
    }
  })
  it('preserves explicit project ownership without a default', () => {
    const form = createDefaultTaskForm()
    expect(form.project_id).toBe('')
    form.project_id = 'project-a'
    const payload = buildCreateTaskPayload({ form, scheme: 'object', mcpAllowedIds: [], mcpDefaultEnabledIds: [] })
    expect(payload.project_id).toBe('project-a')
  })
  it('builds object-backed executable payloads', () => {
    const form = createDefaultTaskForm({ executable_type: 'wasm' })
    form.name = 'demo-task'
    form.endpoint = 'demo-task'
    form.executable_object_key = 'artifacts/demo.wasm'

    const payload = buildCreateTaskPayload({
      form,
      scheme: 'object',
      mcpAllowedIds: [],
      mcpDefaultEnabledIds: [],
    })

    expect(payload.executable).toEqual({
      type: 'wasm',
      reference: {
        kind: 'object',
        object_key: 'artifacts/demo.wasm',
      },
      name: undefined,
      checksum_sha256: undefined,
      args: [],
      env: {},
    })
  })

  it('merges MCP config with default and allowed server scopes', () => {
    const form = createDefaultTaskForm()
    form.name = 'demo-task'
    form.endpoint = 'demo-task'
    form.mcp_enabled = true

    const payload = buildCreateTaskPayload({
      form,
      scheme: 'object',
      mcpAllowedIds: ['server-b'],
      mcpDefaultEnabledIds: ['server-a'],
    })

    expect(payload.config).toEqual({
      'mcp.enabled': 'true',
      'mcp.default_enabled_server_ids': '["server-a"]',
      'mcp.allowed_server_ids': '["server-a","server-b"]',
    })
  })

  it('summarizes advanced defaults for collapsed UI', () => {
    const form = createDefaultTaskForm()
    expect(buildTaskAdvancedSummary(form)).toBe(
      'Endpoint: auto from name • Version: v1 • Replicas: 1 • Priority: normal',
    )
  })
})
