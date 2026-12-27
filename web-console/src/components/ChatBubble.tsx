// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../i18n'
import { useMemo } from 'react'
import { ConsoleButton as Button } from './ConsoleButton'
import { type ChatMessage } from '../models/conversation'
import { splitCodeBlocks } from '../utils/text'
import { ConsoleIcon } from './ConsoleIcon'

export function ChatBubble(props: { message: ChatMessage }) {
  const { t: tr } = useTranslation('console')
  const { message } = props
  const isUser = message.role === 'user'
  const parts = useMemo(() => splitCodeBlocks(message.text), [message.text])
  // Only explicit system messages collapse; never infer roles from guest output.
  // 仅折叠明确标记的系统消息，不通过 guest 输出内容推测角色。
  if (message.role === 'system') {
    return <details className="cw-systemMessage">
      <summary>{tr('redesign.system_output')}</summary>
      <div className="cw-text">{message.text}</div>
    </details>
  }
  return (
    <div className={isUser ? 'cw-row cw-rowUser' : 'cw-row'}>
      {!isUser ? <div className="cw-avatar" aria-hidden="true">SP</div> : null}
      <div className={isUser ? 'cw-bubble cw-bubbleUser' : 'cw-bubble'}>
        <div className="cw-bubbleMeta">{isUser ? tr('you') : tr('assistant')}</div>
        {parts.map((p, idx) => {
          if (p.type === 'code') {
            return (
              <div key={idx} className="cw-codeWrap">
                <div className="cw-codeHeader">
                  <div className="cw-codeLang">{p.lang ?? ''}</div>
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => navigator.clipboard?.writeText(p.code).catch(() => {})}
                  ><ConsoleIcon name="copy" />{tr('copy')}</Button>
                </div>
                <pre className="cw-code">
                  <code>{p.code}</code>
                </pre>
              </div>
            )
          }
          return (
            <div key={idx} className="cw-text">
              {p.text}
            </div>
          )
        })}
      </div>
    </div>
  )
}
