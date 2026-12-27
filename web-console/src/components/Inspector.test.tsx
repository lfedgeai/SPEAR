// Inspector runtime regression tests.
// Inspector 运行时回归测试。

import { act } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createRoot, type Root } from 'react-dom/client'

import { Inspector } from './Inspector'

const fetchTaskRuntimeSummaryMock = vi.fn()
const fetchTaskSessionDetailMock = vi.fn()

vi.mock('../api/spearApi', () => ({
  fetchTaskRuntimeSummary: (...args: unknown[]) => fetchTaskRuntimeSummaryMock(...args),
  fetchTaskSessionDetail: (...args: unknown[]) => fetchTaskSessionDetailMock(...args),
}))

;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true

async function flushAsyncWork() {
  await act(async () => {
    await Promise.resolve()
    await Promise.resolve()
  })
}

function renderInspector(props?: { status?: 'disconnected' | 'connecting' | 'connected' }) {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)

  act(() => {
    root.render(
      <Inspector
        mode="expanded"
        onToggle={() => {}}
        active={{
          id: 'conv-1',
          title: 'Chat',
          taskId: 'task-1',
          gatewayEndpoint: 'demo-agent',
          conn_status: props?.status ?? 'connected',
          conn_error: '',
          createdAt: 0,
          messages: [],
        }}
        targetText="endpoint: demo-agent"
        status={props?.status ?? 'connected'}
        error=""
        micMode="hold"
        voiceRecording={false}
        voiceError=""
      />,
    )
  })

  return { container, root }
}

function cleanupRender(container: HTMLDivElement, root: Root) {
  act(() => {
    root.unmount()
  })
  container.remove()
}

beforeEach(() => {
  fetchTaskRuntimeSummaryMock.mockReset()
  fetchTaskSessionDetailMock.mockReset()
  fetchTaskRuntimeSummaryMock.mockResolvedValue({
    sessions: {
      sessions: [
        {
          session_id: 'sess-1',
          task_id: 'task-1',
          endpoint: 'demo-agent',
          status: 'connected',
          created_at_ms: 1000,
          updated_at_ms: 2000,
        },
      ],
      next_page_token: '',
      has_more: false,
      retention_limited: true,
      evicted_before_created_at_ms: 500,
      retention_limit: 1024,
    },
    triggers: {
      triggers: [
        {
          trigger_id: 'trig-1',
          task_id: 'task-1',
          endpoint: 'demo-agent',
          session_id: 'sess-1',
          status: 'submitted',
          call_kind: 'default_entry',
          created_at_ms: 1500,
          updated_at_ms: 1600,
        },
      ],
      next_page_token: '',
      has_more: false,
      retention_limited: false,
      evicted_before_created_at_ms: 0,
      retention_limit: 1024,
    },
  })
  fetchTaskSessionDetailMock.mockResolvedValue({
    session: {
      session_id: 'sess-1',
      task_id: 'task-1',
      endpoint: 'demo-agent',
      status: 'connected',
      failure_class: '',
      created_at_ms: 1000,
      updated_at_ms: 2000,
    },
    triggers: [
      {
        trigger_id: 'trig-1',
        task_id: 'task-1',
        endpoint: 'demo-agent',
        session_id: 'sess-1',
        status: 'submitted',
        call_kind: 'default_entry',
        created_at_ms: 1500,
        updated_at_ms: 1600,
      },
    ],
    next_page_token: '',
    has_more: false,
    retention_limited: false,
    evicted_before_created_at_ms: 0,
    retention_limit: 1024,
  })
})

afterEach(() => {
  document.body.innerHTML = ''
})

describe('Inspector runtime panel', () => {
  it('renders recent runtime activity and admin deep link', async () => {
    const { container, root } = renderInspector()
    await flushAsyncWork()

    expect(fetchTaskRuntimeSummaryMock).toHaveBeenCalledWith('task-1', 'demo-agent')
    expect(fetchTaskSessionDetailMock).toHaveBeenCalledWith('task-1', 'sess-1')
    expect(container.textContent).toContain('Recent sessions')
    expect(container.textContent).toContain('Selected session')
    expect(container.textContent).toContain('bounded hot view')
    expect(container.textContent).toContain('sess-1')
    expect(container.textContent).toContain('trig-1')
    const adminLink = container.querySelector('a[href="/admin#/tasks/task-1"]')
    expect(adminLink).not.toBeNull()

    cleanupRender(container, root)
  })

  it('refreshes runtime summary after the connection becomes connected', async () => {
    const container = document.createElement('div')
    document.body.appendChild(container)
    const root = createRoot(container)

    act(() => {
      root.render(
        <Inspector
          mode="expanded"
          onToggle={() => {}}
          active={{
            id: 'conv-1',
            title: 'Chat',
            taskId: 'task-1',
            gatewayEndpoint: 'demo-agent',
            conn_status: 'connecting',
            conn_error: '',
            createdAt: 0,
            messages: [],
          }}
          targetText="endpoint: demo-agent"
          status="connecting"
          error=""
          micMode="hold"
          voiceRecording={false}
          voiceError=""
        />,
      )
    })
    await flushAsyncWork()

    act(() => {
      root.render(
        <Inspector
          mode="expanded"
          onToggle={() => {}}
          active={{
            id: 'conv-1',
            title: 'Chat',
            taskId: 'task-1',
            gatewayEndpoint: 'demo-agent',
            conn_status: 'connected',
            conn_error: '',
            createdAt: 0,
            messages: [],
          }}
          targetText="endpoint: demo-agent"
          status="connected"
          error=""
          micMode="hold"
          voiceRecording={false}
          voiceError=""
        />,
      )
    })
    await flushAsyncWork()

    expect(fetchTaskRuntimeSummaryMock).toHaveBeenCalledTimes(2)
    expect(fetchTaskRuntimeSummaryMock).toHaveBeenLastCalledWith('task-1', 'demo-agent')

    cleanupRender(container, root)
  })
})
