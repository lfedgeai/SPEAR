// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from './i18n'
// SPEAR Console main page.
// SPEAR Console 主页面。

import { useCallback, useEffect, useRef, useState } from 'react'
import { type VoiceConfig } from './voice'
import { type TaskSummary, fetchJson, fetchTasks } from './api/spearApi'
import { useConversationStore } from './hooks/useConversationStore'
import { ChatHeader } from './components/ChatHeader'
import { ChatSidebar } from './components/ChatSidebar'
import { ChatView } from './components/ChatView'
import { Composer } from './components/Composer'
import { ConnectDrawer } from './components/ConnectDrawer'
import { InfoDialog } from './components/InfoDialog'
import { Inspector } from './components/Inspector'
import { RenameDialog } from './components/RenameDialog'
import { SettingsDialog } from './components/SettingsDialog'
import { useSpearConnection } from './hooks/useSpearConnection'
import { useTheme } from './hooks/useTheme'
import { useVoiceController } from './hooks/useVoiceController'

const APP_TITLE = 'SPEAR Console'

export default function App() {
  const { t: tr } = useTranslation('console')
  const pageRef = useRef<HTMLDivElement | null>(null)
  const [input, setInput] = useState<string>('')
  const {
    conversations,
    active,
    activeId,
    switchConversation,
    createAndActivateConversation,
    updateConversation,
    patchConversation,
    patchActiveConversation,
    renameConversation,
    removeConversation,
  } = useConversationStore()

  const endRef = useRef<HTMLDivElement | null>(null)
  const prevActiveConnRef = useRef<{ conversationId: string; status: string } | null>(null)

  const voiceConfigRef = useRef<VoiceConfig>({ sampleRateHz: 16000, channels: 1, chunkMs: 300 })
  const getVoiceConfig = useCallback(() => voiceConfigRef.current, [])
  const beforeDisconnectRef = useRef<(conversationId: string) => void>(() => {})
  const conn = useSpearConnection({
    getVoiceConfig,
    updateConversation,
    patchConversation,
    onBeforeDisconnect: (id) => beforeDisconnectRef.current(id),
  })
  const voice = useVoiceController({
    activeId,
    getClient: conn.getClient,
    getVoiceConfig,
  })
  const {
    micMode,
    setMicMode,
    voiceRecording,
    voiceError,
    startHold,
    endHold,
    toggleOpenMic,
    stopVoice,
  } = voice
  const [sidebarMode, setSidebarMode] = useState<'expanded' | 'collapsed'>('expanded')
  const [inspectorMode, setInspectorMode] = useState<'expanded' | 'collapsed'>('collapsed')
  const [sidebarWidth, setSidebarWidth] = useState(240)
  const [inspectorWidth, setInspectorWidth] = useState(320)
  const [resizingPane, setResizingPane] = useState<'sidebar' | 'inspector' | null>(null)
  const theme = useTheme()
  const [settingsOpen, setSettingsOpen] = useState(false)

  const activeGatewayEndpoint = active?.gatewayEndpoint ?? ''
  const activeMessages = active?.messages ?? []
  const activeMessagesLen = active?.messages.length ?? 0
  const activeStatus = active?.conn_status ?? 'disconnected'
  const activeError = active?.conn_error ?? ''

  useEffect(() => {
    beforeDisconnectRef.current = () => {
      void stopVoice()
    }
  }, [stopVoice])

  useEffect(() => {
    const prev = prevActiveConnRef.current
    const current = activeId
      ? {
          conversationId: activeId,
          status: activeStatus,
        }
      : null

    const shouldStopVoice =
      !!prev &&
      !!current &&
      prev.conversationId === current.conversationId &&
      prev.status !== 'disconnected' &&
      current.status === 'disconnected' &&
      voiceRecording

    prevActiveConnRef.current = current

    if (!shouldStopVoice) return

    console.warn('[voice] stopping open mic because stream disconnected', {
      conversationId: activeId,
      previousStatus: prev?.status,
      currentStatus: activeStatus,
    })
    void stopVoice()
  }, [activeId, activeStatus, stopVoice, voiceRecording])

  const activeTargetText = activeGatewayEndpoint.trim()
    ? tr('target_endpoint', { endpoint: activeGatewayEndpoint })
    : tr('target_empty')
  const replyInFlight = activeMessages.some((message) => message.role === 'assistant' && message.streaming)

  const [isConnectOpen, setIsConnectOpen] = useState(false)
  const [connectError, setConnectError] = useState<string>('')
  const [connectLoading, setConnectLoading] = useState(false)
  const [tasks, setTasks] = useState<TaskSummary[]>([])
  const [endpointSearch, setEndpointSearch] = useState<string>('')
  const [selectedGatewayEndpoint, setSelectedGatewayEndpoint] = useState<string>('')
  const [selectedTaskId, setSelectedTaskId] = useState<string>('')

  const [renameOpen, setRenameOpen] = useState(false)
  const [renameId, setRenameId] = useState<string>('')
  const [renameValue, setRenameValue] = useState<string>('')

  const [isInfoOpen, setIsInfoOpen] = useState(false)
  const [infoLoading, setInfoLoading] = useState(false)
  const [infoError, setInfoError] = useState<string>('')
  const [infoTask, setInfoTask] = useState<unknown>(null)
  const [infoIds, setInfoIds] = useState<{ taskId: string; gatewayEndpoint: string } | null>(null)

  const resetConnectSelection = useCallback(() => {
    setEndpointSearch('')
    setSelectedGatewayEndpoint('')
    setSelectedTaskId('')
  }, [])

  const createBlankChat = useCallback(() => {
    createAndActivateConversation()
  }, [createAndActivateConversation])

  useEffect(() => {
    endRef.current?.scrollIntoView({ block: 'end' })
  }, [activeMessagesLen])

  useEffect(() => {
    if (!resizingPane) return

    function onMouseMove(event: MouseEvent) {
      const pageRect = pageRef.current?.getBoundingClientRect()
      if (!pageRect) return

      if (resizingPane === 'sidebar') {
        const nextWidth = Math.min(360, Math.max(240, event.clientX - pageRect.left))
        setSidebarWidth(nextWidth)
        return
      }

      const nextWidth = Math.min(360, Math.max(240, pageRect.right - event.clientX))
      setInspectorWidth(nextWidth)
    }

    function onMouseUp() {
      setResizingPane(null)
    }

    window.addEventListener('mousemove', onMouseMove)
    window.addEventListener('mouseup', onMouseUp)
    document.body.style.cursor = 'col-resize'
    document.body.style.userSelect = 'none'

    return () => {
      window.removeEventListener('mousemove', onMouseMove)
      window.removeEventListener('mouseup', onMouseUp)
      document.body.style.cursor = ''
      document.body.style.userSelect = ''
    }
  }, [resizingPane])

  const openConnectDrawer = useCallback(async () => {
    setConnectError('')
    setConnectLoading(true)
    setIsConnectOpen(true)
    try {
      const t = await fetchTasks()
      setTasks(t)
    } catch (e) {
      setConnectError(String(e instanceof Error ? e.message : e))
    } finally {
      setConnectLoading(false)
    }
  }, [])

  const createChatAndOpenConnect = useCallback(() => {
    createAndActivateConversation()
    resetConnectSelection()
    void openConnectDrawer()
  }, [createAndActivateConversation, openConnectDrawer, resetConnectSelection])

  const openInfoDialog = useCallback(async (ids: { taskId: string; gatewayEndpoint: string }) => {
    setInfoIds(ids)
    setIsInfoOpen(true)
    setInfoError('')
    setInfoLoading(true)
    setInfoTask(null)
    try {
      const task = ids.taskId ? await fetchJson<unknown>(`/api/v1/tasks/${encodeURIComponent(ids.taskId)}`) : null
      setInfoTask(task)
    } catch (e) {
      setInfoError(String(e instanceof Error ? e.message : e))
    } finally {
      setInfoLoading(false)
    }
  }, [])

  useEffect(() => {
    if (!activeId || !active) return
    if (active.conn_status !== 'disconnected') return
    if (active.conn_error) return
    const target = active.gatewayEndpoint.trim()
      ? ({ kind: 'endpoint', gatewayEndpoint: active.gatewayEndpoint } as const)
      : null
    if (!target) return
    const key = `endpoint:${target.gatewayEndpoint.trim()}`
    if (!conn.markAutoConnectKey(activeId, key)) return
    void conn.connectTo(activeId, target)
  }, [active, activeId, conn])

  const send = useCallback(() => {
    const text = input.trim()
    if (!text) return
    const conversationId = activeId
    if (!conversationId) return
    if (!conn.sendUserText(conversationId, text)) return
    setInput('')
  }, [activeId, conn, input])

  const disconnectConversation = useCallback(
    (conversationId: string) => {
      void stopVoice()
      // Manual disconnect resets the selected endpoint so the next connect flow
      // always starts from an explicit target choice.
      // / 手动断开时清空已选 endpoint，确保下次连接必须重新显式选择目标。
      updateConversation(conversationId, (conversation) => ({
        ...conversation,
        taskId: '',
        gatewayEndpoint: '',
      }))
      conn.disconnectConversation(conversationId)
    },
    [conn, stopVoice, updateConversation],
  )

  const hasOverlayOpen = isConnectOpen || isInfoOpen || renameOpen || settingsOpen

  return (
    <div
      className={[
        'cw-page',
        inspectorMode === 'expanded' ? 'cw-pageInspectorOpen' : '',
        resizingPane ? 'cw-pageResizing' : '',
        hasOverlayOpen ? 'cw-pageOverlayOpen' : '',
      ]
        .filter(Boolean)
        .join(' ')}
      ref={pageRef}
    >
      <div
        className="cw-sidebarShell"
        style={
          sidebarMode === 'expanded'
            ? { width: `${sidebarWidth}px`, minWidth: `${sidebarWidth}px` }
            : undefined
        }
      >
        <ChatSidebar
          mode={sidebarMode}
          appTitle={APP_TITLE}
          conversations={conversations}
          activeId={activeId}
          onToggle={() => setSidebarMode((m) => (m === 'expanded' ? 'collapsed' : 'expanded'))}
          onNewChat={createBlankChat}
          onOpenSettings={() => setSettingsOpen(true)}
          onSwitch={switchConversation}
          onRename={(id, title) => {
            setRenameId(id)
            setRenameValue(title)
            setRenameOpen(true)
          }}
          onDelete={(id) => {
            disconnectConversation(id)
            removeConversation(id)
          }}
        />
        {sidebarMode === 'expanded' ? (
          <div
            className="cw-resizeHandle cw-resizeHandleSidebar"
            onMouseDown={() => setResizingPane('sidebar')}
            role="separator"
            aria-orientation="vertical"
            aria-label={tr('resize_left_sidebar')}
          />
        ) : null}
      </div>

      <main className="cw-main">
        <ChatHeader
          title={active?.title.trim() ? active.title : tr('chat')}
          targetText={activeTargetText}
          status={activeStatus}
          error={activeError}
          hasActiveChat={!!active}
          inspectorOpen={inspectorMode === 'expanded'}
          onToggleInspector={() => setInspectorMode((m) => m === 'expanded' ? 'collapsed' : 'expanded')}
          onReconnect={() => {
            // Reuse the retained endpoint after an unexpected close, without changing transport.
            // 异常断开后复用保留的端点，不改变现有传输逻辑。
            if (activeId && activeGatewayEndpoint.trim()) {
              void conn.connectTo(activeId, { kind: 'endpoint', gatewayEndpoint: activeGatewayEndpoint })
            } else {
              void openConnectDrawer()
            }
          }}
          onOpenConnect={() => {
            setEndpointSearch('')
            setSelectedGatewayEndpoint(active?.gatewayEndpoint ?? '')
            setSelectedTaskId(active?.taskId ?? '')
            void openConnectDrawer()
          }}
          onDisconnect={() => disconnectConversation(activeId)}
        />

        <ChatView
          hasActiveChat={!!active}
          messages={activeMessages}
          endRef={endRef}
          onNewChat={createBlankChat}
          onNewChatAndConnect={createChatAndOpenConnect}
        />

        <Composer
          status={activeStatus}
          replyInFlight={replyInFlight}
          input={input}
          onChangeInput={setInput}
          onSend={send}
          micMode={micMode}
          onChangeMicMode={setMicMode}
          voiceRecording={voiceRecording}
          onHoldStart={() => void startHold()}
          onHoldEnd={() => void endHold()}
          onToggleMic={() => {
            void toggleOpenMic()
          }}
          voiceError={voiceError}
          showCancel={replyInFlight}
          onCancel={() => disconnectConversation(activeId)}
        />
      </main>
      {inspectorMode === 'expanded' ? <div
        className="cw-inspectorShell"
        style={
          inspectorMode === 'expanded'
            ? { width: `${inspectorWidth}px`, minWidth: `${inspectorWidth}px` }
            : undefined
        }
      >
        {inspectorMode === 'expanded' ? (
          <div
            className="cw-resizeHandle cw-resizeHandleInspector"
            onMouseDown={() => setResizingPane('inspector')}
            role="separator"
            aria-orientation="vertical"
            aria-label={tr('resize_right_sidebar')}
          />
        ) : null}
        <Inspector
          mode={inspectorMode}
          onToggle={() => {
            setInspectorMode('collapsed')
            document.getElementById('console-details-toggle')?.focus()
          }}
          active={active ?? null}
          targetText={activeTargetText}
          status={activeStatus}
          error={activeError}
          micMode={micMode}
          voiceRecording={voiceRecording}
          voiceError={voiceError}
        />
      </div> : null}
      {isConnectOpen ? (
        <ConnectDrawer
          tasks={tasks}
          selectedTaskId={selectedTaskId}
          endpointSearch={endpointSearch}
          selectedGatewayEndpoint={selectedGatewayEndpoint}
          loading={connectLoading}
          error={connectError}
          status={activeStatus}
          onClose={() => {
            setIsConnectOpen(false)
            setConnectError('')
          }}
          onOpenInfo={() =>
            void openInfoDialog({
              taskId: selectedTaskId.trim(),
              gatewayEndpoint: selectedGatewayEndpoint.trim(),
            })
          }
          onChangeEndpointSearch={setEndpointSearch}
          onSelectEndpoint={(e) => {
            setSelectedGatewayEndpoint(e.gatewayEndpoint)
            setSelectedTaskId(e.taskId)
          }}
          onConnect={async () => {
            if (!activeId) return
            const endpoint = selectedGatewayEndpoint.trim()
            if (!endpoint) {
              setConnectError(i18n.t('console:message_please_select_an_endpoint'))
              return
            }
            patchActiveConversation({
              taskId: selectedTaskId.trim(),
              gatewayEndpoint: endpoint,
            })
            setIsConnectOpen(false)
            setConnectError('')
            await conn.connectTo(activeId, { kind: 'endpoint', gatewayEndpoint: endpoint })
          }}
        />
      ) : null}
      {isInfoOpen ? (
        <InfoDialog
          ids={infoIds}
          loading={infoLoading}
          error={infoError}
          task={infoTask}
          onClose={() => {
            setIsInfoOpen(false)
            setInfoError('')
            setInfoLoading(false)
          }}
        />
      ) : null}
      {renameOpen ? (
        <RenameDialog
          value={renameValue}
          onChange={setRenameValue}
          onClose={() => setRenameOpen(false)}
          onConfirm={() => {
            const name = renameValue.trim()
            if (!renameId) return
            renameConversation(renameId, name)
            setRenameOpen(false)
          }}
        />
      ) : null}
      {settingsOpen ? (
        <SettingsDialog
          theme={theme.theme}
          onChangeTheme={theme.setTheme}
          onClose={() => setSettingsOpen(false)}
        />
      ) : null}
    </div>
  )
}
