// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../i18n'
import { MicSplitControl, type MicMode } from '../voice'
import { ConsoleButton as Button } from './ConsoleButton'
import { Textarea } from '@spear/web-ui/textarea'
import { ConsoleIcon } from './ConsoleIcon'

export function Composer(props: {
  status: 'disconnected' | 'connecting' | 'connected'
  replyInFlight: boolean
  input: string
  onChangeInput: (v: string) => void
  onSend: () => void
  micMode: MicMode
  onChangeMicMode: (m: MicMode) => void
  voiceRecording: boolean
  onHoldStart: () => void
  onHoldEnd: () => void
  onToggleMic: () => void
  voiceError: string
  showCancel: boolean
  onCancel: () => void
}) {
  const { t: tr } = useTranslation('console')
  // Keep all composer interaction gates derived from one connection flag so typing and submit
  // semantics stay aligned during disconnects/reconnects.
  // 让输入框与发送入口统一复用同一个连接开关，避免断开或重连时出现“能输入但不能发”的语义分裂。
  const canInteract = props.status === 'connected'
  const canSend = canInteract && !props.replyInFlight && props.input.trim().length > 0

  return (
    <div className="cw-composer">
      <div className="cw-composerBox">
      <Textarea
        className="cw-textarea resize-none"
        aria-label={tr('message')}
        value={props.input}
        disabled={!canInteract}
        onChange={(e) => props.onChangeInput(e.target.value)}
        placeholder={
          props.status === 'connected'
            ? props.replyInFlight
              ? tr('wait_for_the_current_reply_or_cancel_it_before_sending_again')
              : tr('message')
            : tr('connect_to_send_messages')
        }
        onKeyDown={(e) => {
          // Enter while choosing an IME candidate must not submit the draft.
          // 输入法选词时的 Enter 不应提交草稿。
          if (!canSend || e.nativeEvent.isComposing || e.keyCode === 229) {
            return
          }
          if (e.key === 'Enter' && !e.shiftKey) {
            e.preventDefault()
            props.onSend()
          }
        }}
      />
      <div className="cw-composerActions">
        <div className="cw-commandHint"><kbd>/</kbd><span>{tr('redesign.command_hint')}</span></div>
        <MicSplitControl
          disabled={!canInteract}
          recording={props.voiceRecording}
          mode={props.micMode}
          onModeChange={props.onChangeMicMode}
          onHoldStart={props.onHoldStart}
          onHoldEnd={props.onHoldEnd}
          onToggle={props.onToggleMic}
        />
        {props.showCancel ? (
          <Button variant="destructive" disabled={!canInteract} onClick={props.onCancel}>
            <span className="cw-btnGlyph">■</span>
            <span className="cw-btnText">{tr('cancel')}</span>
          </Button>
        ) : null}
        <Button size="icon" className="cw-send" disabled={!canSend} onClick={props.onSend}
          aria-label={tr('send')} title={tr('send')}>
          <ConsoleIcon name="arrow" /><span className="sr-only">{tr('send')}</span>
        </Button>
      </div>
      </div>
      <div className="cw-composerHint">{tr('redesign.keyboard_hint')}</div>
      {props.voiceError ? <div className="cw-error" role="alert">{props.voiceError}</div> : null}
    </div>
  )
}
