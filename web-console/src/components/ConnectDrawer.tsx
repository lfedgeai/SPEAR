// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../i18n'
import { useEffect, useMemo, useRef } from 'react'
import { type TaskSummary } from '../api/spearApi'
import { ConsoleButton as Button } from './ConsoleButton'
import { Input } from '@spear/web-ui/input'

export function ConnectDrawer(props: {
  tasks: TaskSummary[]
  selectedTaskId: string
  endpointSearch: string
  selectedGatewayEndpoint: string
  loading: boolean
  error: string
  status: 'disconnected' | 'connecting' | 'connected'
  onOpenInfo: () => void
  onClose: () => void
  onChangeEndpointSearch: (q: string) => void
  onSelectEndpoint: (e: { taskId: string; gatewayEndpoint: string }) => void
  onConnect: () => void | Promise<void>
}) {
  const { t: tr } = useTranslation('console')
  const searchInput = useRef<HTMLInputElement>(null)
  useEffect(() => {
    // Keep keyboard navigation inside the connection flow and return to its opener.
    // 打开时聚焦连接搜索，关闭时将键盘焦点还给入口。
    const opener = document.activeElement
    searchInput.current?.focus()
    return () => { if (opener instanceof HTMLElement && opener.isConnected) opener.focus() }
  }, [])
  const endpointItems = useMemo(() => {
    const q = props.endpointSearch.trim().toLowerCase()
    return props.tasks
      .map((t) => ({
        taskId: t.task_id,
        taskName: t.name,
        gatewayEndpoint: (t.endpoint ?? '').trim(),
      }))
      .filter((x) => x.gatewayEndpoint.trim())
      .filter((x) => {
        if (!q) return true
        return x.gatewayEndpoint.toLowerCase().includes(q) || x.taskName.toLowerCase().includes(q)
      })
      .sort((a, b) => a.gatewayEndpoint.localeCompare(b.gatewayEndpoint))
  }, [props.endpointSearch, props.tasks])

  const targetLabel = props.selectedGatewayEndpoint.trim() ? `/e/${props.selectedGatewayEndpoint.trim()}/ws` : '—'

  const canConnect =
    !props.loading && props.status !== 'connecting' && !!props.selectedGatewayEndpoint.trim()

  return (
    <div className="cw-drawerBackdrop" role="dialog" aria-label={tr('connection_setup')} aria-modal="true"
      onClick={props.onClose} onKeyDown={event => {
        if (event.key === 'Escape') { event.stopPropagation(); props.onClose() }
        if (event.key !== 'Tab') return
        const controls = event.currentTarget.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled)')
        const first = controls[0], last = controls[controls.length - 1]
        if (event.shiftKey && event.target === first) { event.preventDefault(); last?.focus() }
        if (!event.shiftKey && event.target === last) { event.preventDefault(); first?.focus() }
      }}>
      <div
        className="cw-drawer"
        onClick={(e) => {
          e.stopPropagation()
        }}
      >
        <div className="cw-drawerHeader">
          <div className="cw-drawerHeading">
            <div className="cw-drawerEyebrow">{tr('connection_setup')}</div>
            <div className="cw-drawerTitle">{tr('connect_725')}</div>
            <div className="cw-drawerDescription">{tr('pick_an_endpoint_target_then_open_a_live_console_session')} </div>
          </div>
          <div className="cw-drawerHeaderRight">
            <Button variant="secondary" onClick={props.onOpenInfo} disabled={!props.selectedTaskId.trim()}>
              <span className="cw-btnGlyph">i</span>
              <span className="cw-btnText">{tr('info')}</span>
            </Button>
            <Button variant="secondary" onClick={props.onClose}>
              <span className="cw-btnGlyph">×</span>
              <span className="cw-btnText">{tr('close')}</span>
            </Button>
          </div>
        </div>

        <div className="cw-drawerBody">
          <div className="cw-drawerSection">
            <div className="cw-sectionTitle">{tr('endpoint_target')}</div>
            <div className="cw-modalRow">
              <div className="cw-label">{tr('endpoint')}</div>
              <Input
                ref={searchInput}
                value={props.endpointSearch}
                onChange={(e) => props.onChangeEndpointSearch(e.target.value)}
                placeholder={tr('search_gateway_endpoint')}
              />
            </div>

            <div className="cw-endpointList" role="list">
              {endpointItems.length ? (
                endpointItems.map((it) => (
                  <button
                    key={`${it.taskId}:${it.gatewayEndpoint}`}
                    className={
                      it.gatewayEndpoint === props.selectedGatewayEndpoint
                        ? 'cw-endpointItem cw-endpointItemActive'
                        : 'cw-endpointItem'
                    }
                    onClick={() => props.onSelectEndpoint({ taskId: it.taskId, gatewayEndpoint: it.gatewayEndpoint })}
                    role="listitem"
                  >
                    <div className="cw-endpointLeft">
                      <div className="cw-endpointName">{it.gatewayEndpoint}</div>
                      <div className="cw-endpointMeta">{it.taskName}</div>
                    </div>
                    <div className="cw-endpointRight">
                      {it.gatewayEndpoint === props.selectedGatewayEndpoint ? tr('selected') : ''}
                    </div>
                  </button>
                ))
              ) : (
                <div className="cw-modalHint">{tr('no_endpoints_found')}</div>
              )}
            </div>
          </div>

          <div className="cw-drawerSection">
            <div className="cw-sectionTitle">{tr('connection_details')}</div>
            <div className="cw-connDetails">
              <div className="cw-connDetailsRow">
                <div className="cw-connDetailsKey">{tr('target')}</div>
                <div className="cw-connDetailsVal">{targetLabel}</div>
              </div>
              <div className="cw-connDetailsRow">
                <div className="cw-connDetailsKey">{tr('protocol')}</div>
                <div className="cw-connDetailsVal">{tr('ssf_v1_binary_ws')}</div>
              </div>
            </div>
          </div>

          {props.loading ? <div className="cw-modalHint">{tr('loading')}</div> : null}
          {props.error ? <div className="cw-error">{props.error}</div> : null}
        </div>

        <div className="cw-drawerFooter">
          <Button variant="secondary" onClick={props.onClose}>
            <span className="cw-btnGlyph">↩</span>
            <span className="cw-btnText">{tr('cancel')}</span>
          </Button>
          <Button onClick={props.onConnect} disabled={!canConnect}>
            <span className="cw-btnGlyph">↗</span>
            <span className="cw-btnText">{tr('connect_725')}</span>
          </Button>
        </div>
      </div>
    </div>
  )
}
