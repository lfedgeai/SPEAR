// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { statusLabel, locale, i18n, useTranslation } from '../i18n'
import { useMemo } from 'react'
import { useInspectorRuntime } from '../hooks/useInspectorRuntime'
import { type Conversation } from '../models/conversation'
import { type MicMode } from '../voice'
import { ConsoleButton as Button } from './ConsoleButton'
import { ConsoleIcon } from './ConsoleIcon'
import { CopyIdentifier } from './CopyIdentifier'

function DetailRow(props: {
  label: string
  value: string
  mono?: boolean
  identifier?: boolean
  tone?: 'default' | 'status'
  status?: 'disconnected' | 'connecting' | 'connected'
}) {
  return (
    <div className="cw-detailRow">
      <div className="cw-detailLabel">{props.label}</div>
      <div className={props.mono ? 'cw-detailValue cw-detailValueMono' : 'cw-detailValue'}>
        {props.tone === 'status' ? (
          <span className="cw-statusRow">
            <span
              className={
                props.status === 'connected'
                  ? 'cw-dot cw-dotOk'
                  : props.status === 'connecting'
                    ? 'cw-dot cw-dotWarn'
                    : 'cw-dot'
              }
            />
            <span>{props.value}</span>
          </span>
        ) : (
          props.identifier ? <CopyIdentifier value={props.value} /> : props.value
        )}
      </div>
    </div>
  )
}

function formatRuntimeTime(value?: number): string {
  if (!value) {
    return '—'
  }
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) {
    return '—'
  }
  return date.toLocaleString(locale())
}

