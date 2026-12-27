// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../i18n'
import { type Conversation } from '../models/conversation'
import { ConsoleButton as Button } from './ConsoleButton'
import { ActionPopover } from './ActionPopover'
import { ConsoleIcon } from './ConsoleIcon'

export function ChatSidebar(props: {
  mode: 'expanded' | 'collapsed'
  appTitle: string
  conversations: Conversation[]
  activeId: string
  onToggle: () => void
  onNewChat: () => void
  onOpenSettings: () => void
  onSwitch: (id: string) => void
  onRename: (id: string, title: string) => void
  onDelete: (id: string) => void
}) {
  const { t: tr } = useTranslation('console')
  const collapsed = props.mode === 'collapsed'
  return (
    <aside className={collapsed ? 'cw-sidebar cw-sidebarCollapsed' : 'cw-sidebar'}>
      <div className="cw-brand">
        <div className="cw-panelHeader">
          <div className="cw-brandBlock">
            <div className="cw-brandMark" title={props.appTitle}>SP</div>
            {!collapsed ? <div><div className="cw-brandTitle">SPEAR</div><div className="cw-brandMeta">Console</div></div> : null}
          </div>
          <Button
            variant="ghost"
            size="icon-sm"
            onClick={props.onToggle}
            title={collapsed ? tr('expand_chats') : tr('collapse_chats')}
            aria-label={collapsed ? tr('expand_chats') : tr('collapse_chats')}
          >
            <ConsoleIcon name="panel" />
          </Button>
        </div>
        <Button
          variant="outline"
          className="cw-newChat"
          onClick={props.onNewChat}
          title={tr('new_chat')}
          aria-label={tr('new_chat')}
        >
          <ConsoleIcon name="plus" />
          {!collapsed ? <span className="cw-btnText">{tr('new_chat')}</span> : null}
        </Button>
      </div>

      {!collapsed ? <div className="cw-listSectionTitle">{tr('recent_chats')}</div> : null}
      <div className="cw-list">
        {props.conversations.map((c) => (
          <div
            key={c.id}
            className={c.id === props.activeId ? 'cw-conv cw-convActive' : 'cw-conv'}
          >
            <button className="cw-convSelect" onClick={() => props.onSwitch(c.id)}
              aria-current={c.id === props.activeId ? 'true' : undefined}
              title={c.title.trim() ? c.title : tr('untitled')}>
            {collapsed ? (
              <div className="cw-convMini">
                {(c.title.trim() ? c.title : 'C').slice(0, 1).toUpperCase()}
              </div>
            ) : (
              <>
                <ConsoleIcon name="chat" />
                <div className="cw-convText"><div className="cw-convTitle">{c.title.trim() ? c.title : tr('untitled')}</div>
                <div className="cw-convMeta">
                  {c.gatewayEndpoint || tr('no_endpoint')}
                </div></div>
              </>
            )}
            </button>
            <ActionPopover className="cw-convMenu" panelClassName="cw-convActions" iconOnly
              label={tr('redesign.chat_actions', { title: c.title || tr('untitled') })}
              trigger={<ConsoleIcon name="more" />}
              actions={[
                { label: tr('rename'), icon: <ConsoleIcon name="edit" />, onSelect: () => props.onRename(c.id, c.title) },
                { label: tr('delete'), icon: <ConsoleIcon name="close" />, destructive: true, onSelect: () => props.onDelete(c.id) },
              ]}
            />
          </div>
        ))}
      </div>
      <div className="cw-sidebarFooter">
        {!collapsed ? <div className="cw-sidebarFooterLabel">{tr('redesign.local_chats')}</div> : null}
        <Button
          variant="secondary"
          className="cw-btnSidebarSettings justify-center"
          onClick={props.onOpenSettings}
          title={tr('settings')}
          aria-label={tr('settings')}
        >
          <ConsoleIcon name="settings" />
          {!collapsed ? <span className="cw-btnText">{tr('settings')}</span> : null}
        </Button>
      </div>
    </aside>
  )
}
