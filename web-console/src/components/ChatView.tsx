// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../i18n'
import type { RefObject } from 'react'
import { type ChatMessage } from '../models/conversation'
import { ConsoleButton as Button } from './ConsoleButton'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { ChatBubble } from './ChatBubble'

type ChatViewProps = {
  hasActiveChat: boolean
  messages: ChatMessage[]
  endRef: RefObject<HTMLDivElement | null>
  onNewChat: () => void
  onNewChatAndConnect: () => void
}

export function ChatView({
  hasActiveChat,
  messages,
  endRef,
  onNewChat,
  onNewChatAndConnect,
}: ChatViewProps) {
  const { t: tr } = useTranslation('console')
  return (
    <div className="cw-chat">
      <div className="cw-thread">
      {messages.length ? (
        messages.map((message) => <ChatBubble key={message.id} message={message} />)
      ) : !hasActiveChat ? (
        <Card className="cw-empty">
          <CardHeader className="pb-2">
            <div className="cw-emptyEyebrow">{tr('start_here')}</div>
            <CardTitle className="cw-emptyTitle">{tr('no_chat_selected')}</CardTitle>
          </CardHeader>
          <CardContent>
            <div className="cw-emptyText">{tr('create_a_chat_first_then_connect_it_to_an_execution_or_endpoint_when_needed')} </div>
            <div className="cw-emptyActions">
              <Button variant="secondary" onClick={onNewChat}>
                <span className="cw-btnGlyph">+</span>
                <span className="cw-btnText">{tr('new_chat')}</span>
              </Button>
              <Button onClick={onNewChatAndConnect}>
                <span className="cw-btnGlyph">↗</span>
                <span className="cw-btnText">{tr('new_chat_and_connect')}</span>
              </Button>
            </div>
          </CardContent>
        </Card>
      ) : (
        <Card className="cw-empty">
          <CardHeader className="pb-2">
            <div className="cw-emptyEyebrow">{tr('next_step')}</div>
            <CardTitle className="cw-emptyTitle">{tr('connect_and_start_chatting')}</CardTitle>
          </CardHeader>
          <CardContent>
            <div className="cw-emptyText">{tr('connect_this_chat_by_endpoint_gateway_session_and_runtime_details_appear_in')} </div>
          </CardContent>
        </Card>
      )}
      <div ref={endRef} />
      </div>
    </div>
  )
}
