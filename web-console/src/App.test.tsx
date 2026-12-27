// App-level regression tests.
// App 层回归测试。

import { act } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createRoot, type Root } from 'react-dom/client'

const updateConversationMock = vi.fn()
const disconnectConversationMock = vi.fn()

vi.mock('./hooks/useConversationStore', () => ({
  useConversationStore: () => ({
    conversations: [],
    active: {
      id: 'conv-1',
      title: 'Chat',
      taskId: 'task-1',
      gatewayEndpoint: 'demo-agent',
      conn_status: 'connected',
      conn_error: '',
      createdAt: 0,
      messages: [],
    },
    activeId: 'conv-1',
    switchConversation: vi.fn(),
    createAndActivateConversation: vi.fn(),
    updateConversation: updateConversationMock,
    patchConversation: vi.fn(),
    patchActiveConversation: vi.fn(),
    renameConversation: vi.fn(),
    removeConversation: vi.fn(),
  }),
}))

vi.mock('./hooks/useSpearConnection', () => ({
  useSpearConnection: () => ({
    getClient: vi.fn(),
    disconnectConversation: disconnectConversationMock,
    markAutoConnectKey: vi.fn(() => false),
    connectTo: vi.fn(),
    sendUserText: vi.fn(() => true),
  }),
}))

vi.mock('./hooks/useTheme', () => ({
  useTheme: () => ({
    theme: 'dark',
    setTheme: vi.fn(),
  }),
}))

vi.mock('./hooks/useVoiceController', () => ({
  useVoiceController: () => ({
    micMode: 'hold',
    setMicMode: vi.fn(),
    voiceRecording: false,
    voiceError: '',
    startVoice: vi.fn(),
    stopVoice: vi.fn(),
    cancelVoice: vi.fn(),
  }),
}))

vi.mock('./components/ChatHeader', () => ({
  ChatHeader: (props: { onDisconnect: () => void }) => (
    <button data-testid="disconnect" onClick={props.onDisconnect}>
      Disconnect
    </button>
  ),
}))

vi.mock('./components/ChatSidebar', () => ({
  ChatSidebar: () => <div />,
}))

vi.mock('./components/ChatView', () => ({
  ChatView: () => <div />,
}))

vi.mock('./components/Composer', () => ({
  Composer: () => <div />,
}))

vi.mock('./components/ConnectDrawer', () => ({
  ConnectDrawer: () => <div />,
}))

vi.mock('./components/InfoDialog', () => ({
  InfoDialog: () => <div />,
}))

vi.mock('./components/Inspector', () => ({
  Inspector: () => <div />,
}))

vi.mock('./components/RenameDialog', () => ({
  RenameDialog: () => <div />,
}))

vi.mock('./components/SettingsDialog', () => ({
  SettingsDialog: () => <div />,
}))

let App: typeof import('./App').default

;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true

function renderApp() {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)

  act(() => {
    root.render(<App />)
  })

  return { container, root }
}

function cleanupRender(container: HTMLDivElement, root: Root) {
  act(() => {
    root.unmount()
  })
  container.remove()
}

beforeEach(async () => {
  updateConversationMock.mockReset()
  disconnectConversationMock.mockReset()
  App = (await import('./App')).default
})

afterEach(() => {
  document.body.innerHTML = ''
})

describe('App manual disconnect', () => {
  it('clears the selected endpoint before disconnecting', () => {
    const { container, root } = renderApp()

    const button = container.querySelector('[data-testid="disconnect"]') as HTMLButtonElement
    act(() => {
      button.click()
    })

    expect(updateConversationMock).toHaveBeenCalledWith('conv-1', expect.any(Function))
    const applyUpdate = updateConversationMock.mock.calls[0]?.[1] as (
      conversation: {
        id: string
        title: string
        taskId: string
        gatewayEndpoint: string
        conn_status: 'connected'
        conn_error: string
        createdAt: number
        messages: []
      },
    ) => unknown
    expect(
      applyUpdate({
        id: 'conv-1',
        title: 'Chat',
        taskId: 'task-1',
        gatewayEndpoint: 'demo-agent',
        conn_status: 'connected',
        conn_error: '',
        createdAt: 0,
        messages: [],
      }),
    ).toMatchObject({
      taskId: '',
      gatewayEndpoint: '',
    })
    expect(disconnectConversationMock).toHaveBeenCalledWith('conv-1')

    cleanupRender(container, root)
  })
})
