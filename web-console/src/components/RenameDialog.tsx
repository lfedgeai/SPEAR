// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../i18n'
import { ConsoleButton as Button } from './ConsoleButton'
import { Input } from '@spear/web-ui/input'

export function RenameDialog(props: {
  value: string
  onChange: (v: string) => void
  onClose: () => void
  onConfirm: () => void
}) {
  const { t: tr } = useTranslation('console')
  return (
    <div className="cw-modalBackdrop" role="dialog" aria-modal="true">
      <div className="cw-modal">
        <div className="cw-modalHeader">
          <div className="cw-modalTitle">{tr('rename_chat')}</div>
          <div className="cw-modalHeaderRight">
            <Button variant="secondary" onClick={props.onClose}>
              <span className="cw-btnGlyph">×</span>
              <span className="cw-btnText">{tr('close')}</span>
            </Button>
          </div>
        </div>
        <div className="cw-modalBody">
          <div className="cw-modalRow">
            <div className="cw-label">{tr('title')}</div>
            <Input
              value={props.value}
              onChange={(e) => props.onChange(e.target.value)}
              autoFocus
              placeholder={tr('chat_title')}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault()
                  props.onConfirm()
                }
              }}
            />
          </div>
        </div>
        <div className="cw-modalFooter">
          <Button variant="secondary" onClick={props.onClose}>
            <span className="cw-btnGlyph">↩</span>
            <span className="cw-btnText">{tr('cancel')}</span>
          </Button>
          <Button onClick={props.onConfirm} disabled={!props.value.trim()}>
            <span className="cw-btnGlyph">✓</span>
            <span className="cw-btnText">{tr('save')}</span>
          </Button>
        </div>
      </div>
    </div>
  )
}