export function Inspector(props: {
  mode: 'expanded' | 'collapsed'
  onToggle: () => void
  active: Conversation | null
  targetText: string
  status: 'disconnected' | 'connecting' | 'connected'
  error: string
  micMode: MicMode
  voiceRecording: boolean
  voiceError: string
}) {
  const { t: tr } = useTranslation('console')
  const collapsed = props.mode === 'collapsed'
  const activeTaskId = props.active?.taskId.trim() ?? ''
  const activeEndpoint = props.active?.gatewayEndpoint.trim() ?? ''
  const adminRuntimeHref = activeTaskId ? `/admin#/tasks/${encodeURIComponent(activeTaskId)}` : ''

  const {
    runtimeSummary, runtimeLoading, runtimeError, selectedSessionId,
    setSelectedSessionId, sessionDetail, sessionDetailLoading, sessionDetailError,
  } = useInspectorRuntime(activeTaskId, activeEndpoint, props.status)

  const selectedSession = useMemo(
    () =>
      sessionDetail?.session ??
      runtimeSummary?.sessions.sessions.find((session) => session.session_id === selectedSessionId) ??
      null,
    [runtimeSummary, selectedSessionId, sessionDetail],
  )

  return (
    <aside id="console-inspector" aria-label={tr('session_details')}
      onKeyDown={event => {
        if (event.key === 'Escape') { event.stopPropagation(); props.onToggle() }
      }}
      className={collapsed ? 'cw-inspector cw-inspectorCollapsed' : 'cw-inspector'}>
      <div className="cw-inspectorHeader">
        <div className="cw-panelHeader">
          <div className="cw-inspectorHeading">
            <h2 className="cw-inspectorTitle">{tr('session_details')}</h2>
          </div>
          <Button
            variant="ghost"
            size="icon-sm"
            onClick={props.onToggle}
            title={collapsed ? tr('expand_info') : tr('collapse_info')}
            aria-label={collapsed ? tr('expand_info') : tr('collapse_info')}
            autoFocus
          >
            <ConsoleIcon name="close" />
          </Button>
        </div>
      </div>
      {!collapsed ? <div className="cw-inspectorBody">
        <div className="cw-inspectorCard">
          <div className="cw-sectionTitle">{tr('connection')}</div>
          <div className="cw-detailList">
            <DetailRow label={tr('target')} value={props.targetText || '—'} mono />
            <DetailRow
              label={tr('status')}
              value={statusLabel(props.status)}
              tone="status"
              status={props.status}
            />
            {props.active?.taskId.trim() ? (
              <DetailRow label={tr('task')} value={props.active.taskId} identifier />
            ) : null}
            {props.active?.gatewayEndpoint.trim() ? (
              <DetailRow label={tr('endpoint')} value={props.active.gatewayEndpoint} mono />
            ) : null}
          </div>
        </div>

        <div className="cw-inspectorCard">
          <div className="cw-sectionTitle">{tr('runtime')}</div>
          {!activeTaskId ? (
            <div className="cw-detailEmpty">{tr('connect_this_chat_to_an_endpoint_to_inspect_recent_runtime_activity')}</div>
          ) : runtimeLoading ? (
            <div className="cw-detailEmpty">{tr('loading_recent_sessions_and_triggers')}</div>
          ) : runtimeError ? (
            <div className="cw-error">{runtimeError}</div>
          ) : runtimeSummary ? (
            <>
              <div className="cw-detailList">
                <DetailRow
                  label={tr('recent_sessions')}
                  value={String(runtimeSummary.sessions.sessions.length)}
                />
                <DetailRow
                  label={tr('recent_triggers')}
                  value={String(runtimeSummary.triggers.triggers.length)}
                />
                <DetailRow
                  label={tr('sessions_view')}
                  value={runtimeSummary.sessions.retention_limited ? i18n.t('console:message_bounded_hot_view') : i18n.t('console:message_current_window')}
                />
              </div>
              {runtimeSummary.sessions.retention_limited ? (
                <div className="cw-detailEmpty">{tr('older_sessions_before')} {formatRuntimeTime(runtimeSummary.sessions.evicted_before_created_at_ms)}
                  {' '}{tr('may_already_be_evicted_retention_limit')} {runtimeSummary.sessions.retention_limit}.
                </div>
              ) : null}
              <div className="cw-sectionTitle" style={{ marginTop: '0.9rem' }}>{tr('recent_sessions')} </div>
              {runtimeSummary.sessions.sessions.length ? (
                <div className="cw-detailList">
                  {runtimeSummary.sessions.sessions.map((session) => (
                    <button
                      key={session.session_id}
                      type="button"
                      className="cw-detailRow cw-sessionChoice"
                      aria-pressed={session.session_id === selectedSessionId}
                      title={session.session_id}
                      onClick={() => setSelectedSessionId(session.session_id)}
                    >
                      <div className="cw-detailLabel">{statusLabel(session.status)}</div>
                      <div className="cw-detailValue cw-detailValueMono">
                        {session.session_id.length > 24 ? `${session.session_id.slice(0, 8)}…${session.session_id.slice(-6)}` : session.session_id}
                      </div>
                    </button>
                  ))}
                </div>
              ) : (
                <div className="cw-detailEmpty">{tr('no_recent_sessions_for_this_task')}</div>
              )}
              <div className="cw-sectionTitle" style={{ marginTop: '0.9rem' }}>{tr('selected_session')} </div>
              {sessionDetailLoading ? (
                <div className="cw-detailEmpty">{tr('loading_selected_session_detail')}</div>
              ) : sessionDetailError ? (
                <div className="cw-error">{sessionDetailError}</div>
              ) : selectedSession ? (
                <>
                  <div className="cw-detailList">
                    <DetailRow label={tr('session')} value={selectedSession.session_id} identifier />
                    <DetailRow label={tr('status')} value={statusLabel(selectedSession.status)} />
                    <DetailRow label={tr('updated')} value={formatRuntimeTime(selectedSession.updated_at_ms)} />
                    <DetailRow
                      label={tr('failure')}
                      value={selectedSession.failure_class?.trim() || '—'}
                    />
                  </div>
                  {sessionDetail?.triggers?.length ? (
                    <div className="cw-detailList" style={{ marginTop: '0.75rem' }}>
                      {sessionDetail.triggers.map((trigger) => (
                        <div key={trigger.trigger_id} className="cw-detailRow">
                          <div className="cw-detailLabel">{statusLabel(trigger.status)}</div>
                          <div className="cw-detailValue">
                            <div>{trigger.call_kind || 'default_entry'}</div>
                            <CopyIdentifier value={trigger.trigger_id} />
                          </div>
                        </div>
                      ))}
                    </div>
                  ) : (
                    <div className="cw-detailEmpty">{tr('no_recent_triggers_recorded_for_the_selected_session')}</div>
                  )}
                </>
              ) : (
                <div className="cw-detailEmpty">{tr('select_a_recent_session_to_inspect_its_trigger_timeline')}</div>
              )}
              <div className="cw-detailList" style={{ marginTop: '0.75rem' }}>
                <div className="cw-detailRow">
                  <div className="cw-detailLabel">{tr('admin')}</div>
                  <div className="cw-detailValue">
                    <a href={adminRuntimeHref}>{tr('open_full_runtime_inspector')}</a>
                  </div>
                </div>
              </div>
            </>
          ) : (
            <div className="cw-detailEmpty">{tr('no_runtime_data_available')}</div>
          )}
        </div>

        <details className="cw-inspectorCard">
          <summary className="cw-sectionTitle">{tr('streams')}</summary>
          <div className="cw-detailList">
            <DetailRow label={tr('text')} value={props.status === 'connected' ? 'open' : '—'} />
            <DetailRow label={tr('voice')} value={props.status === 'connected' ? 'open' : '—'} />
          </div>
        </details>

        <details className="cw-inspectorCard" open={props.voiceError ? true : undefined}>
          <summary className="cw-sectionTitle">{tr('voice')}</summary>
          <div className="cw-detailList">
            <DetailRow label={tr('mode')} value={props.micMode} />
            <DetailRow label={tr('mic')} value={props.voiceRecording ? 'on' : 'off'} />
          </div>
          {props.voiceError ? <div className="cw-error">{props.voiceError}</div> : null}
        </details>

        <details className="cw-inspectorCard" open={props.error ? true : undefined}>
          <summary className="cw-sectionTitle">{tr('errors')}</summary>
          {props.error ? <div className="cw-error">{props.error}</div> : <div className="cw-detailEmpty">{tr('no_active_errors')}</div>}
        </details>
      </div> : (
        <div className="cw-inspectorMini">
          <div className="cw-miniRow" title={props.status}>
            <span
              className={
                props.status === 'connected'
                  ? 'cw-dot cw-dotOk'
                  : props.status === 'connecting'
                    ? 'cw-dot cw-dotWarn'
                    : 'cw-dot'
              }
            />
          </div>
          <div className="cw-miniRow" title={i18n.t('console:format_mic_v0', { v0: props.voiceRecording ? tr('on') : tr('off') })}>
            <span className={props.voiceRecording ? 'cw-miniIcon cw-miniIconOn' : 'cw-miniIcon'}>🎙</span>
          </div>
          <div className="cw-miniRow" title={props.error || tr('ok')}>
            <span className={props.error ? 'cw-miniIcon cw-miniIconErr' : 'cw-miniIcon'}>!</span>
          </div>
        </div>
      )}
    </aside>
  )
}
