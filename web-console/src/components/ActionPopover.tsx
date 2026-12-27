import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { ConsoleButton } from './ConsoleButton'

type Action = {
  label: string
  icon?: ReactNode
  disabled?: boolean
  destructive?: boolean
  onSelect: () => void
}

/** A disclosure with native tab order, not an ARIA menu requiring arrow navigation.
 * 使用原生 Tab 顺序的展开控件，不冒充需要方向键导航的 ARIA 菜单。 */
export function ActionPopover({ label, trigger, iconOnly = false, className, panelClassName, actions }: {
  label: string
  trigger: ReactNode
  iconOnly?: boolean
  className: string
  panelClassName: string
  actions: Action[]
}) {
  const [open, setOpen] = useState(false)
  const id = useId()
  const wrapper = useRef<HTMLDivElement>(null)
  const button = useRef<HTMLButtonElement>(null)
  const panel = useRef<HTMLDivElement>(null)

  useLayoutEffect(() => {
    if (!open || !button.current || !panel.current) return
    // Fixed positioning escapes the scrolling sidebar; clamp both viewport edges.
    // 固定定位避免被滚动侧栏裁剪，并限制在视口边界内。
    const anchor = button.current.getBoundingClientRect()
    const popup = panel.current
    const left = Math.max(8, Math.min(anchor.right - popup.offsetWidth, window.innerWidth - popup.offsetWidth - 8))
    const below = anchor.bottom + 4
    const top = below + popup.offsetHeight <= window.innerHeight - 8
      ? below : Math.max(8, anchor.top - popup.offsetHeight - 4)
    popup.style.left = `${left}px`
    popup.style.top = `${top}px`
  }, [open])

  useEffect(() => {
    if (!open) return
    const outside = (event: Event) => {
      if (event.target instanceof Node && !wrapper.current?.contains(event.target)) setOpen(false)
    }
    const escape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      event.preventDefault()
      event.stopPropagation()
      setOpen(false)
      button.current?.focus()
    }
    const dismiss = () => setOpen(false)
    const scroll = (event: Event) => {
      // Unrelated message streaming must not dismiss a sidebar action.
      // 无关的消息流式滚动不应关闭侧栏操作浮层。
      if (event.target instanceof Node && button.current && event.target.contains(button.current)) dismiss()
    }
    document.addEventListener('pointerdown', outside, true)
    document.addEventListener('click', outside, true)
    document.addEventListener('focusin', outside)
    document.addEventListener('keydown', escape, true)
    document.addEventListener('scroll', scroll, true)
    window.addEventListener('resize', dismiss)
    return () => {
      document.removeEventListener('pointerdown', outside, true)
      document.removeEventListener('click', outside, true)
      document.removeEventListener('focusin', outside)
      document.removeEventListener('keydown', escape, true)
      document.removeEventListener('scroll', scroll, true)
      window.removeEventListener('resize', dismiss)
    }
  }, [open])

  return (
    <div className={className} ref={wrapper}>
      <ConsoleButton ref={button} variant="ghost" size={iconOnly ? 'icon-sm' : 'default'}
        aria-label={label} aria-expanded={open} aria-controls={open ? id : undefined}
        onClick={() => setOpen(value => !value)}>
        {trigger}
      </ConsoleButton>
      {open ? (
        <div ref={panel} id={id} role="group" aria-label={label} className={`cw-actionPopover ${panelClassName}`}>
          {actions.map(action => (
            <ConsoleButton key={action.label} variant="ghost" disabled={action.disabled}
              className={action.destructive ? 'cw-actionItem cw-actionDanger' : 'cw-actionItem'}
              onClick={() => {
                setOpen(false)
                // Restore before the action so a newly opened dialog can own focus.
                // 先恢复焦点再执行操作，让新打开的对话框可以接管焦点。
                button.current?.focus()
                action.onSelect()
              }}>
              {action.icon}{action.label}
            </ConsoleButton>
          ))}
        </div>
      ) : null}
    </div>
  )
}
