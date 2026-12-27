// Chat view copy regression tests.
// ChatView 文案回归测试。

import { act } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createRoot, type Root } from 'react-dom/client'

import { ChatView } from './ChatView'

;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true

function renderChatView() {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)

  act(() => {
    root.render(
      <ChatView
        hasActiveChat
        messages={[]}
        endRef={{ current: null }}
        onNewChat={vi.fn()}
        onNewChatAndConnect={vi.fn()}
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

describe('ChatView copy', () => {
  it('only describes endpoint-based connect flow', () => {
    const { container, root } = renderChatView()

    expect(container.textContent).toContain('Connect this chat by endpoint gateway')
    expect(container.textContent).not.toContain('Connect by execution')

    cleanupRender(container, root)
  })
})
