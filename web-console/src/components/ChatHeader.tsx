// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { statusLabel, useTranslation } from '../i18n'
import { ConsoleButton as Button } from './ConsoleButton'
import { ActionPopover } from './ActionPopover'
import { LanguageSelect } from '@spear/web-ui/i18n/LanguageSelect'
import { ConsoleIcon } from './ConsoleIcon'

export function ChatHeader(props: {
  title: string
  targetText: string
  status: 'disconnected' | 'connecting' | 'connected'
  error: string
  hasActiveChat: boolean
  onOpenConnect: () => void
  onDisconnect: () => void
  inspectorOpen: boolean
  onToggleInspector: () => void
  onReconnect: () => void
}) {
  const { t: tr } = useTranslation('console')
  return (
    <>
    <header className="cw-header">
      <div className="cw-headerLeft">
        <h1 className="cw-headerTitle" title={props.title}>{props.title}</h1>
        <div className="cw-headerMeta" title={props.targetText}>{props.targetText}</div>
      </div>
      <div className="cw-headerRight">
        <LanguageSelect />
        {props.hasActiveChat ? (
          <ActionPopover className="cw-connectionMenu" panelClassName="cw-connectionActions"
            label={tr('connection')} trigger={<>
              <span className={`cw-dot ${props.status === 'connected' ? 'cw-dotOk' : props.status === 'connecting' ? 'cw-dotWarn' : ''}`} />
              {statusLabel(props.status)}
            </>}
            actions={[
              { label: tr('connect'), onSelect: props.onOpenConnect },
              { label: tr('disconnect'), onSelect: props.onDisconnect, disabled: props.status === 'disconnected' },
            ]}
          />
        ) : null}
        <Button id="console-details-toggle" variant="outline" onClick={props.onToggleInspector}
          aria-label={tr('session_details')}
          aria-expanded={props.inspectorOpen} aria-controls="console-inspector">
          <ConsoleIcon name="panel" /><span className="cw-detailsLabel">{tr('session_details')}</span>
        </Button>
      </div>
    </header>
    {props.hasActiveChat && props.status === 'disconnected' ? (
      <div className={props.error ? 'cw-connectionNotice cw-connectionNoticeError' : 'cw-connectionNotice'} role="status">
        <span>{tr(props.error ? 'redesign.connection_lost' : 'redesign.connect_hint')}</span>
        <Button variant="outline" onClick={props.error ? props.onReconnect : props.onOpenConnect}>
          {tr(props.error ? 'redesign.reconnect' : 'connect')}
        </Button>
        {props.error && !props.inspectorOpen ? <Button variant="ghost" onClick={props.onToggleInspector}>{tr('errors')}</Button> : null}
      </div>
    ) : null}
    </>
  )
}
