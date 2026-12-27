// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../i18n'
import { useMemo } from 'react'
import { ConsoleButton as Button } from './ConsoleButton'
import { jsonPretty } from '../utils/text'

export function InfoDialog(props: {
  ids: { taskId: string; gatewayEndpoint: string } | null
  loading: boolean
  error: string
  task: unknown
  onClose: () => void
}) {
  const { t: tr } = useTranslation('console')
  const ids = props.ids ?? { taskId: '', gatewayEndpoint: '' }
  const taskText = useMemo(() => jsonPretty(props.task), [props.task])

  return (
    <div className="cw-modalBackdrop" role="dialog" aria-modal="true">
      <div className="cw-modal">
        <div className="cw-modalHeader">
          <div className="cw-modalTitle">{tr('connection_info')}</div>
          <div className="cw-modalHeaderRight">
            <Button variant="secondary" onClick={props.onClose}>
              <span className="cw-btnGlyph">×</span>
              <span className="cw-btnText">{tr('close')}</span>
            </Button>
          </div>
        </div>
        <div className="cw-modalBody">
          <div className="cw-modalRow">
            <div className="cw-label">{tr('task')}</div>
            <div className="cw-readonly">{ids.taskId || tr('n_a')}</div>
          </div>
          <div className="cw-modalRow">
            <div className="cw-label">{tr('endpoint')}</div>
            <div className="cw-readonly">{ids.gatewayEndpoint || tr('n_a')}</div>
          </div>
          {props.loading ? <div className="cw-modalHint">{tr('loading')}</div> : null}
          {props.error ? <div className="cw-error">{props.error}</div> : null}
          <div className="cw-modalRow">
            <div className="cw-label">{tr('task_detail')}</div>
            <div className="cw-codeWrap">
              <div className="cw-codeHeader">
                <div className="cw-codeLang">json</div>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => navigator.clipboard?.writeText(taskText).catch(() => {})}
                >{tr('copy')} </Button>
              </div>
              <pre className="cw-code">
                <code>{taskText}</code>
              </pre>
            </div>
          </div>
        </div>
        <div className="cw-modalFooter">
          <Button onClick={props.onClose}>
            <span className="cw-btnGlyph">✓</span>
            <span className="cw-btnText">{tr('done')}</span>
          </Button>
        </div>
      </div>
    </div>
  )
}
