// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../i18n'
import { useEffect, useRef, useState } from 'react'
import { ConsoleButton as Button } from '../components/ConsoleButton'

export type MicMode = 'hold' | 'open'

export type MicSplitControlProps = {
  disabled: boolean
  recording: boolean
  mode: MicMode
  onModeChange: (mode: MicMode) => void
  onHoldStart: () => void
  onHoldEnd: () => void
  onToggle: () => void
}

export function MicSplitControl(props: MicSplitControlProps) {
  const { t: tr } = useTranslation('console')
  const [menuOpen, setMenuOpen] = useState(false)
  const pressedRef = useRef(false)
  const wrapRef = useRef<HTMLDivElement | null>(null)

  const label = props.mode === 'open'
    ? tr(props.recording ? 'message_mic_on' : 'message_open_mic')
    : tr(props.recording ? 'message_recording' : 'message_hold_to_talk')

  useEffect(() => {
    if (!menuOpen) return
    const onDown = (e: MouseEvent) => {
      const el = wrapRef.current
      if (!el) return
      if (e.target instanceof Node && el.contains(e.target)) return
      setMenuOpen(false)
    }
    document.addEventListener('pointerdown', onDown)
    return () => document.removeEventListener('pointerdown', onDown)
  }, [menuOpen])

  const end = () => {
    if (!pressedRef.current) return
    pressedRef.current = false
    props.onHoldEnd()
  }

  return (
    <div className="cw-micSplit" ref={wrapRef}>
      <Button
        variant={props.recording ? 'default' : 'secondary'}
        className="cw-micSplitMain"
        disabled={props.disabled}
        onClick={() => {
          if (props.disabled) return
          if (props.mode === 'open') props.onToggle()
        }}
        onPointerDown={(e) => {
          if (props.disabled) return
          if (props.mode !== 'hold') return
          e.preventDefault()
          pressedRef.current = true
          props.onHoldStart()
        }}
        onPointerUp={(e) => {
          if (props.mode !== 'hold') return
          e.preventDefault()
          end()
        }}
        onPointerCancel={(e) => {
          if (props.mode !== 'hold') return
          e.preventDefault()
          end()
        }}
        onPointerLeave={(e) => {
          if (props.mode !== 'hold') return
          e.preventDefault()
          end()
        }}
      >
        {label}
      </Button>
      <Button
        variant="secondary"
        size="icon"
        className="cw-micSplitArrow"
        disabled={props.disabled}
        onClick={() => {
          if (props.disabled) return
          setMenuOpen((v) => !v)
        }}
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        aria-label={tr('select_microphone_mode')}
      >
        ▾
      </Button>
      {menuOpen ? (
        <div className="cw-menu" role="menu">
          <Button
            variant={props.mode === 'hold' ? 'default' : 'secondary'}
            className="cw-menuItem"
            onClick={() => {
              setMenuOpen(false)
              if (props.recording && props.mode === 'open') props.onToggle()
              props.onModeChange('hold')
            }}
            role="menuitem"
          >{tr('hold_to_talk')} </Button>
          <Button
            variant={props.mode === 'open' ? 'default' : 'secondary'}
            className="cw-menuItem"
            onClick={() => {
              setMenuOpen(false)
              if (props.recording && props.mode === 'hold') props.onHoldEnd()
              props.onModeChange('open')
            }}
            role="menuitem"
          >{tr('open_mic')} </Button>
        </div>
      ) : null}
    </div>
  )
}
