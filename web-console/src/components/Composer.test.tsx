// Composer interaction tests.
// Composer 交互测试。

import { act } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createRoot, type Root } from 'react-dom/client'

import { Composer } from './Composer'

// React 18 createRoot tests expect an explicit act-enabled environment flag.
// React 18 的 createRoot 测试需要显式声明当前环境支持 act。
;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true

function renderComposer(
  status: 'disconnected' | 'connecting' | 'connected',
  onSend = vi.fn(),
  replyInFlight = false,
) {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)

  act(() => {
    root.render(
      <Composer
        status={status}
        replyInFlight={replyInFlight}
        input="hello"
        onChangeInput={() => {}}
        onSend={onSend}
        micMode="hold"
        onChangeMicMode={() => {}}
        voiceRecording={false}
        onHoldStart={() => {}}
        onHoldEnd={() => {}}
        onToggleMic={() => {}}
        voiceError=""
        showCancel={false}
        onCancel={() => {}}
      />,
    )
  })

  return { container, root, onSend }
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

describe('Composer', () => {
  // IME confirmation and multiline input must remain editing actions.
  // 输入法确认与多行输入必须保持编辑语义。
  it.each([
    { isComposing: true },
    { keyCode: 229 },
    { shiftKey: true },
  ])('does not submit an editing Enter: %j', flags => {
    const { container, root, onSend } = renderComposer('connected')
    act(() => container.querySelector('textarea')!.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, ...flags }),
    ))
    expect(onSend).not.toHaveBeenCalled()
    cleanupRender(container, root)
  })

  it('disables the textarea when disconnected', () => {
    const { container, root } = renderComposer('disconnected')
    const textarea = container.querySelector('textarea')
    const sendButton = Array.from(container.querySelectorAll('button')).find((button) =>
      button.textContent?.includes('Send'),
    )

    expect(textarea).not.toBeNull()
    expect(textarea?.hasAttribute('disabled')).toBe(true)
    expect(sendButton?.hasAttribute('disabled')).toBe(true)

    cleanupRender(container, root)
  })

  it('keeps the textarea enabled and sends on enter when connected', () => {
    const onSend = vi.fn()
    const { container, root } = renderComposer('connected', onSend)
    const textarea = container.querySelector('textarea')

    expect(textarea).not.toBeNull()
    expect(textarea?.hasAttribute('disabled')).toBe(false)

    act(() => {
      textarea?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
    })

    expect(onSend).toHaveBeenCalledTimes(1)

    cleanupRender(container, root)
  })

  it('blocks a second send while the current assistant reply is streaming', () => {
    const onSend = vi.fn()
    const { container, root } = renderComposer('connected', onSend, true)
    const textarea = container.querySelector('textarea')
    const sendButton = Array.from(container.querySelectorAll('button')).find((button) =>
      button.textContent?.includes('Send'),
    )

    expect(textarea?.getAttribute('placeholder')).toContain('Wait for the current reply')
    expect(sendButton?.hasAttribute('disabled')).toBe(true)

    act(() => {
      textarea?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
    })

    expect(onSend).not.toHaveBeenCalled()

    cleanupRender(container, root)
  })
})
