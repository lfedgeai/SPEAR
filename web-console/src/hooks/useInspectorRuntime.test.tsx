// Exercise request identity through React, mocking only the network boundary.
// 通过 React 验证请求身份，仅模拟网络边界。
import { act, useEffect } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useInspectorRuntime } from './useInspectorRuntime'
import {
  fetchTaskRuntimeSummary, fetchTaskSessionDetail,
  type TaskRuntimeSummary, type GatewaySessionDetailResponse,
} from '../api/spearApi'

vi.mock('../api/spearApi', () => ({
  fetchTaskRuntimeSummary: vi.fn(),
  fetchTaskSessionDetail: vi.fn(),
}))

;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean })
  .IS_REACT_ACT_ENVIRONMENT = true

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (error: unknown) => void
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no })
  return { promise, resolve, reject }
}

const page = {
  next_page_token: '', has_more: false, retention_limited: false,
  evicted_before_created_at_ms: 0, retention_limit: 1024,
}
function summary(taskId: string, ids = ['s1', 's2']): TaskRuntimeSummary {
  return {
    sessions: { ...page, sessions: ids.map(session_id => ({
      session_id, task_id: taskId, endpoint: 'ep', status: 'connected',
      created_at_ms: 1, updated_at_ms: 2,
    })) },
    triggers: { ...page, triggers: [] },
  }
}
function detail(taskId: string, sessionId: string): GatewaySessionDetailResponse {
  return { ...page, session: summary(taskId, [sessionId]).sessions.sessions[0], triggers: [] }
}

let root: Root
let container: HTMLDivElement
let current: ReturnType<typeof useInspectorRuntime>
function Harness(props: { taskId: string; endpoint: string; status: string }) {
  const state = useInspectorRuntime(props.taskId, props.endpoint, props.status)
  useEffect(() => { current = state }, [state])
  return null
}
async function render(taskId = 'task-a', endpoint = 'ep', status = 'connected') {
  await act(async () => { root.render(<Harness {...{ taskId, endpoint, status }} />) })
}

beforeEach(() => {
  vi.resetAllMocks()
  container = document.createElement('div')
  root = createRoot(container)
  vi.mocked(fetchTaskRuntimeSummary).mockImplementation(async taskId => summary(taskId))
  vi.mocked(fetchTaskSessionDetail).mockImplementation(async (taskId, id) => detail(taskId, id))
})
afterEach(() => { act(() => root.unmount()) })

describe('useInspectorRuntime', () => {
  it('does not request runtime data for an empty task', async () => {
    await render('')
    expect(fetchTaskRuntimeSummary).not.toHaveBeenCalled()
    expect(fetchTaskSessionDetail).not.toHaveBeenCalled()
    expect(current.runtimeLoading).toBe(false)
    expect(current.sessionDetailLoading).toBe(false)
    expect(current.runtimeSummary).toBeNull()
  })

  it('loads the summary and switches session details', async () => {
    await render()
    expect(current.runtimeSummary).toEqual(summary('task-a'))
    expect(current.selectedSessionId).toBe('s1')
    expect(current.sessionDetail).toEqual(detail('task-a', 's1'))
    await act(async () => current.setSelectedSessionId('s2'))
    expect(current.selectedSessionId).toBe('s2')
    expect(current.sessionDetail).toEqual(detail('task-a', 's2'))
    expect(fetchTaskSessionDetail).toHaveBeenLastCalledWith('task-a', 's2')
  })

  it('hides old data immediately and ignores late summary responses', async () => {
    const late = deferred<TaskRuntimeSummary>()
    vi.mocked(fetchTaskRuntimeSummary).mockReturnValueOnce(late.promise)
    await render('task-a')
    expect(current.runtimeLoading).toBe(true)
    await render('task-b')
    expect(current.runtimeSummary).toEqual(summary('task-b'))
    await act(async () => late.resolve(summary('task-a')))
    expect(current.runtimeSummary).toEqual(summary('task-b'))
    expect(current.sessionDetail).toEqual(detail('task-b', 's1'))
  })

  it('isolates late details even when task IDs cycle back', async () => {
    const late = deferred<GatewaySessionDetailResponse>()
    vi.mocked(fetchTaskSessionDetail).mockReturnValueOnce(late.promise)
    await render('task-a')
    expect(current.sessionDetailLoading).toBe(true)
    await render('task-b')
    await render('task-a')
    await act(async () => late.resolve(detail('task-a', 'obsolete')))
    expect(current.sessionDetail).toEqual(detail('task-a', 's1'))
  })

  it('preserves valid selection on refresh but resets it for a new endpoint', async () => {
    await render()
    await act(async () => current.setSelectedSessionId('s2'))
    const pending = deferred<TaskRuntimeSummary>()
    vi.mocked(fetchTaskRuntimeSummary).mockReturnValueOnce(pending.promise)
    await render('task-a', 'ep', 'disconnected')
    expect(current.runtimeSummary).toBeNull()
    expect(current.sessionDetail).toBeNull()
    expect(current.runtimeLoading).toBe(true)
    await act(async () => pending.resolve(summary('task-a')))
    expect(current.selectedSessionId).toBe('s2')
    await render('task-a', 'other', 'disconnected')
    expect(current.selectedSessionId).toBe('s1')
    expect(fetchTaskRuntimeSummary).toHaveBeenLastCalledWith('task-a', 'other')
  })

  it('falls back when the selected session is no longer retained', async () => {
    await render()
    await act(async () => current.setSelectedSessionId('s2'))
    vi.mocked(fetchTaskRuntimeSummary).mockResolvedValueOnce(summary('task-a', ['s3']))
    await render('task-a', 'ep', 'disconnected')
    expect(current.selectedSessionId).toBe('s3')
    expect(current.sessionDetail).toEqual(detail('task-a', 's3'))
    vi.mocked(fetchTaskRuntimeSummary).mockResolvedValueOnce(summary('task-a', []))
    await render('task-a', 'ep', 'connecting')
    expect(current.selectedSessionId).toBe('')
    expect(current.sessionDetail).toBeNull()
    expect(current.sessionDetailLoading).toBe(false)
  })

  it('preserves complete summary and detail error messages', async () => {
    vi.mocked(fetchTaskRuntimeSummary).mockRejectedValueOnce(new Error('403 denied\n'))
    await render()
    expect(current.runtimeError).toBe('403 denied\n')
    expect(current.runtimeLoading).toBe(false)
    vi.mocked(fetchTaskSessionDetail).mockRejectedValueOnce('detail unavailable\n')
    await render('task-b')
    expect(current.runtimeError).toBe('')
    expect(current.sessionDetailError).toBe('detail unavailable\n')
    expect(current.sessionDetailLoading).toBe(false)
  })
})
