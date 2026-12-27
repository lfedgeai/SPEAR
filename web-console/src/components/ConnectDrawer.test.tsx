// Connect drawer regression tests.
// Connect 抽屉回归测试。

import { act } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createRoot, type Root } from 'react-dom/client'

import { ConnectDrawer } from './ConnectDrawer'

;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true

function renderDrawer(onClose = vi.fn()) {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)

  act(() => {
    root.render(
      <ConnectDrawer
        tasks={[
          { task_id: 'task-1', name: 'Demo Task', endpoint: 'demo-agent' },
          { task_id: 'task-2', name: 'Other Task', endpoint: 'other-agent' },
        ]}
        selectedTaskId="task-1"
        endpointSearch=""
        selectedGatewayEndpoint="demo-agent"
        loading={false}
        error=""
        status="disconnected"
        onOpenInfo={() => {}}
        onClose={onClose}
        onChangeEndpointSearch={() => {}}
        onSelectEndpoint={() => {}}
        onConnect={vi.fn()}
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

afterEach(() => {
  document.body.innerHTML = ''
})

describe('ConnectDrawer', () => {
  it('focuses search, dismisses on Escape and restores the opener', () => {
    const opener = document.createElement('button')
    document.body.appendChild(opener)
    opener.focus()
    const close = vi.fn()
    const { container, root } = renderDrawer(close)
    const search = container.querySelector('input')!
    expect(document.activeElement).toBe(search)
    act(() => search.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })))
    expect(close).toHaveBeenCalledOnce()
    cleanupRender(container, root)
    expect(document.activeElement).toBe(opener)
  })

  it('only exposes endpoint-based connect flow', () => {
    const { container, root } = renderDrawer()

    expect(container.textContent).toContain('Endpoint target')
    expect(container.textContent).not.toContain('By Execution')
    expect(container.textContent).not.toContain('Execution target')
    expect(container.textContent).toContain('/e/demo-agent/ws')

    cleanupRender(container, root)
  })
})
